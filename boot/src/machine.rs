//! Connects the kernel state machine to the processor.

use alloc::vec::Vec;
use core::{
    cell::UnsafeCell,
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};
use evolos_api::{Error, PAGE, PowerAction, SYSCALL_VECTOR};
use evolos_kernel::{
    Caching, Extent, Kernel, Machine, Memory, Next, elf,
    frames::{Frames, LARGE_PAGE},
    paging::{self, NOT_EXECUTABLE, USER, WRITABLE},
};

use crate::{
    apic,
    console::{self, println},
    cpu::{self, ExtendedState, Lock, Registers},
    heap,
    iommu::Iommu,
    version,
};

/// Address space of a cell. Everything below belongs to the kernel.
const PROGRAM_START: u64 = 0x0080_0000_0000;
const PROGRAM_END: u64 = 0x0090_0000_0000;
const STACK_END: u64 = 0x009F_0000_0000;
const STACK_BYTES: u64 = 256 << 10;
const MAPPINGS_START: u64 = 0x00A0_0000_0000;
/// Far away from the end of the lower half, where returning to a cell could
/// raise an exception in the kernel.
const USER_END: u64 = 0x7000_0000_0000;

const MAX_PROGRAM_FILE: u64 = 16 << 20;
const MAX_PROGRAM_MEMORY: u64 = 64 << 20;
/// New cells and memory must leave this much of the kernel heap. Full queues in
/// all channels need up to 18 MB.
const HEAP_RESERVE: usize = 24 << 20;

pub struct Space {
    root: u64,
    tables: Vec<u64>,
    program: Vec<Extent>,
    next: u64,
}

#[repr(C)]
pub struct Context {
    extended: ExtendedState,
    registers: Registers,
}

pub struct Processor {
    pub id: u32,
    /// See [`cpu::CPU_PAGES`].
    pub pages: u64,
}

pub struct X86 {
    pub frames: Frames,
    pub processors: Vec<Processor>,
    /// Address ranges that hold memory.
    pub memory: Vec<(u64, u64)>,
    /// Address ranges of devices the kernel keeps to itself.
    pub reserved: Vec<(u64, u64)>,
    pub physical_end: u64,
    pub iommu: Option<Iommu>,
}

fn clear(address: u64, bytes: u64) {
    // SAFETY: Only called for frames that were just taken.
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, bytes as usize) }
}

fn whole_pages(bytes: u64) -> u64 {
    bytes.next_multiple_of(PAGE)
}

impl X86 {
    fn new_page(&mut self) -> Option<u64> {
        let page = self.frames.allocate_page()?;
        clear(page, PAGE);
        Some(page)
    }

    fn map(&mut self, space: &mut Space, address: u64, extents: &[Extent], flags: u64) -> bool {
        let bytes: u64 = extents.iter().map(|part| whole_pages(part.bytes)).sum();
        // Checked before, because a half finished mapping could not be undone.
        let needed = paging::tables_needed(bytes) + 2 * extents.len() as u64;
        if self.frames.free_pages() < needed {
            return false;
        }
        let mut address = address;
        for extent in extents {
            let bytes = whole_pages(extent.bytes);
            // SAFETY: The tables belong to this space alone.
            unsafe {
                paging::map(
                    space.root,
                    address,
                    extent.address,
                    bytes,
                    flags | USER,
                    &mut || {
                        let page = self.new_page().expect("checked before");
                        space.tables.push(page);
                        page
                    },
                );
            }
            address += bytes;
        }
        true
    }

    /// Zeroed memory that is part of the program itself.
    fn map_new(&mut self, space: &mut Space, address: u64, bytes: u64, flags: u64) -> bool {
        let Some(extents) = self.frames_allocate(bytes, false) else {
            return false;
        };
        space.program.extend(&extents);
        self.map(space, address, &extents, flags)
    }

    fn load(&mut self, space: &mut Space, file: &[u8]) -> Option<u64> {
        let program = elf::parse(file, PROGRAM_START, PROGRAM_END)?;
        let mut left = MAX_PROGRAM_MEMORY;
        for segment in &program.segments {
            let start = segment.address & !(PAGE - 1);
            let bytes = whole_pages(segment.address + segment.bytes) - start;
            left = left.checked_sub(bytes)?;
            let mut flags = 0;
            if segment.writable {
                flags |= WRITABLE;
            }
            if !segment.executable {
                flags |= NOT_EXECUTABLE;
            }
            if !self.map_new(space, start, bytes, flags)
                || !copy(
                    space,
                    segment.address,
                    segment.data.len() as u64,
                    false,
                    |physical, done, part| {
                        // SAFETY: These frames were just taken for the program.
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                segment.data[done..].as_ptr(),
                                physical as *mut u8,
                                part,
                            );
                        }
                    },
                )
            {
                return None;
            }
        }
        let stack = STACK_END - STACK_BYTES;
        self.map_new(space, stack, STACK_BYTES, WRITABLE | NOT_EXECUTABLE)
            .then_some(program.entry)
    }
}

/// Calls `part` with the physical address, the bytes before it and the length
/// of every piece. Checks all of them first, so nothing happens on failure.
fn copy(
    space: &Space,
    address: u64,
    bytes: u64,
    writable: bool,
    mut part: impl FnMut(u64, usize, usize),
) -> bool {
    let Some(end) = address.checked_add(bytes).filter(|&end| end <= USER_END) else {
        return false;
    };
    for check in [true, false] {
        let mut position = address;
        while position < end {
            let length = (PAGE - position % PAGE).min(end - position);
            // SAFETY: The space was built by this module.
            let physical = unsafe { paging::translate(space.root, position, writable) };
            let Some(physical) = physical else {
                return false;
            };
            if !check {
                part(physical, (position - address) as usize, length as usize);
            }
            position += length;
        }
    }
    true
}

impl Machine for X86 {
    type Space = Space;
    type Context = Context;

    fn now(&self) -> u64 {
        apic::now()
    }

    fn log(&self, line: fmt::Arguments) {
        let milliseconds = apic::now() / 1_000_000;
        println!(
            "[{:4}.{:03}] {line}",
            milliseconds / 1000,
            milliseconds % 1000
        );
    }

    fn space_create(&mut self, program: &Memory) -> Option<(Space, u64, u64)> {
        if program.bytes > MAX_PROGRAM_FILE
            || program.caching != Caching::Normal
            || heap::free() < HEAP_RESERVE
        {
            return None;
        }
        // A copy, because another cell could change the file while it is read.
        let mut file = Vec::new();
        file.try_reserve_exact(program.bytes as usize).ok()?;
        for extent in &program.extents {
            let bytes = extent.bytes.min(program.bytes - file.len() as u64);
            // SAFETY: Memory objects of the kernel name existing memory.
            file.extend_from_slice(unsafe {
                core::slice::from_raw_parts(extent.address as *const u8, bytes as usize)
            });
        }

        let root = self.new_page()?;
        let mut space = Space {
            root,
            tables: Vec::new(),
            program: Vec::new(),
            next: MAPPINGS_START,
        };
        match self.load(&mut space, &file) {
            Some(entry) => Some((space, entry, STACK_END)),
            None => {
                self.space_destroy(space);
                None
            }
        }
    }

    fn space_map(&mut self, space: &mut Space, memory: &Memory, writable: bool) -> Option<u64> {
        // The same position inside of a large page allows large pages.
        let address = space.next + memory.extents[0].address % LARGE_PAGE;
        let end = address.checked_add(whole_pages(memory.bytes))?;
        // An unmapped gap catches accesses behind the end.
        let next = end.checked_next_multiple_of(LARGE_PAGE)? + LARGE_PAGE;
        if next > USER_END {
            return None;
        }
        let mut flags = NOT_EXECUTABLE | paging::cache_flags(memory.caching);
        if writable {
            flags |= WRITABLE;
        }
        if !self.map(space, address, &memory.extents, flags) {
            return None;
        }
        space.next = next;
        if memory.caching == Caching::WriteCombining {
            self.log(format_args!("a cell draws the screen from now on"));
            console::hide();
        }
        Some(address)
    }

    fn space_destroy(&mut self, space: Space) {
        for page in space.tables.into_iter().chain([space.root]) {
            self.frames.release(Extent {
                address: page,
                bytes: PAGE,
            });
        }
        self.frames_free(space.program);
    }

    fn read(&self, space: &Space, address: u64, buffer: &mut [u8]) -> bool {
        copy(
            space,
            address,
            buffer.len() as u64,
            false,
            |physical, done, bytes| {
                // SAFETY: The page belongs to the cell, which may change it at the
                // same time. The copy is only used afterwards.
                unsafe {
                    core::ptr::copy(physical as *const u8, buffer[done..].as_mut_ptr(), bytes);
                }
            },
        )
    }

    fn write(&self, space: &Space, address: u64, data: &[u8]) -> bool {
        copy(
            space,
            address,
            data.len() as u64,
            true,
            |physical, done, bytes| {
                // SAFETY: As in `read`.
                unsafe {
                    core::ptr::copy(data[done..].as_ptr(), physical as *mut u8, bytes);
                }
            },
        )
    }

    fn physical(&self, space: &Space, address: u64) -> Option<u64> {
        // SAFETY: The space was built by this module.
        self.is_user_address(address)
            .then(|| unsafe { paging::translate(space.root, address, false) })?
    }

    fn is_user_address(&self, address: u64) -> bool {
        (PROGRAM_START..USER_END).contains(&address)
    }

    fn frames_allocate(&mut self, bytes: u64, for_devices: bool) -> Option<Vec<Extent>> {
        if heap::free() < HEAP_RESERVE {
            return None;
        }
        let extents = if for_devices {
            alloc::vec![self.frames.allocate_for_device(bytes)?]
        } else {
            self.frames.allocate(bytes)?
        };
        for extent in &extents {
            clear(extent.address, extent.bytes);
        }
        Some(extents)
    }

    fn frames_free(&mut self, extents: Vec<Extent>) {
        for extent in extents {
            self.frames.release(extent);
        }
    }

    fn is_device_memory(&self, address: u64, bytes: u64) -> bool {
        let end = address + bytes;
        end <= self.physical_end
            && !self
                .memory
                .iter()
                .chain(&self.reserved)
                .any(|&(start, stop)| address < stop && start < end)
    }

    fn domain_create(&mut self, devices: &[u16]) -> Result<u16, Error> {
        let iommu = self.iommu.as_mut().ok_or(Error::Denied)?;
        iommu
            .create(devices, &mut self.frames)
            .ok_or(Error::NoMemory)
    }

    fn domain_add(&mut self, domain: u16, extent: Extent) -> bool {
        let iommu = self.iommu.as_mut();
        iommu.is_some_and(|iommu| iommu.add(domain, extent, &mut self.frames))
    }

    fn domain_remove(&mut self, domain: u16, extent: Extent) -> bool {
        let iommu = self.iommu.as_mut();
        iommu.is_some_and(|iommu| iommu.remove(domain, extent))
    }

    fn domain_end(&mut self, domain: u16) {
        if let Some(iommu) = &mut self.iommu {
            iommu.end(domain, &mut self.frames);
        }
    }

    fn context_create(&mut self, entry: u64, stack: u64, argument: u64) -> Context {
        Context {
            extended: ExtendedState::new(),
            registers: Registers {
                rdi: argument,
                rip: entry,
                cs: cpu::USER_CODE,
                flags: 0x202,
                // As after a call, which the calling convention expects.
                rsp: (stack & !15) - 8,
                ss: cpu::USER_DATA,
                ..Registers::default()
            },
        }
    }

    fn context_result(&self, context: &mut Context, value: u64) {
        context.registers.rax = value;
    }

    fn context_save(&self, context: &mut Context) {
        context.extended.save();
    }

    fn context_load(&self, context: &Context) {
        context.extended.load();
    }

    fn interrupt(&self, cpu: usize) {
        apic::wake(self.processors[cpu].id);
    }

    fn port_read(&self, port: u16, width: u64) -> u64 {
        cpu::port_read(port, width)
    }

    fn port_write(&self, port: u16, width: u64, value: u64) {
        cpu::port_write(port, width, value);
    }

    fn power(&self, action: PowerAction) {
        self.log(format_args!("power: {action:?}"));
        console::flush();
        crate::power(action)
    }

    fn first_cell_ended(&mut self) {
        panic!("the first cell has ended");
    }
}

/// Writes to the log what devices have tried since the last time.
fn log_faults(machine: &mut X86) {
    let Some(mut iommu) = machine.iommu.take() else {
        return;
    };
    iommu.look_for_faults(|fault| machine.log(format_args!("{fault}")));
    machine.iommu = Some(iommu);
}

struct Shared(UnsafeCell<Option<Kernel<X86>>>);

// SAFETY: Only the holder of `LOCK` uses the content.
unsafe impl Sync for Shared {}

static KERNEL: Shared = Shared(UnsafeCell::new(None));
static LOCK: Lock = Lock::new();
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Takes the lock forever if the system has stopped.
fn lock() -> &'static mut Kernel<X86> {
    LOCK.acquire();
    if STOPPED.load(Ordering::Relaxed) {
        cpu::halt();
    }
    // SAFETY: This processor holds the lock.
    unsafe { &mut *KERNEL.0.get() }
        .as_mut()
        .expect("the kernel has started")
}

/// Hands the system over to the kernel. The other processors wait for the lock
/// meanwhile, so `prepare` may still use the heap.
pub fn run(kernel: Kernel<X86>, prepare: impl FnOnce(&mut Kernel<X86>)) -> ! {
    LOCK.acquire();
    // SAFETY: This processor holds the lock.
    let kernel = unsafe { &mut *KERNEL.0.get() }.insert(kernel);
    prepare(kernel);
    console::buffer();
    kernel.cpu_online(0);
    continue_with_next(kernel, 0)
}

/// First step of every other processor inside of the kernel.
pub fn join(cpu: usize) -> ! {
    let kernel = lock();
    kernel.cpu_online(cpu);
    continue_with_next(kernel, cpu)
}

fn continue_with_next(kernel: &mut Kernel<X86>, cpu: usize) -> ! {
    let pages = kernel.machine.processors[cpu].pages;
    cpu::check_stack(pages);
    console::drain();
    // SAFETY: The pages belong to this processor. A space that is in use stays
    // until its thread has entered the kernel again.
    unsafe {
        match kernel.schedule(cpu) {
            Next::Run { space, context } => {
                cpu::place_space(pages, space.root);
                let registers = cpu::place_registers(pages, &context.registers);
                LOCK.release();
                cpu::leave(registers, pages)
            }
            Next::Idle => {
                LOCK.release();
                cpu::idle(pages)
            }
        }
    }
}

/// Every interrupt, exception and kernel call arrives here.
pub extern "sysv64" fn enter(saved: *mut Registers, cpu: usize) -> ! {
    const TIMER: u64 = apic::TIMER_VECTOR as u64;
    const SPURIOUS: u64 = apic::SPURIOUS_VECTOR as u64;
    const SYSCALL: u64 = SYSCALL_VECTOR as u64;

    // SAFETY: `entry.s` saved them on a page of this processor. Exceptions use
    // a page that is not overwritten soon, but the next cell must not see them.
    let registers = unsafe {
        let registers = saved.read();
        if registers.vector < 32 {
            saved.write_volatile(Registers::default());
        }
        registers
    };
    let vector = registers.vector;
    let address = cpu::fault_address();
    if vector == cpu::NMI && STOPPED.load(Ordering::Relaxed) {
        cpu::halt();
    }
    let in_kernel = registers.cs & 3 == 0;
    let unexpected = matches!(vector, cpu::NMI | cpu::DOUBLE_FAULT | cpu::MACHINE_CHECK);
    if unexpected || in_kernel && vector < 32 {
        panic!(
            "exception {vector} (error {:#x}) at {:#x}, address {address:#x}, stack {:#x}",
            registers.error, registers.rip, registers.rsp
        );
    }

    let kernel = lock();
    if vector >= 32 && vector != SYSCALL && vector != SPURIOUS {
        apic::end_of_interrupt();
    }
    let from_cell = !in_kernel && kernel.enter(cpu);
    if vector == TIMER {
        kernel.tick(cpu);
        if cpu == 0 {
            log_faults(&mut kernel.machine);
        }
    }
    if from_cell {
        if let Some(context) = kernel.context(cpu) {
            context.registers = registers;
        }
        if vector == SYSCALL {
            let Registers {
                rax,
                rdi,
                rsi,
                rdx,
                r10,
                r8,
                r9,
                ..
            } = registers;
            kernel.call(cpu, rax, [rdi, rsi, rdx, r10, r8, r9]);
        } else if vector < 32 {
            kernel.fault(cpu, vector as u32, registers.rip, address);
        }
    }
    continue_with_next(kernel, cpu)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    if !STOPPED.swap(true, Ordering::Relaxed) {
        if apic::now() > 0 {
            apic::stop_others();
        }
        console::show_panic();
        println!("PANIC: EvolOS had to stop. {}", info.message());
        if let Some(location) = info.location() {
            println!("{location}");
        }
        // Until the clock runs, the firmware restarts the PC.
        if version::is_trial() && apic::now() > 0 {
            println!("The version before this one starts in 10 seconds.");
            apic::pause(10_000_000_000);
            crate::power(PowerAction::Reboot);
        }
        println!("Please switch the PC off and on again.");
    }
    cpu::halt()
}
