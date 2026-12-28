//! The kernel as a pure state machine: events go in, state changes and calls
//! to a [`Machine`] come out. Nothing here depends on a processor, so the same
//! code runs in the kernel and in tests on a development computer.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod calls;
pub mod device_tables;
pub mod dmar;
pub mod elf;
pub mod frames;
pub mod paging;
mod slab;
pub mod smbios;
#[cfg(test)]
mod tests;
pub mod vtd;

use alloc::{
    boxed::Box,
    collections::{BTreeMap, VecDeque},
    string::String,
    vec,
    vec::Vec,
};
use core::fmt;
use evolos_api::{Error, ExitReason, MAX_HANDLES, MAX_OBJECTS, PAGE, PowerAction, Rights};
use slab::{Id, Slab};

const FIRST_SERIAL: u64 = 1;

/// Physically contiguous part of a memory object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub address: u64,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caching {
    Normal,
    Device,
    WriteCombining,
}

/// What the state machine needs from the hardware.
pub trait Machine {
    /// Address space of a cell.
    type Space;
    /// Saved processor state of a thread.
    type Context;

    fn now(&self) -> u64;
    fn log(&self, line: fmt::Arguments);

    /// Creates an address space with a loaded program. Returns it with the
    /// entry point and the top of the stack.
    fn space_create(&mut self, program: &Memory) -> Option<(Self::Space, u64, u64)>;
    /// Maps memory into free address space and returns the address.
    fn space_map(
        &mut self,
        space: &mut Self::Space,
        memory: &Memory,
        writable: bool,
    ) -> Option<u64>;
    fn space_destroy(&mut self, space: Self::Space);
    /// Fails if the cell itself could not read there.
    fn read(&self, space: &Self::Space, address: u64, buffer: &mut [u8]) -> bool;
    /// Fails if the cell itself could not write there.
    fn write(&self, space: &Self::Space, address: u64, data: &[u8]) -> bool;
    /// Identifies a word independent of where it is mapped.
    fn physical(&self, space: &Self::Space, address: u64) -> Option<u64>;
    fn is_user_address(&self, address: u64) -> bool;

    /// Returns zeroed memory. For devices it is one extent below 4 GB.
    fn frames_allocate(&mut self, bytes: u64, for_devices: bool) -> Option<Vec<Extent>>;
    fn frames_free(&mut self, extents: Vec<Extent>);
    /// False for normal memory and for devices the kernel keeps to itself.
    fn is_device_memory(&self, address: u64, bytes: u64) -> bool;

    /// Takes everything from these devices. From now on they reach only what
    /// is added to the new domain. `Denied` if this computer cannot do that.
    fn domain_create(&mut self, devices: &[u16]) -> Result<u16, Error>;
    /// Must be removed again if it fails.
    fn domain_add(&mut self, domain: u16, extent: Extent) -> bool;
    /// False if a device may still reach it.
    fn domain_remove(&mut self, domain: u16, extent: Extent) -> bool;
    fn domain_end(&mut self, domain: u16);

    fn context_create(&mut self, entry: u64, stack: u64, argument: u64) -> Self::Context;
    fn context_result(&self, context: &mut Self::Context, value: u64);
    /// Saves the extended registers of the calling processor.
    fn context_save(&self, context: &mut Self::Context);
    fn context_load(&self, context: &Self::Context);

    /// Makes a processor enter the kernel soon.
    fn interrupt(&self, cpu: usize);
    fn port_read(&self, port: u16, width: u64) -> u64;
    fn port_write(&self, port: u16, width: u64, value: u64);
    fn power(&self, action: PowerAction);
    /// Nobody is left who could react to anything.
    fn first_cell_ended(&mut self);
}

pub struct Memory {
    pub extents: Vec<Extent>,
    pub bytes: u64,
    pub caching: Caching,
    /// Frames go back to the machine when the object ends.
    owned: bool,
    /// What it was made with if it is for devices.
    authority: Option<Id>,
    /// A device may know the address and still write to it.
    exposed: bool,
}

impl Memory {
    /// Memory the kernel did not allocate, for example a boot module.
    pub fn fixed(address: u64, bytes: u64, caching: Caching) -> Memory {
        Memory {
            extents: vec![Extent { address, bytes }],
            bytes,
            caching,
            owned: false,
            authority: None,
            exposed: false,
        }
    }

    /// Whole pages the boot loader filled. They go back to the machine with
    /// the last handle, so nobody else may know them.
    pub fn loaded(address: u64, bytes: u64) -> Memory {
        let mut memory = Memory::fixed(address, bytes, Caching::Normal);
        memory.extents[0].bytes = bytes.next_multiple_of(PAGE);
        memory.owned = true;
        memory
    }
}

struct Message {
    data: Vec<u8>,
    handle: Option<Handle>,
}

#[derive(Default)]
struct Endpoint {
    queue: VecDeque<Message>,
    peer: Option<Id>,
}

struct Cell<M: Machine> {
    name: String,
    serial: u64,
    /// Gone once the cell is completely over.
    space: Option<M::Space>,
    handles: Vec<Option<Handle>>,
    /// Objects that stay alive because they are mapped.
    mapped: Vec<Id>,
    threads: usize,
    priority: usize,
    objects: usize,
    memory_used: u64,
    memory_limit: u64,
    ending: Option<ExitReason>,
}

enum Object<M: Machine> {
    Endpoint(Endpoint),
    Memory(Memory),
    Ports {
        first: u16,
        count: u16,
    },
    Cell(Box<Cell<M>>),
    Spawner,
    Hardware,
    /// With the domain of its devices if it is for certain ones.
    Dma(Option<u16>),
    Power,
}

impl<M: Machine> Object<M> {
    /// Objects in the messages of an endpoint.
    fn queued(&self) -> impl Iterator<Item = Id> {
        let queue = match self {
            Object::Endpoint(endpoint) => Some(&endpoint.queue),
            _ => None,
        };
        let messages = queue.into_iter().flatten();
        messages.filter_map(|message| Some(message.handle?.object))
    }
}

/// An object and its memory count against the limits of the cell that made it.
#[derive(Clone, Copy, Default)]
struct Charge {
    serial: u64,
    bytes: u64,
}

struct Slot<M: Machine> {
    object: Object<M>,
    references: usize,
    charge: Charge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Handle {
    object: Id,
    rights: Rights,
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    Ready,
    Running(usize),
    /// Waiting for one of several objects until a deadline.
    Objects(Vec<Id>, u64),
    /// Waiting for a wake-up at a physical address until a deadline.
    Futex(u64, u64),
}

struct Thread<M: Machine> {
    cell: Id,
    context: M::Context,
    state: State,
}

#[derive(Clone, Copy, Default)]
struct Cpu {
    current: Option<Id>,
    /// Thread whose extended registers this processor still holds.
    loaded: Option<Id>,
    online: bool,
    slice_over: bool,
    /// Already asked to look for a new thread.
    notified: bool,
}

pub struct Kernel<M: Machine> {
    pub machine: M,
    objects: Slab<Slot<M>>,
    threads: Slab<Thread<M>>,
    ready: [VecDeque<Id>; 3],
    cpus: Vec<Cpu>,
    next_serial: u64,
}

/// What a processor does after leaving the kernel.
pub enum Next<'a, M: Machine> {
    Run {
        space: &'a M::Space,
        context: &'a mut M::Context,
    },
    Idle,
}

impl<M: Machine> Kernel<M> {
    pub fn new(machine: M, cpus: usize) -> Self {
        Kernel {
            machine,
            objects: Slab::new(),
            threads: Slab::new(),
            ready: [const { VecDeque::new() }; 3],
            cpus: vec![Cpu::default(); cpus],
            next_serial: FIRST_SERIAL,
        }
    }

    /// Starts the first cell. It alone holds the authority over the system.
    pub fn start(
        &mut self,
        name: &str,
        program: Memory,
        memory_limit: u64,
        modules: Vec<Memory>,
    ) -> Result<(), Error> {
        let mut handles = Vec::new();
        for object in [
            Object::Spawner,
            Object::Hardware,
            Object::Dma(None),
            Object::Power,
        ] {
            let object = self.new_object(object);
            handles.push(Handle {
                object,
                rights: Rights::ALL,
            });
        }
        for module in modules {
            let object = self.new_object(Object::Memory(module));
            handles.push(Handle {
                object,
                rights: Rights::READ.union(Rights::TRANSFER),
            });
        }
        let program = self.new_object(Object::Memory(program));
        let cell = self.spawn(name, program, 0, memory_limit, handles);
        self.release(program);
        self.release(cell?);
        Ok(())
    }

    pub fn cpu_online(&mut self, cpu: usize) {
        self.cpus[cpu].online = true;
    }

    /// Must run first after every entry from a cell. Returns false if the
    /// thread is gone in the meantime and its event has to be ignored.
    pub fn enter(&mut self, cpu: usize) -> bool {
        let Some(thread) = self.cpus[cpu].current else {
            return false;
        };
        let cell = self.threads[thread].cell;
        if self.cell(cell).ending.is_none() {
            return true;
        }
        self.remove_thread(thread);
        self.finish_cell(cell);
        false
    }

    /// Registers of the thread that runs on this processor.
    pub fn context(&mut self, cpu: usize) -> Option<&mut M::Context> {
        let thread = self.cpus[cpu].current?;
        Some(&mut self.threads[thread].context)
    }

    pub fn fault(&mut self, cpu: usize, vector: u32, instruction: u64, address: u64) {
        let Some(thread) = self.cpus[cpu].current else {
            return;
        };
        let cell = self.threads[thread].cell;
        self.machine.log(format_args!(
            "{}: exception {vector} at {instruction:#x}, address {address:#x}",
            self.cell(cell).name
        ));
        self.end_cell(cell, ExitReason::Fault(vector), cpu);
    }

    pub fn tick(&mut self, cpu: usize) {
        self.cpus[cpu].slice_over = true;
        let now = self.machine.now();
        let expired: Vec<Id> = self
            .threads
            .iter()
            .filter(|(_, thread)| match thread.state {
                State::Objects(_, deadline) | State::Futex(_, deadline) => deadline <= now,
                _ => false,
            })
            .map(|(id, _)| id)
            .collect();
        for thread in expired {
            self.wake(thread, Error::TimedOut.encode());
        }
    }

    /// Chooses the next thread. The processor must continue with it at once.
    pub fn schedule(&mut self, cpu: usize) -> Next<'_, M> {
        let slice_over = core::mem::take(&mut self.cpus[cpu].slice_over);
        self.cpus[cpu].notified = false;
        let current = self.cpus[cpu].current;
        let best = self.ready.iter().position(|queue| !queue.is_empty());
        let switch = best.filter(|&best| match current {
            Some(thread) => {
                let own = self.priority(thread);
                best < own || best == own && slice_over
            }
            None => true,
        });
        if let Some(level) = switch {
            if let Some(thread) = current {
                self.threads[thread].state = State::Ready;
                let own = self.priority(thread);
                self.ready[own].push_back(thread);
            }
            let next = self.ready[level].pop_front().expect("queue has a thread");
            self.threads[next].state = State::Running(cpu);
            self.cpus[cpu].current = Some(next);
        }

        let Cpu {
            current, loaded, ..
        } = self.cpus[cpu];
        if loaded != current {
            if let Some(old) = loaded {
                self.machine.context_save(&mut self.threads[old].context);
            }
            if let Some(new) = current {
                self.machine.context_load(&self.threads[new].context);
            }
            self.cpus[cpu].loaded = current;
        }
        let Some(current) = current else {
            return Next::Idle;
        };
        let Thread { cell, context, .. } = &mut self.threads[current];
        match &self.objects[*cell].object {
            Object::Cell(cell) => Next::Run {
                space: cell.space.as_ref().expect("a running cell has a space"),
                context,
            },
            _ => unreachable!("not a cell"),
        }
    }

    // Threads

    fn priority(&self, thread: Id) -> usize {
        self.cell(self.threads[thread].cell).priority
    }

    fn add_thread(&mut self, cell: Id, entry: u64, stack: u64, argument: u64) {
        let context = self.machine.context_create(entry, stack, argument);
        let thread = self.threads.insert(Thread {
            cell,
            context,
            state: State::Ready,
        });
        self.cell_mut(cell).threads += 1;
        self.make_ready(thread);
    }

    fn make_ready(&mut self, thread: Id) {
        self.threads[thread].state = State::Ready;
        let priority = self.priority(thread);
        self.ready[priority].push_back(thread);

        // An idle processor is best, otherwise the one with the least important work.
        let least_important = self
            .cpus
            .iter()
            .enumerate()
            .filter(|(_, cpu)| cpu.online && !cpu.notified)
            .map(|(index, cpu)| {
                let running = cpu.current.map_or(usize::MAX, |id| self.priority(id));
                (running, index)
            })
            .max();
        if let Some((running, cpu)) = least_important
            && running > priority
        {
            self.cpus[cpu].notified = true;
            self.machine.interrupt(cpu);
        }
    }

    fn wake(&mut self, thread: Id, result: u64) {
        self.machine
            .context_result(&mut self.threads[thread].context, result);
        self.make_ready(thread);
    }

    /// Wakes every thread waiting for `object`.
    fn signal(&mut self, object: Id) {
        let waiting: Vec<(Id, usize)> = self
            .threads
            .iter()
            .filter_map(|(id, thread)| match &thread.state {
                State::Objects(objects, _) => {
                    let index = objects.iter().position(|&waited| waited == object)?;
                    Some((id, index))
                }
                _ => None,
            })
            .collect();
        for (thread, index) in waiting {
            self.wake(thread, index as u64);
        }
    }

    fn block(&mut self, cpu: usize, state: State) {
        let thread = self.cpus[cpu].current.take().expect("a thread is running");
        self.threads[thread].state = state;
    }

    fn remove_thread(&mut self, id: Id) {
        for cpu in &mut self.cpus {
            cpu.current = cpu.current.filter(|&current| current != id);
            cpu.loaded = cpu.loaded.filter(|&loaded| loaded != id);
        }
        for queue in &mut self.ready {
            queue.retain(|&queued| queued != id);
        }
        let thread = self.threads.remove(id);
        self.cell_mut(thread.cell).threads -= 1;
    }

    // Cells

    fn cell(&self, id: Id) -> &Cell<M> {
        match &self.objects[id].object {
            Object::Cell(cell) => cell,
            _ => unreachable!("not a cell"),
        }
    }

    fn cell_mut(&mut self, id: Id) -> &mut Cell<M> {
        match &mut self.objects[id].object {
            Object::Cell(cell) => cell,
            _ => unreachable!("not a cell"),
        }
    }

    /// Returns the cell with one reference that belongs to the caller. The
    /// handles are closed if this fails.
    fn spawn(
        &mut self,
        name: &str,
        program: Id,
        priority: usize,
        memory_limit: u64,
        handles: Vec<Handle>,
    ) -> Result<Id, Error> {
        let Object::Memory(memory) = &self.objects[program].object else {
            unreachable!("checked by the caller");
        };
        let Some((space, entry, stack)) = self.machine.space_create(memory) else {
            for handle in handles {
                self.release(handle.object);
            }
            return Err(Error::BadArgument);
        };

        self.machine.log(format_args!("start {name}"));
        for (index, handle) in handles.iter().enumerate() {
            self.log_handle(name, "gets", index as u32 + 1, *handle);
        }
        let serial = self.next_serial;
        self.next_serial += 1;
        let mut table = vec![None];
        table.extend(handles.into_iter().map(Some));
        let cell = self.new_object(Object::Cell(Box::new(Cell {
            name: String::from(name),
            serial,
            space: Some(space),
            handles: table,
            mapped: Vec::new(),
            threads: 0,
            priority,
            objects: 0,
            memory_used: 0,
            memory_limit,
            ending: None,
        })));
        // A living cell keeps itself.
        self.objects[cell].references += 1;
        self.add_thread(cell, entry, stack, 0);
        Ok(cell)
    }

    fn end_cell(&mut self, cell: Id, reason: ExitReason, cpu: usize) {
        if self.cell(cell).ending.is_some() {
            return;
        }
        self.cell_mut(cell).ending = Some(reason);
        self.machine
            .log(format_args!("end {}: {reason:?}", self.cell(cell).name));
        if self.cell(cell).serial == FIRST_SERIAL {
            self.machine.first_cell_ended();
        }
        let threads: Vec<Id> = self
            .threads
            .iter()
            .filter(|(_, thread)| thread.cell == cell)
            .map(|(id, _)| id)
            .collect();
        for thread in threads {
            match self.threads[thread].state {
                // `enter` removes it on the processor that runs it.
                State::Running(other) if other != cpu => self.machine.interrupt(other),
                _ => self.remove_thread(thread),
            }
        }
        self.finish_cell(cell);
    }

    /// Frees everything once no thread is left. Entering the kernel switches
    /// the address space, so no processor remembers old mappings by then.
    fn finish_cell(&mut self, id: Id) {
        let cell = self.cell_mut(id);
        if cell.threads > 0 || cell.ending.is_none() {
            return;
        }
        let Some(space) = cell.space.take() else {
            return;
        };
        let handles = core::mem::take(&mut cell.handles);
        let mapped = core::mem::take(&mut cell.mapped);
        self.machine.space_destroy(space);
        for object in mapped {
            self.release(object);
        }
        for handle in handles.into_iter().flatten() {
            self.release(handle.object);
        }
        self.signal(id);
        self.release(id);
        self.release_cycles();
    }

    // Objects

    /// The first reference belongs to the caller.
    fn new_object(&mut self, object: Object<M>) -> Id {
        self.objects.insert(Slot {
            object,
            references: 1,
            charge: Charge::default(),
        })
    }

    /// Gives up one reference. Uses a list instead of recursion, because
    /// queued messages can contain endpoints with more messages.
    fn release(&mut self, object: Id) {
        let mut pending = vec![object];
        while let Some(id) = pending.pop() {
            self.objects[id].references -= 1;
            if self.objects[id].references > 0 {
                continue;
            }
            // Another thread may still wait for a handle that was closed.
            self.signal(id);
            let Slot {
                mut object,
                mut charge,
                ..
            } = self.objects.remove(id);
            if let Object::Memory(memory) = &mut object {
                if let Some(domain) = self.domain(memory.authority) {
                    let extent = memory.extents[0];
                    memory.exposed = !self.machine.domain_remove(domain, extent);
                }
                pending.extend(memory.authority);
                if memory.exposed {
                    charge.bytes = 0;
                }
            }
            self.refund(charge);
            match object {
                Object::Endpoint(endpoint) => {
                    let messages = endpoint.queue.into_iter();
                    pending.extend(messages.filter_map(|message| Some(message.handle?.object)));
                    if let Some(peer) = endpoint.peer {
                        if let Object::Endpoint(other) = &mut self.objects[peer].object {
                            other.peer = None;
                        }
                        self.signal(peer);
                    }
                }
                // Nothing stops the device yet, so the frames must not be reused.
                Object::Memory(memory) if memory.exposed => self.machine.log(format_args!(
                    "{} bytes stay reserved for a device",
                    memory.bytes
                )),
                Object::Memory(memory) if memory.owned => {
                    self.machine.frames_free(memory.extents);
                }
                Object::Dma(Some(domain)) => self.machine.domain_end(domain),
                _ => {}
            }
        }
    }

    fn domain(&self, authority: Option<Id>) -> Option<u16> {
        match self.objects[authority?].object {
            Object::Dma(domain) => domain,
            _ => None,
        }
    }

    /// Frees channels that only wait in the queues of each other.
    fn release_cycles(&mut self) {
        let mut queued = BTreeMap::new();
        for (_, slot) in self.objects.iter() {
            for object in slot.object.queued() {
                *queued.entry(object).or_insert(0) += 1;
            }
        }
        let mut reached: Vec<Id> = self
            .objects
            .iter()
            .filter(|(id, slot)| slot.references > queued.get(id).copied().unwrap_or(0))
            .map(|(id, _)| id)
            .collect();
        for id in &reached {
            queued.remove(id);
        }
        while let Some(id) = reached.pop() {
            for object in self.objects[id].object.queued() {
                if queued.remove(&object).is_some() {
                    reached.push(object);
                }
            }
        }
        let mut lost = Vec::new();
        for id in queued.into_keys() {
            if let Object::Endpoint(endpoint) = &mut self.objects[id].object {
                lost.extend(core::mem::take(&mut endpoint.queue));
            }
        }
        for handle in lost.into_iter().filter_map(|message| message.handle) {
            self.release(handle.object);
        }
    }

    fn charge(&mut self, cell: Id, bytes: u64) -> Result<Charge, Error> {
        let cell = self.cell_mut(cell);
        if cell.objects >= MAX_OBJECTS || bytes > cell.memory_limit - cell.memory_used {
            return Err(Error::Limit);
        }
        cell.objects += 1;
        cell.memory_used += bytes;
        Ok(Charge {
            serial: cell.serial,
            bytes,
        })
    }

    fn refund(&mut self, charge: Charge) {
        for slot in self.objects.iter_mut() {
            if let Object::Cell(cell) = &mut slot.object
                && cell.serial == charge.serial
            {
                cell.objects -= 1;
                cell.memory_used -= charge.bytes;
            }
        }
    }

    fn insert_handle(&mut self, cell: Id, handle: Handle) -> Result<u32, Error> {
        let handles = &mut self.cell_mut(cell).handles;
        // Number 0 always means "no handle".
        if let Some(free) = handles.iter().skip(1).position(Option::is_none) {
            handles[free + 1] = Some(handle);
            return Ok(free as u32 + 1);
        }
        if handles.len() >= MAX_HANDLES {
            return Err(Error::Limit);
        }
        handles.push(Some(handle));
        Ok(handles.len() as u32 - 1)
    }

    fn handle(&self, cell: Id, number: u64, rights: Rights) -> Result<Handle, Error> {
        let handle = usize::try_from(number)
            .ok()
            .and_then(|number| *self.cell(cell).handles.get(number)?)
            .ok_or(Error::BadHandle)?;
        if handle.rights.contains(rights) {
            Ok(handle)
        } else {
            Err(Error::Denied)
        }
    }

    fn is_ready(&self, object: Id) -> bool {
        match &self.objects[object].object {
            Object::Endpoint(endpoint) => !endpoint.queue.is_empty() || endpoint.peer.is_none(),
            Object::Cell(cell) => cell.space.is_none(),
            _ => false,
        }
    }

    fn log_handle(&self, cell: &str, verb: &str, number: u32, handle: Handle) {
        let kind = match &self.objects[handle.object].object {
            Object::Endpoint(_) => "channel",
            Object::Memory(memory) if memory.authority.is_some() => "dma memory",
            Object::Memory(memory) if memory.caching == Caching::Normal => "memory",
            Object::Memory(_) => "device memory",
            Object::Ports { .. } => "ports",
            Object::Cell(_) => "cell",
            Object::Spawner => "spawner",
            Object::Hardware => "hardware",
            Object::Dma(None) => "dma",
            Object::Dma(Some(_)) => "limited dma",
            Object::Power => "power",
        };
        let letter = |right, letter| {
            if handle.rights.contains(right) {
                letter
            } else {
                '-'
            }
        };
        self.machine.log(format_args!(
            "{cell} {verb} {number}: {kind} {}{}{}{}",
            letter(Rights::READ, 'r'),
            letter(Rights::WRITE, 'w'),
            letter(Rights::TRANSFER, 't'),
            letter(Rights::MANAGE, 'm'),
        ));
    }
}
