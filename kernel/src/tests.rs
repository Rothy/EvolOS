use super::*;
use evolos_api::{CHANNEL_COST, Call, FOREVER, MAX_CHANNELS, MAX_QUEUE, PAGE, SpawnRequest};
use std::cell::{Cell as Shared, RefCell};

const MEMORY: u64 = 0x1000;
const PROGRAM: u64 = 0xAAAA_0000;
const BROKEN_PROGRAM: u64 = 0xBBBB_0000;

/// A computer that exists only as numbers. Every cell has the same small
/// memory at address 0.
#[derive(Default)]
struct Fake {
    now: Shared<u64>,
    spaces: u64,
    live_spaces: usize,
    next_frame: u64,
    frames: Vec<Extent>,
    log: RefCell<Vec<String>>,
    interrupts: RefCell<Vec<usize>>,
    ports: RefCell<Vec<(u16, u64, u64)>>,
    power: RefCell<Vec<PowerAction>>,
    first_cell_ended: bool,
    /// Devices and memory by the number of the domain.
    domains: BTreeMap<u16, (Vec<u16>, Vec<Extent>)>,
    cannot_limit: bool,
    is_silent: bool,
}

struct Space {
    number: u64,
    memory: RefCell<Vec<u8>>,
    mapped: u64,
}

struct Context {
    result: Shared<Option<u64>>,
    saved: bool,
}

impl Machine for Fake {
    type Space = Space;
    type Context = Context;

    fn now(&self) -> u64 {
        self.now.get()
    }

    fn log(&self, line: fmt::Arguments) {
        self.log.borrow_mut().push(line.to_string());
    }

    fn space_create(&mut self, program: &Memory) -> Option<(Space, u64, u64)> {
        if program.extents[0].address == BROKEN_PROGRAM {
            return None;
        }
        self.spaces += 1;
        self.live_spaces += 1;
        let space = Space {
            number: self.spaces,
            memory: RefCell::new(vec![0; MEMORY as usize]),
            mapped: 0x10_0000,
        };
        Some((space, 0x10, 0x20))
    }

    fn space_map(&mut self, space: &mut Space, memory: &Memory, _: bool) -> Option<u64> {
        let address = space.mapped;
        space.mapped += memory.bytes;
        Some(address)
    }

    fn space_destroy(&mut self, _: Space) {
        self.live_spaces -= 1;
    }

    fn read(&self, space: &Space, address: u64, buffer: &mut [u8]) -> bool {
        let memory = space.memory.borrow();
        let end = address.saturating_add(buffer.len() as u64);
        let Some(source) = memory.get(address as usize..end as usize) else {
            return false;
        };
        buffer.copy_from_slice(source);
        true
    }

    fn write(&self, space: &Space, address: u64, data: &[u8]) -> bool {
        let mut memory = space.memory.borrow_mut();
        let end = address.saturating_add(data.len() as u64);
        let Some(target) = memory.get_mut(address as usize..end as usize) else {
            return false;
        };
        target.copy_from_slice(data);
        true
    }

    fn physical(&self, space: &Space, address: u64) -> Option<u64> {
        (address < MEMORY).then_some(space.number << 32 | address)
    }

    fn is_user_address(&self, address: u64) -> bool {
        address < 1 << 47
    }

    fn frames_allocate(&mut self, bytes: u64, _: bool) -> Option<Vec<Extent>> {
        let extent = Extent {
            address: self.next_frame,
            bytes,
        };
        self.next_frame += bytes;
        self.frames.push(extent);
        Some(vec![extent])
    }

    fn frames_free(&mut self, extents: Vec<Extent>) {
        for extent in extents {
            let index = self.frames.iter().position(|&frame| frame == extent);
            self.frames.remove(index.expect("freed twice"));
        }
    }

    fn is_device_memory(&self, address: u64, _: u64) -> bool {
        address >= 0xC000_0000
    }

    fn domain_create(&mut self, devices: &[u16]) -> Result<u16, Error> {
        if self.cannot_limit {
            return Err(Error::Denied);
        }
        let number = self.domains.keys().max().unwrap_or(&0) + 1;
        self.domains.insert(number, (devices.into(), Vec::new()));
        Ok(number)
    }

    fn domain_add(&mut self, domain: u16, extent: Extent) -> bool {
        let memory = &mut self.domains.get_mut(&domain).unwrap().1;
        memory.push(extent);
        memory.len() <= 2
    }

    fn domain_remove(&mut self, domain: u16, extent: Extent) -> bool {
        let memory = &mut self.domains.get_mut(&domain).unwrap().1;
        memory.retain(|&part| part != extent);
        !self.is_silent
    }

    fn domain_end(&mut self, domain: u16) {
        assert_eq!(self.domains.remove(&domain).unwrap().1, []);
    }

    fn context_create(&mut self, _: u64, _: u64, _: u64) -> Context {
        Context {
            result: Shared::new(None),
            saved: true,
        }
    }

    fn context_result(&self, context: &mut Context, value: u64) {
        context.result.set(Some(value));
    }

    fn context_save(&self, context: &mut Context) {
        assert!(!context.saved, "saved twice");
        context.saved = true;
    }

    fn context_load(&self, context: &Context) {
        assert!(context.saved, "registers are still in another processor");
    }

    fn interrupt(&self, cpu: usize) {
        self.interrupts.borrow_mut().push(cpu);
    }

    fn port_read(&self, port: u16, _: u64) -> u64 {
        port.into()
    }

    fn port_write(&self, port: u16, width: u64, value: u64) {
        self.ports.borrow_mut().push((port, width, value));
    }

    fn power(&self, action: PowerAction) {
        self.power.borrow_mut().push(action);
    }

    fn first_cell_ended(&mut self) {
        self.first_cell_ended = true;
    }
}

/// Handles of the first cell after its start.
const SPAWNER: u64 = 1;
const HARDWARE: u64 = 2;
const DMA: u64 = 3;
const POWER: u64 = 4;
const MODULE: u64 = 5;
const BROKEN_MODULE: u64 = 6;

type System = Kernel<Fake>;

impl Kernel<Fake> {
    /// Lets a processor pick its next thread, like leaving the real kernel.
    fn go(&mut self, cpu: usize) -> Option<Id> {
        if let Next::Run { context, .. } = self.schedule(cpu) {
            context.saved = false;
        }
        self.check();
        self.cpus[cpu].current
    }

    fn poke(&self, cpu: usize, address: u64, data: &[u8]) {
        let cell = self.threads[self.cpus[cpu].current.unwrap()].cell;
        let space = self.cell(cell).space.as_ref().unwrap();
        assert!(self.machine.write(space, address, data));
    }

    fn peek(&self, cpu: usize, address: u64) -> u32 {
        let cell = self.threads[self.cpus[cpu].current.unwrap()].cell;
        let space = self.cell(cell).space.as_ref().unwrap();
        let mut data = [0; 4];
        assert!(self.machine.read(space, address, &mut data));
        u32::from_le_bytes(data)
    }

    /// Makes a call that returns at once.
    fn quick(&mut self, cpu: usize, call: Call, arguments: &[u64]) -> Result<u64, Error> {
        let mut all = [0; 6];
        all[..arguments.len()].copy_from_slice(arguments);
        let thread = self.cpus[cpu].current.unwrap();
        self.threads[thread].context.result.set(None);
        self.call(cpu, call as u64, all);
        self.check();
        assert_eq!(self.cpus[cpu].current, Some(thread), "the call blocked");
        Error::decode(self.threads[thread].context.result.get().unwrap())
    }

    /// Makes a call that blocks or ends the thread.
    fn blocking(&mut self, cpu: usize, call: Call, arguments: &[u64]) {
        let mut all = [0; 6];
        all[..arguments.len()].copy_from_slice(arguments);
        self.call(cpu, call as u64, all);
        assert_eq!(self.cpus[cpu].current, None, "the call did not block");
        self.check();
    }

    fn result(&self, thread: Id) -> Result<u64, Error> {
        Error::decode(self.threads[thread].context.result.get().unwrap())
    }

    fn channel(&mut self, cpu: usize) -> (u64, u64) {
        self.quick(cpu, Call::ChannelCreate, &[0x100]).unwrap();
        (self.peek(cpu, 0x100).into(), self.peek(cpu, 0x104).into())
    }

    fn spawn_from(
        &mut self,
        cpu: usize,
        image: u64,
        priority: u32,
        handles: &[u64],
    ) -> Result<u64, Error> {
        let list: Vec<u8> = handles
            .iter()
            .flat_map(|&handle| (handle as u32).to_le_bytes())
            .collect();
        self.poke(cpu, 0x200, &list);
        self.poke(cpu, 0x300, b"child");
        let mut request = Vec::new();
        request.extend((image as u32).to_le_bytes());
        request.extend(priority.to_le_bytes());
        for number in [1 << 20, 0x300, 5, 0x200, handles.len() as u64] {
            request.extend(number.to_le_bytes());
        }
        assert_eq!(request.len(), size_of::<SpawnRequest>());
        self.poke(cpu, 0x400, &request);
        self.quick(cpu, Call::CellSpawn, &[SPAWNER, 0x400])
    }

    /// Everything that must hold after every event.
    fn check(&self) {
        let mut references: BTreeMap<Id, usize> = BTreeMap::new();
        let mut charged: BTreeMap<u64, (usize, u64)> = BTreeMap::new();
        for (id, slot) in self.objects.iter() {
            let entry = charged.entry(slot.charge.serial).or_default();
            entry.0 += 1;
            entry.1 += slot.charge.bytes;
            match &slot.object {
                Object::Cell(cell) => {
                    let handles = cell.handles.iter().flatten().map(|handle| handle.object);
                    for object in handles.chain(cell.mapped.iter().copied()) {
                        *references.entry(object).or_default() += 1;
                    }
                    if cell.space.is_some() {
                        *references.entry(id).or_default() += 1;
                    }
                    let threads = self.threads.iter().filter(|(_, thread)| thread.cell == id);
                    assert_eq!(threads.count(), cell.threads);
                    assert_eq!(cell.space.is_some(), cell.threads > 0);
                }
                Object::Endpoint(endpoint) => {
                    assert!(endpoint.queue.len() <= MAX_QUEUE);
                    for handle in endpoint.queue.iter().filter_map(|message| message.handle) {
                        *references.entry(handle.object).or_default() += 1;
                    }
                    if let Some(peer) = endpoint.peer {
                        let Object::Endpoint(other) = &self.objects[peer].object else {
                            panic!("the peer is no endpoint");
                        };
                        assert_eq!(other.peer, Some(id));
                    }
                }
                Object::Memory(memory) => {
                    if let Some(authority) = memory.authority {
                        *references.entry(authority).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
        for (id, slot) in self.objects.iter() {
            assert_eq!(references.get(&id), Some(&slot.references), "{id:?}");
            if let Object::Cell(cell) = &slot.object {
                let used = charged.get(&cell.serial).copied().unwrap_or_default();
                assert_eq!(used.0, cell.objects);
                // Memory that a device still knows stays charged.
                assert!(used.1 <= cell.memory_used && cell.memory_used <= cell.memory_limit);
                assert!(cell.objects <= MAX_OBJECTS);
            }
        }

        for (id, thread) in self.threads.iter() {
            let queued = self.ready.iter().flatten().filter(|&&queued| queued == id);
            let running: Vec<usize> = (0..self.cpus.len())
                .filter(|&cpu| self.cpus[cpu].current == Some(id))
                .collect();
            match thread.state {
                State::Ready => assert_eq!((queued.count(), running.len()), (1, 0)),
                State::Running(cpu) => assert_eq!((queued.count(), running), (0, vec![cpu])),
                _ => assert_eq!((queued.count(), running.len()), (0, 0)),
            }
        }
        let spaces = self
            .objects
            .iter()
            .filter(|(_, slot)| matches!(&slot.object, Object::Cell(cell) if cell.space.is_some()));
        assert_eq!(spaces.count(), self.machine.live_spaces);
    }
}

fn system(cpus: usize) -> System {
    let mut kernel = Kernel::new(Fake::default(), cpus);
    for cpu in 0..cpus {
        kernel.cpu_online(cpu);
    }
    let module = |address| Memory::fixed(address, PAGE, Caching::Normal);
    kernel
        .start(
            "first",
            module(PROGRAM),
            1 << 24,
            vec![module(PROGRAM), module(BROKEN_PROGRAM)],
        )
        .unwrap();
    kernel.go(0).expect("the first cell runs");
    kernel
}

#[test]
fn messages_arrive_in_order() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    kernel.poke(0, 0, b"onetwo");
    assert_eq!(kernel.quick(0, Call::Send, &[left, 0, 3, 0]), Ok(0));
    assert_eq!(kernel.quick(0, Call::Send, &[left, 3, 3, 0]), Ok(0));
    for expected in [b"one", b"two"] {
        assert_eq!(
            kernel.quick(0, Call::Receive, &[right, 0x20, 8, 0x40]),
            Ok(3)
        );
        assert_eq!(kernel.peek(0, 0x20).to_le_bytes()[..3], expected[..]);
    }
    assert_eq!(
        kernel.quick(0, Call::Receive, &[right, 0x20, 8, 0x40]),
        Err(Error::Empty)
    );
}

#[test]
fn a_full_queue_and_a_closed_peer_are_errors() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    for _ in 0..MAX_QUEUE {
        assert_eq!(kernel.quick(0, Call::Send, &[left, 0, 1, 0]), Ok(0));
    }
    assert_eq!(
        kernel.quick(0, Call::Send, &[left, 0, 1, 0]),
        Err(Error::Full)
    );
    assert_eq!(kernel.quick(0, Call::Close, &[right]), Ok(0));
    assert_eq!(
        kernel.quick(0, Call::Send, &[left, 0, 1, 0]),
        Err(Error::Closed)
    );
    assert_eq!(
        kernel.quick(0, Call::Receive, &[left, 0, 8, 0x40]),
        Err(Error::Closed)
    );
}

#[test]
fn a_message_that_does_not_fit_stays_in_the_queue() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    kernel.quick(0, Call::Send, &[left, 0, 9, 0]).unwrap();
    for (arguments, error) in [
        ([right, 0, 8, 0x40], Error::TooLarge),
        ([right, MEMORY, 9, 0x40], Error::BadAddress),
        ([right, 0, 9, MEMORY], Error::BadAddress),
    ] {
        assert_eq!(kernel.quick(0, Call::Receive, &arguments), Err(error));
    }
    assert_eq!(kernel.quick(0, Call::Receive, &[right, 0, 9, 0x40]), Ok(9));
}

#[test]
fn rights_can_only_shrink() {
    let mut kernel = system(1);
    let (left, _) = kernel.channel(0);
    let read_only = Rights::READ.union(Rights::TRANSFER);
    let copy = kernel
        .quick(0, Call::Duplicate, &[left, read_only.0.into()])
        .unwrap();
    assert_eq!(
        kernel.quick(0, Call::Send, &[copy, 0, 1, 0]),
        Err(Error::Denied)
    );
    let again = kernel
        .quick(0, Call::Duplicate, &[copy, Rights::ALL.0.into()])
        .unwrap();
    assert_eq!(
        kernel.quick(0, Call::Send, &[again, 0, 1, 0]),
        Err(Error::Denied)
    );
    let fixed = kernel
        .quick(0, Call::Duplicate, &[left, Rights::WRITE.0.into()])
        .unwrap();
    assert_eq!(
        kernel.quick(0, Call::Duplicate, &[fixed, Rights::WRITE.0.into()]),
        Err(Error::Denied)
    );
    assert_eq!(
        kernel.quick(0, Call::Send, &[left, 0, 0, fixed]),
        Err(Error::Denied)
    );
}

#[test]
fn a_handle_arrives_with_the_chosen_rights() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    let read = u64::from(Rights::READ.0);
    let memory = kernel.quick(0, Call::MemoryCreate, &[PAGE]).unwrap();
    kernel
        .quick(0, Call::Send, &[left, 0, 0, memory, read])
        .unwrap();
    kernel
        .quick(0, Call::Receive, &[right, 0, 0, 0x40])
        .unwrap();
    let number = kernel.peek(0, 0x40).into();
    assert_eq!(
        kernel.quick(0, Call::MemoryMap, &[number, 1]),
        Err(Error::Denied)
    );
    assert!(kernel.quick(0, Call::MemoryMap, &[number, 0]).is_ok());
    assert_eq!(
        kernel.quick(0, Call::Send, &[left, 0, 0, number, u64::MAX]),
        Err(Error::Denied)
    );
}

#[test]
fn the_end_of_the_first_cell_is_noticed() {
    let mut kernel = system(2);
    kernel.spawn_from(0, MODULE, 1, &[]).unwrap();
    kernel.go(1).expect("the child runs");
    kernel.blocking(1, Call::Exit, &[0]);
    assert!(!kernel.machine.first_cell_ended);
    kernel.blocking(0, Call::Exit, &[0]);
    assert!(kernel.machine.first_cell_ended);
}

#[test]
fn a_new_cell_has_only_what_it_was_given() {
    let mut kernel = system(2);
    let (left, right) = kernel.channel(0);
    let child = kernel.spawn_from(0, MODULE, 1, &[right]).unwrap();
    assert_eq!(child, right, "the number of the moved handle is free again");
    kernel.quick(0, Call::Send, &[left, 0, 5, 0]).unwrap();

    kernel.go(1).expect("the child runs on the idle processor");
    assert_eq!(kernel.quick(1, Call::Receive, &[1, 0, 8, 0x40]), Ok(5));
    for number in [0, 2, 3, 255, 256, u64::MAX] {
        assert_eq!(
            kernel.quick(1, Call::Close, &[number]),
            Err(Error::BadHandle)
        );
    }
    assert_eq!(
        kernel.quick(1, Call::CellSpawn, &[1, 0]),
        Err(Error::WrongType)
    );
    assert_eq!(
        kernel.quick(1, Call::DeviceMemoryCreate, &[1, 0xFD00_0000, PAGE, 0]),
        Err(Error::WrongType)
    );
    assert_eq!(kernel.quick(1, Call::Power, &[1, 0]), Err(Error::WrongType));
    assert_eq!(
        kernel.quick(0, Call::CellStatus, &[child]),
        Err(Error::StillRunning)
    );
}

#[test]
fn a_failed_start_changes_nothing_or_closes_the_handles() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    assert_eq!(
        kernel.spawn_from(0, MODULE, 1, &[right, right]),
        Err(Error::BadArgument)
    );
    assert_eq!(
        kernel.spawn_from(0, MODULE, 3, &[right]),
        Err(Error::BadArgument)
    );
    assert_eq!(kernel.quick(0, Call::Send, &[right, 0, 1, 0]), Ok(0));
    assert_eq!(
        kernel.spawn_from(0, BROKEN_MODULE, 1, &[right]),
        Err(Error::BadArgument)
    );
    assert_eq!(kernel.quick(0, Call::Receive, &[left, 0, 8, 0x40]), Ok(1));
    assert_eq!(
        kernel.quick(0, Call::Receive, &[left, 0, 8, 0x40]),
        Err(Error::Closed)
    );
}

#[test]
fn a_fault_ends_only_the_guilty_cell_and_wakes_its_parent() {
    let mut kernel = system(2);
    let (left, right) = kernel.channel(0);
    let child = kernel.spawn_from(0, MODULE, 1, &[right]).unwrap();
    kernel.go(1).unwrap();
    kernel.quick(1, Call::MemoryCreate, &[5 * PAGE]).unwrap();
    assert_eq!(kernel.machine.frames.len(), 1);

    let parent = kernel.cpus[0].current.unwrap();
    kernel.poke(0, 0, &(child as u32).to_le_bytes());
    kernel.blocking(0, Call::Wait, &[0, 1, FOREVER]);
    assert_eq!(kernel.go(0), None);
    assert!(kernel.enter(1));
    kernel.fault(1, 14, 0x1234, 0xDEAD);
    kernel.check();
    assert!(kernel.machine.frames.is_empty());

    assert_eq!(kernel.go(1), Some(parent));
    assert_eq!(kernel.result(parent), Ok(0));
    let status = kernel.quick(1, Call::CellStatus, &[child]).unwrap();
    assert_eq!(ExitReason::decode(status), ExitReason::Fault(14));
    assert_eq!(
        kernel.quick(1, Call::Send, &[left, 0, 1, 0]),
        Err(Error::Closed)
    );
}

#[test]
fn a_cell_that_runs_elsewhere_is_freed_after_that_processor_noticed() {
    let mut kernel = system(2);
    let child = kernel.spawn_from(0, MODULE, 2, &[]).unwrap();
    kernel.go(1).unwrap();
    kernel.machine.interrupts.borrow_mut().clear();

    kernel.quick(0, Call::CellKill, &[child]).unwrap();
    assert_eq!(*kernel.machine.interrupts.borrow(), [1]);
    assert_eq!(kernel.machine.live_spaces, 2);
    assert_eq!(
        kernel.quick(0, Call::CellStatus, &[child]),
        Err(Error::StillRunning)
    );

    assert!(!kernel.enter(1), "its last call must be ignored");
    assert_eq!(kernel.go(1), None);
    assert_eq!(kernel.machine.live_spaces, 1);
    let status = kernel.quick(0, Call::CellStatus, &[child]).unwrap();
    assert_eq!(ExitReason::decode(status), ExitReason::Killed);
}

#[test]
fn a_more_important_thread_comes_first() {
    let mut kernel = system(1);
    let first = kernel.cpus[0].current.unwrap();
    let (left, right) = kernel.channel(0);
    kernel.spawn_from(0, MODULE, 2, &[right]).unwrap();
    kernel.tick(0);
    assert_eq!(kernel.go(0), Some(first), "batch work has to wait");

    kernel.poke(0, 0, &(left as u32).to_le_bytes());
    kernel.blocking(0, Call::Wait, &[0, 1, FOREVER]);
    let child = kernel.go(0).unwrap();
    assert_ne!(child, first);
    kernel.quick(0, Call::Send, &[1, 0, 1, 0]).unwrap();
    assert_eq!(kernel.go(0), Some(first), "the message wakes it at once");
}

#[test]
fn threads_of_one_priority_take_turns() {
    let mut kernel = system(1);
    let first = kernel.go(0);
    kernel
        .quick(0, Call::ThreadCreate, &[0x10, 0x20, 0])
        .unwrap();
    assert_eq!(kernel.go(0), first);
    kernel.tick(0);
    let second = kernel.go(0);
    assert_ne!(second, first);
    kernel.tick(0);
    assert_eq!(kernel.go(0), first);
}

#[test]
fn waiting_ends_at_the_deadline() {
    let mut kernel = system(1);
    let thread = kernel.cpus[0].current.unwrap();
    kernel.blocking(0, Call::Wait, &[0, 0, 100]);
    assert_eq!(kernel.go(0), None);
    kernel.tick(0);
    assert_eq!(kernel.go(0), None);
    kernel.machine.now.set(100);
    kernel.tick(0);
    assert_eq!(kernel.go(0), Some(thread));
    assert_eq!(kernel.result(thread), Err(Error::TimedOut));
    assert_eq!(
        kernel.quick(0, Call::Wait, &[0, 0, 100]),
        Err(Error::TimedOut)
    );
}

#[test]
fn a_futex_sleeps_only_while_the_value_is_unchanged() {
    let mut kernel = system(1);
    let first = kernel.cpus[0].current.unwrap();
    kernel
        .quick(0, Call::ThreadCreate, &[0x10, 0x20, 0])
        .unwrap();
    assert_eq!(
        kernel.quick(0, Call::FutexWait, &[0, 1, FOREVER]),
        Err(Error::Changed)
    );
    assert_eq!(
        kernel.quick(0, Call::FutexWait, &[2, 0, FOREVER]),
        Err(Error::BadArgument)
    );
    kernel.blocking(0, Call::FutexWait, &[0, 0, FOREVER]);
    kernel.go(0).unwrap();
    assert_eq!(kernel.quick(0, Call::FutexWake, &[4, 9]), Ok(0));
    assert_eq!(kernel.quick(0, Call::FutexWake, &[0, 9]), Ok(1));
    kernel.blocking(0, Call::ThreadExit, &[]);
    assert_eq!(kernel.go(0), Some(first));
    assert_eq!(kernel.result(first), Ok(0));
}

#[test]
fn closing_a_handle_wakes_a_thread_that_waits_for_it() {
    let mut kernel = system(1);
    let first = kernel.cpus[0].current.unwrap();
    let (left, _) = kernel.channel(0);
    kernel
        .quick(0, Call::ThreadCreate, &[0x10, 0x20, 0])
        .unwrap();
    kernel.poke(0, 0, &(left as u32).to_le_bytes());
    kernel.blocking(0, Call::Wait, &[0, 1, FOREVER]);
    kernel.go(0).unwrap();
    kernel.quick(0, Call::Close, &[left]).unwrap();
    kernel.blocking(0, Call::ThreadExit, &[]);
    assert_eq!(kernel.go(0), Some(first));
}

#[test]
fn memory_counts_against_the_limit_and_comes_back() {
    let mut kernel = system(1);
    let limit = 1 << 24;
    assert_eq!(
        kernel.quick(0, Call::MemoryCreate, &[limit + 1]),
        Err(Error::Limit)
    );
    assert_eq!(
        kernel.quick(0, Call::MemoryCreate, &[u64::MAX]),
        Err(Error::BadArgument)
    );
    let all = kernel.quick(0, Call::MemoryCreate, &[limit]).unwrap();
    assert_eq!(
        kernel.quick(0, Call::ChannelCreate, &[0x100]),
        Err(Error::Limit)
    );
    kernel.quick(0, Call::MemoryMap, &[all, 1]).unwrap();
    kernel.quick(0, Call::Close, &[all]).unwrap();
    assert_eq!(
        kernel.quick(0, Call::MemoryCreate, &[1]),
        Err(Error::Limit),
        "mapped memory still counts"
    );
}

#[test]
fn a_loaded_file_makes_room_with_its_last_handle() {
    const FILE: u64 = 0x80_0000;
    let mut fake = Fake::default();
    let extent = Extent {
        address: FILE,
        bytes: 3 * PAGE,
    };
    fake.frames.push(extent);
    let mut kernel = Kernel::new(fake, 1);
    kernel.cpu_online(0);
    let program = Memory::fixed(PROGRAM, PAGE, Caching::Normal);
    let file = Memory::loaded(FILE, 2 * PAGE + 5);
    kernel.start("first", program, PAGE, vec![file]).unwrap();
    kernel.go(0).unwrap();
    let before = kernel.quick(0, Call::MemoryCreate, &[1]).unwrap();
    let file = before - 1;
    let size = kernel.quick(0, Call::MemorySize, &[file]);
    assert_eq!(size, Ok(2 * PAGE + 5));
    let copy = kernel.quick(0, Call::Duplicate, &[file, Rights::ALL.0.into()]);
    kernel.quick(0, Call::Close, &[file]).unwrap();
    assert!(kernel.machine.frames.contains(&extent));
    kernel.quick(0, Call::Close, &[copy.unwrap()]).unwrap();
    assert!(!kernel.machine.frames.contains(&extent));
}

#[test]
fn a_cell_cannot_fill_the_kernel_with_objects() {
    let mut kernel = system(1);
    // What is on its way counts too, and the cell has fewer handles than objects.
    let channels: Vec<_> = (0..4).map(|_| kernel.channel(0).0).collect();
    let mut created = 2 * channels.len();
    let error = loop {
        match kernel.quick(0, Call::MemoryCreate, &[1]) {
            Ok(memory) => {
                created += 1;
                let _ = channels.iter().find(|&&channel| {
                    let message = [channel, 0, 0, memory, Rights::ALL.0.into()];
                    kernel.quick(0, Call::Send, &message).is_ok()
                });
            }
            Err(error) => break error,
        }
    };
    assert_eq!((created, error), (MAX_OBJECTS, Error::Limit));
}

#[test]
fn a_failed_channel_leaves_nothing_behind() {
    let mut kernel = system(1);
    let before = kernel.objects.iter().count();
    assert_eq!(
        kernel.quick(0, Call::ChannelCreate, &[MEMORY - 4]),
        Err(Error::BadAddress)
    );
    let rest = (1 << 24) - CHANNEL_COST / 2;
    let filler = kernel.quick(0, Call::MemoryCreate, &[rest]).unwrap();
    assert_eq!(
        kernel.quick(0, Call::ChannelCreate, &[0x100]),
        Err(Error::Limit)
    );
    kernel.quick(0, Call::Close, &[filler]).unwrap();
    assert_eq!(kernel.objects.iter().count(), before);
}

#[test]
fn a_channel_cannot_travel_through_itself() {
    let mut kernel = system(1);
    let (left, right) = kernel.channel(0);
    for moved in [left, right] {
        assert_eq!(
            kernel.quick(0, Call::Send, &[left, 0, 0, moved, Rights::ALL.0.into()]),
            Err(Error::BadArgument)
        );
    }
}

#[test]
fn normal_memory_is_not_device_memory() {
    let mut kernel = system(1);
    for (address, bytes, error) in [
        (0x10_0000, PAGE, Error::Denied),
        (0xC000_0001, PAGE, Error::BadArgument),
        (0xC000_0000, 0, Error::BadArgument),
        (u64::MAX - PAGE + 1, PAGE, Error::BadArgument),
    ] {
        assert_eq!(
            kernel.quick(0, Call::DeviceMemoryCreate, &[HARDWARE, address, bytes, 0]),
            Err(error)
        );
    }
    let screen = [HARDWARE, 0xC000_0000, PAGE, 1];
    assert!(kernel.quick(0, Call::DeviceMemoryCreate, &screen).is_ok());
}

#[test]
fn ports_stay_in_their_range() {
    let mut kernel = system(1);
    assert_eq!(
        kernel.quick(0, Call::PortsCreate, &[HARDWARE, 0xFFFF, 2]),
        Err(Error::BadArgument)
    );
    let ports = kernel
        .quick(0, Call::PortsCreate, &[HARDWARE, 0x60, 5])
        .unwrap();
    assert_eq!(kernel.quick(0, Call::PortRead, &[ports, 4, 1]), Ok(0x64));
    for (offset, width) in [(5, 1), (4, 2), (0, 3), (0, 8), (u64::MAX, 1)] {
        assert_eq!(
            kernel.quick(0, Call::PortRead, &[ports, offset, width]),
            Err(Error::BadArgument)
        );
    }
    kernel
        .quick(0, Call::PortWrite, &[ports, 1, 1, 0xED])
        .unwrap();
    assert_eq!(*kernel.machine.ports.borrow(), [(0x61, 1, 0xED)]);
}

#[test]
fn memory_known_to_a_device_is_never_reused() {
    let mut kernel = system(1);
    let normal = kernel.quick(0, Call::MemoryCreate, &[PAGE]).unwrap();
    assert_eq!(
        kernel.quick(0, Call::MemoryPhysical, &[normal]),
        Err(Error::Denied)
    );
    let shared = kernel.quick(0, Call::DmaCreate, &[DMA, PAGE]).unwrap();
    kernel.quick(0, Call::MemoryPhysical, &[shared]).unwrap();
    kernel.quick(0, Call::Close, &[shared]).unwrap();
    kernel.quick(0, Call::Close, &[normal]).unwrap();
    assert_eq!(kernel.machine.frames.len(), 1);
    assert_eq!(
        kernel.quick(0, Call::MemoryCreate, &[1 << 24]),
        Err(Error::Limit),
        "the memory is gone, so it still counts"
    );
}

/// An authority for two devices, made from the general one.
fn limited(kernel: &mut System) -> Result<u64, Error> {
    kernel.poke(0, 0x500, &[0xA0, 0, 0, 0, 0x00, 1, 0, 0]);
    kernel.quick(0, Call::DmaLimit, &[DMA, 0x500, 2])
}

#[test]
fn devices_reach_only_the_memory_of_their_authority() {
    let mut kernel = system(1);
    let dma = limited(&mut kernel).unwrap();
    let first = kernel.quick(0, Call::DmaCreate, &[dma, PAGE]).unwrap();
    let address = kernel.quick(0, Call::MemoryPhysical, &[first]).unwrap();
    kernel.quick(0, Call::DmaCreate, &[DMA, PAGE]).unwrap();
    let bytes = PAGE;
    let expected = (vec![0xA0, 0x100], vec![Extent { address, bytes }]);
    assert_eq!(kernel.machine.domains[&1], expected);

    kernel.quick(0, Call::Close, &[dma]).unwrap();
    assert_eq!(kernel.machine.domains.len(), 1, "its memory is still there");
    let used = kernel.machine.frames.len();
    kernel.quick(0, Call::Close, &[first]).unwrap();
    assert!(kernel.machine.domains.is_empty());
    assert_eq!(
        kernel.machine.frames.len(),
        used - 1,
        "it can be used again"
    );
}

#[test]
fn memory_a_device_may_still_reach_is_never_reused() {
    let mut kernel = system(1);
    let dma = limited(&mut kernel).unwrap();
    kernel.machine.is_silent = true;
    let memory = kernel.quick(0, Call::DmaCreate, &[dma, PAGE]).unwrap();
    kernel.quick(0, Call::Close, &[memory]).unwrap();
    assert_eq!(kernel.machine.frames.len(), 1);
    let all = kernel.quick(0, Call::MemoryCreate, &[1 << 24]);
    assert_eq!(all, Err(Error::Limit), "it still counts");

    kernel.machine.is_silent = false;
    for _ in 0..2 {
        kernel.quick(0, Call::DmaCreate, &[dma, PAGE]).unwrap();
    }
    let third = kernel.quick(0, Call::DmaCreate, &[dma, PAGE]);
    assert_eq!(third, Err(Error::NoMemory), "the tables are full");
    assert_eq!(kernel.machine.domains[&1].1.len(), 2);
    assert_eq!(kernel.machine.frames.len(), 3);
}

#[test]
fn only_the_general_authority_chooses_devices() {
    let mut kernel = system(1);
    let dma = limited(&mut kernel).unwrap();
    for (arguments, error) in [
        ([dma, 0x500, 1], Error::WrongType),
        ([HARDWARE, 0x500, 1], Error::WrongType),
        ([DMA, 0x500, 65], Error::TooLarge),
        ([DMA, MEMORY, 1], Error::BadAddress),
    ] {
        assert_eq!(kernel.quick(0, Call::DmaLimit, &arguments), Err(error));
    }
    kernel.poke(0, 0x500, &[0, 0, 1, 0]);
    let strange = kernel.quick(0, Call::DmaLimit, &[DMA, 0x500, 1]);
    assert_eq!(strange, Err(Error::BadArgument));
    let none = kernel.quick(0, Call::DmaLimit, &[DMA, 0, 0]);
    assert!(none.is_ok(), "a driver without a device");

    kernel.machine.cannot_limit = true;
    assert_eq!(limited(&mut kernel), Err(Error::Denied));
}

/// Sends the only handles of two channels through each other.
fn lose_channels(kernel: &mut System, cpu: usize) {
    let (first, first_end) = kernel.channel(cpu);
    let (second, second_end) = kernel.channel(cpu);
    let all = Rights::ALL.0.into();
    let memory = kernel.quick(cpu, Call::MemoryCreate, &[PAGE]).unwrap();
    for (through, moved) in [(first, memory), (first, second_end), (second, first_end)] {
        kernel
            .quick(cpu, Call::Send, &[through, 0, 9, moved, all])
            .unwrap();
    }
    for handle in [first, second] {
        kernel.quick(cpu, Call::Close, &[handle]).unwrap();
    }
}

#[test]
fn channels_inside_of_each_other_end_with_their_cell() {
    let mut kernel = system(2);
    let before = kernel.objects.iter().count();
    for _ in 0..3 {
        let (left, right) = kernel.channel(0);
        let child = kernel.spawn_from(0, MODULE, 1, &[right]).unwrap();
        kernel.go(1).unwrap();
        lose_channels(&mut kernel, 1);
        let (_, kept) = kernel.channel(1);
        let all = Rights::ALL.0.into();
        kernel.quick(1, Call::Send, &[1, 0, 0, kept, all]).unwrap();
        kernel.blocking(1, Call::Exit, &[0]);
        let kept = kernel.quick(0, Call::Receive, &[left, 0, 8, 0x40]);
        assert_eq!(kept, Ok(0), "what others can reach stays");
        let kept = kernel.peek(0, 0x40).into();
        for handle in [left, kept, child] {
            kernel.quick(0, Call::Close, &[handle]).unwrap();
        }
        assert_eq!(kernel.objects.iter().count(), before);
        assert!(kernel.machine.frames.is_empty());
    }
}

#[test]
fn a_full_handle_table_recovers() {
    let mut kernel = system(1);
    let mut last = 0;
    while let Ok(copy) = kernel.quick(0, Call::Duplicate, &[MODULE, 15]) {
        last = copy;
    }
    assert_eq!(kernel.spawn_from(0, MODULE, 1, &[]), Err(Error::Limit));
    kernel.quick(0, Call::Close, &[last]).unwrap();
    assert_eq!(kernel.spawn_from(0, MODULE, 1, &[]), Ok(last));
}

#[test]
fn channels_are_limited_for_the_whole_system() {
    let mut kernel = system(2);
    let mut channels = 0;
    let error = loop {
        kernel.spawn_from(0, MODULE, 1, &[]).unwrap();
        kernel.go(1).unwrap();
        let error = loop {
            match kernel.quick(1, Call::ChannelCreate, &[0x100]) {
                Ok(_) => channels += 1,
                Err(error) => break error,
            }
        };
        if error != Error::Limit {
            break error;
        }
        kernel.poke(1, 0, &7u32.to_le_bytes());
        kernel.blocking(1, Call::FutexWait, &[0, 7, FOREVER]);
    };
    assert_eq!((channels, error), (MAX_CHANNELS, Error::NoMemory));
}

#[test]
fn power_needs_its_handle() {
    let mut kernel = system(1);
    assert_eq!(
        kernel.quick(0, Call::Power, &[DMA, 0]),
        Err(Error::WrongType)
    );
    assert_eq!(
        kernel.quick(0, Call::Power, &[POWER, 7]),
        Err(Error::BadArgument)
    );
    kernel.quick(0, Call::Power, &[POWER, 0]).unwrap();
    assert_eq!(*kernel.machine.power.borrow(), [PowerAction::Shutdown]);
}

#[test]
fn log_lines_cannot_pretend_to_be_from_the_kernel() {
    let mut kernel = system(1);
    kernel.poke(0, 0, b"a\nkernel: b");
    kernel.quick(0, Call::Log, &[0, 11]).unwrap();
    let log = kernel.machine.log.borrow();
    assert_eq!(log.last().unwrap(), "[first] a kernel: b");
}

struct Random(u64);

impl Random {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % below
    }
}

/// Hostile cells: random calls with random but often valid arguments on
/// several processors. `check` runs after every single event.
#[test]
fn random_calls_never_break_the_kernel() {
    let mut spawned = 0;
    for seed in 1..=300 {
        let mut random = Random(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let mut kernel = system(3);
        for _ in 0..1500 {
            let cpu = random.next(3) as usize;
            kernel.machine.now.set(kernel.machine.now() + 1);
            if kernel.cpus[cpu].current.is_none() || !kernel.enter(cpu) {
                kernel.tick(cpu);
                kernel.go(cpu);
                continue;
            }
            // The first cell keeps its handles and lives on, so that it can
            // always start new victims.
            let thread = kernel.cpus[cpu].current.unwrap();
            let is_first = kernel.cell(kernel.threads[thread].cell).serial == 1;
            match random.next(40) {
                0 if !is_first => kernel.fault(cpu, 14, 0, 0),
                1..=6 => kernel.tick(cpu),
                7..=10 => {
                    let image = [MODULE, BROKEN_MODULE, random.next(16)][random.next(3) as usize];
                    let priority = random.next(3) as u32;
                    let list: Vec<u64> = (0..random.next(3)).map(|_| 7 + random.next(8)).collect();
                    let result = kernel.spawn_from(cpu, image, priority, &list);
                    spawned += usize::from(result.is_ok());
                }
                _ => {
                    let call = random.next(27);
                    let arguments = [0; 6].map(|_: u64| match random.next(8) {
                        0 => 0,
                        1..=4 => random.next(16),
                        5 => random.next(MEMORY),
                        6 => PAGE * random.next(64),
                        _ => {
                            let bits = random.next(60);
                            random.next(u64::MAX >> bits)
                        }
                    });
                    let gives_up_power = match Call::from_number(call) {
                        Some(Call::Exit | Call::ThreadExit) => true,
                        Some(Call::Close) => arguments[0] <= BROKEN_MODULE,
                        Some(Call::Send) => (1..=BROKEN_MODULE).contains(&arguments[3]),
                        _ => false,
                    };
                    if !(is_first && gives_up_power) {
                        kernel.call(cpu, call, arguments);
                    }
                }
            }
            kernel.check();
            kernel.go(cpu);
        }
    }
    assert!(spawned > 1000, "only {spawned} cells, the test is too tame");
}
