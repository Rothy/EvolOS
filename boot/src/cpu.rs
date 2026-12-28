//! Everything that is specific to one processor: tables, control registers,
//! the way into the kernel and out of it.

use core::{
    arch::{asm, global_asm, x86_64::__cpuid_count},
    mem::{offset_of, size_of},
    sync::atomic::{AtomicBool, Ordering},
};
use evolos_api::{PAGE, SYSCALL_VECTOR};
use evolos_kernel::paging::PAGE_ATTRIBUTES;

global_asm!(include_str!("entry.s"));

unsafe extern "sysv64" {
    static evolos_entry_start: u8;
    static evolos_entry_end: u8;
    fn evolos_leave(registers: *const Registers, root: u64) -> !;
    fn evolos_idle(stack: u64) -> !;
}

const KERNEL_CODE: u16 = 0x08;
const TASK: u16 = 0x28;
pub const USER_DATA: u64 = 0x18 | 3;
pub const USER_CODE: u64 = 0x20 | 3;

pub const NMI: u64 = 2;
pub const DOUBLE_FAULT: u64 = 8;
pub const MACHINE_CHECK: u64 = 18;

/// Saved by `entry.s` in this order.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Registers {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
    pub cs: u64,
    pub flags: u64,
    pub rsp: u64,
    pub ss: u64,
}

pub type Handler = extern "sysv64" fn(*mut Registers, usize) -> !;

/// The beginning of an entry page, see `entry.s`.
#[repr(C)]
struct EntryPage {
    kernel_root: u64,
    kernel_stack: u64,
    cpu: u64,
    handler: Handler,
    gdt: [u64; 7],
    task: [u32; 26],
}

/// Memory one processor needs: a page for kernel calls and interrupts, a page
/// for exceptions, which can hit the kernel itself, the kernel stack and the
/// first level of the page table that is active while a cell runs.
pub const CPU_PAGES: u64 = 3 + STACK_PAGES;
/// These pages are visible while a cell runs.
pub const VISIBLE_PAGES: u64 = 2;
/// Entries of the first level that belong to a cell. The kernel has the first.
const CELL_ENTRIES: core::ops::Range<usize> = 1..256;
const STACK_PAGES: u64 = 16;
const STACK_MARK: u64 = 0x5AFE_57AC_5AFE_57AC;

pub fn stack_end(pages: u64) -> u64 {
    pages + (2 + STACK_PAGES) * PAGE
}

/// First level of the page table for cells on this processor.
pub fn cell_root(pages: u64) -> u64 {
    stack_end(pages)
}

/// Address range of the entry code.
pub fn entry_code() -> (u64, u64) {
    (
        (&raw const evolos_entry_start) as u64,
        (&raw const evolos_entry_end) as u64,
    )
}

/// Fills the interrupt table, which takes exactly one page.
///
/// # Safety
/// `table` must be a writable page that nobody else uses.
pub unsafe fn write_interrupt_table(table: u64) {
    for vector in 0..256 {
        let stub = entry_code().0 + vector * 16;
        let second_page = vector < 32;
        // Interrupt gate. Only the kernel call may be raised by a cell.
        let gate: u64 = if vector == u64::from(SYSCALL_VECTOR) {
            0xEE00
        } else {
            0x8E00
        };
        let low = stub & 0xFFFF
            | u64::from(KERNEL_CODE) << 16
            | u64::from(second_page) << 32
            | gate << 32
            | (stub >> 16 & 0xFFFF) << 48;
        // SAFETY: 256 entries of 16 bytes fit into the page.
        unsafe {
            let entry = (table as *mut [u64; 2]).add(vector as usize);
            entry.write([low, stub >> 32]);
        }
    }
}

/// Prepares the memory of a processor.
///
/// # Safety
/// `pages` must be [`CPU_PAGES`] zeroed pages that nobody else uses.
pub unsafe fn prepare(pages: u64, cpu: usize, kernel_root: u64, handler: Handler) {
    let stack_bottom = pages + 2 * PAGE;
    let task = pages + offset_of!(EntryPage, task) as u64;
    let limit = size_of::<[u32; 26]>() as u64 - 1;
    let gdt = [
        0,
        0x00AF_9B00_0000_FFFF,
        0x00CF_9300_0000_FFFF,
        0x00CF_F300_0000_FFFF,
        0x00AF_FB00_0000_FFFF,
        limit | (task & 0xFF_FFFF) << 16 | 0x89 << 40 | (task >> 24 & 0xFF) << 56,
        task >> 32,
    ];
    let mut segment = [0u32; 26];
    let first_stack = pages + PAGE;
    let second_stack = pages + 2 * PAGE;
    // Stack for entries from a cell and stack 1 of the interrupt table.
    for (index, stack) in [(1, first_stack), (9, second_stack)] {
        segment[index] = stack as u32;
        segment[index + 1] = (stack >> 32) as u32;
    }
    // No access to ports: the permission map would lie behind the segment.
    segment[25] = (size_of::<[u32; 26]>() as u32) << 16;
    for page in [pages, pages + PAGE] {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (page as *mut EntryPage).write(EntryPage {
                kernel_root,
                kernel_stack: stack_end(pages),
                cpu: cpu as u64,
                handler,
                gdt,
                task: segment,
            });
        }
    }
    // SAFETY: As above.
    unsafe { (stack_bottom as *mut u64).write(STACK_MARK) }
}

pub fn check_stack(pages: u64) {
    // SAFETY: `prepare` wrote it.
    let mark = unsafe { ((pages + 2 * PAGE) as *const u64).read_volatile() };
    assert!(mark == STACK_MARK, "kernel stack overflow");
}

/// What this processor supports beyond the required features.
fn features() -> (u32, u32) {
    let leaf = __cpuid_count(7, 0);
    (leaf.ebx, leaf.ecx)
}

/// Extended registers cells may use: x87, SSE and, if available, AVX.
fn extended_state() -> u64 {
    if __cpuid_count(1, 0).ecx >> 28 & 1 != 0 {
        7
    } else {
        3
    }
}

/// Name of a missing feature that the kernel cannot do without.
pub fn missing_feature() -> Option<&'static str> {
    let basic = __cpuid_count(1, 0);
    let extended = __cpuid_count(0x8000_0001, 0);
    let clock = __cpuid_count(0x8000_0007, 0);
    // Virtual machines keep the clock constant without saying so.
    let constant = clock.edx >> 8 & 1 | basic.ecx >> 31;
    let checks = [
        (basic.ecx >> 26 & 1, "XSAVE"),
        (extended.edx >> 20 & 1, "NX"),
        (constant, "constant TSC"),
    ];
    checks
        .iter()
        .find(|&&(present, _)| present == 0)
        .map(|&(_, name)| name)
}

/// Switches this processor to the tables of the kernel.
///
/// # Safety
/// `pages` must have been prepared for this processor, `interrupts` must be
/// the interrupt table and `kernel_root` must map everything that is in use.
pub unsafe fn activate(pages: u64, interrupts: u64, kernel_root: u64) {
    const EFER: u32 = 0xC000_0080;
    const PAGE_ATTRIBUTE_TABLE: u32 = 0x277;
    const FAST_CALL_SEGMENT: u32 = 0x174;

    let (ebx, ecx) = features();
    // PAE, machine checks, SSE with exceptions and XSAVE.
    let mut cr4: u64 = 1 << 5 | 1 << 6 | 1 << 9 | 1 << 10 | 1 << 18;
    if ebx >> 7 & 1 != 0 {
        cr4 |= 1 << 20;
    }
    if ebx >> 20 & 1 != 0 {
        cr4 |= 1 << 21;
    }
    if ecx >> 2 & 1 != 0 {
        cr4 |= 1 << 11;
    }
    #[repr(C, packed)]
    struct Pointer {
        limit: u16,
        address: u64,
    }
    let gdt = Pointer {
        limit: size_of::<[u64; 7]>() as u16 - 1,
        address: pages + offset_of!(EntryPage, gdt) as u64,
    };
    let idt = Pointer {
        limit: 4095,
        address: interrupts,
    };
    // SAFETY: Sets this processor up as the module describes. The code and the
    // stack are mapped at the same addresses before and after.
    unsafe {
        asm!("cli", options(nostack));
        // Long mode and NX on, the fast system call off.
        write_msr(EFER, read_msr(EFER) & !1 | 1 << 11);
        write_msr(FAST_CALL_SEGMENT, 0);
        // Protection, x87 errors, write protection also for the kernel, paging.
        asm!("mov cr0, {}", in(reg) 0x8001_0033u64, options(nostack));
        // First without global pages, so that no old translation survives.
        asm!("mov cr4, {}", in(reg) cr4 & !(1 << 20 | 1 << 21), options(nostack));
        asm!("mov cr3, {}", in(reg) kernel_root, options(nostack));
        asm!("wbinvd", options(nostack));
        write_msr(PAGE_ATTRIBUTE_TABLE, PAGE_ATTRIBUTES);
        asm!("wbinvd", options(nostack));
        asm!("mov cr3, {}", in(reg) kernel_root, options(nostack));
        asm!("mov cr4, {}", in(reg) cr4, options(nostack));
        asm!(
            "xsetbv",
            in("ecx") 0, in("eax") extended_state() as u32, in("edx") 0,
            options(nostack)
        );
        asm!(
            "lgdt [{gdt}]",
            "lidt [{idt}]",
            "push {code}",
            "lea {scratch}, [rip + 2f]",
            "push {scratch}",
            "retfq",
            "2:",
            "mov ds, {null:e}",
            "mov es, {null:e}",
            "mov fs, {null:e}",
            "mov gs, {null:e}",
            "mov ss, {null:e}",
            "ltr {task:x}",
            "lldt {null:x}",
            gdt = in(reg) &gdt,
            idt = in(reg) &idt,
            code = in(reg) u64::from(KERNEL_CODE),
            scratch = out(reg) _,
            null = in(reg) 0u64,
            task = in(reg) TASK,
        );
    }
}

/// Continues with a cell.
///
/// # Safety
/// `registers` must come from [`place_registers`] with the same pages, after
/// [`place_space`]. The kernel lock must not be held.
pub unsafe fn leave(registers: *const Registers, pages: u64) -> ! {
    // SAFETY: Guaranteed by the caller.
    unsafe { evolos_leave(registers, cell_root(pages)) }
}

/// Shows the memory of a cell to this processor. Every processor has its own
/// first level, so that a cell never sees what the others save on entry.
///
/// # Safety
/// `pages` must belong to this processor, `root` must be a page table.
pub unsafe fn place_space(pages: u64, root: u64) {
    // SAFETY: Guaranteed by the caller. The kernel does not run on this table.
    unsafe {
        let source = (root as *const u64).add(CELL_ENTRIES.start);
        let target = (cell_root(pages) as *mut u64).add(CELL_ENTRIES.start);
        target.copy_from_nonoverlapping(source, CELL_ENTRIES.len());
    }
}

/// Puts the registers where [`leave`] expects them.
///
/// # Safety
/// `pages` must belong to this processor.
pub unsafe fn place_registers(pages: u64, registers: &Registers) -> *const Registers {
    let place = (pages + PAGE - size_of::<Registers>() as u64) as *mut Registers;
    // SAFETY: The end of the entry page is a stack that nobody uses now.
    unsafe { place.write(*registers) }
    place
}

/// Sleeps until an interrupt arrives.
///
/// # Safety
/// `pages` must belong to this processor. The kernel lock must not be held.
pub unsafe fn idle(pages: u64) -> ! {
    // SAFETY: Guaranteed by the caller.
    unsafe { evolos_idle(pages + PAGE) }
}

pub fn halt() -> ! {
    loop {
        // SAFETY: Only stops this processor.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) }
    }
}

pub fn fault_address() -> u64 {
    let address;
    // SAFETY: Only reads a register.
    unsafe { asm!("mov {}, cr2", out(reg) address, options(nomem, nostack)) }
    address
}

/// # Safety
/// The caller must know the effect of the register.
pub unsafe fn write_msr(register: u32, value: u64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!(
            "wrmsr",
            in("ecx") register, in("eax") value as u32, in("edx") (value >> 32) as u32,
            options(nostack)
        );
    }
}

/// # Safety
/// The register must exist on this processor.
pub unsafe fn read_msr(register: u32) -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") register, out("eax") low, out("edx") high,
            options(nomem, nostack)
        );
    }
    u64::from(high) << 32 | u64::from(low)
}

pub fn port_read(port: u16, width: u64) -> u64 {
    // SAFETY: Ports do not touch memory of the kernel. Which cell may use
    // which port is decided before.
    unsafe {
        match width {
            1 => {
                let value: u8;
                asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack));
                value.into()
            }
            2 => {
                let value: u16;
                asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack));
                value.into()
            }
            _ => {
                let value: u32;
                asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack));
                value.into()
            }
        }
    }
}

pub fn port_write(port: u16, width: u64, value: u64) {
    // SAFETY: See `port_read`.
    unsafe {
        match width {
            1 => asm!("out dx, al", in("dx") port, in("al") value as u8, options(nostack)),
            2 => asm!("out dx, ax", in("dx") port, in("ax") value as u16, options(nostack)),
            _ => asm!("out dx, eax", in("dx") port, in("eax") value as u32, options(nostack)),
        }
    }
}

/// Extended registers in the format of `xsave`.
#[repr(C, align(64))]
pub struct ExtendedState([u8; 832]);

impl ExtendedState {
    pub fn new() -> Self {
        const MXCSR: usize = 24;
        let mut state = [0; 832];
        state[MXCSR..MXCSR + 4].copy_from_slice(&0x1F80u32.to_le_bytes());
        ExtendedState(state)
    }

    pub fn save(&mut self) {
        // SAFETY: The area is aligned and large enough for `extended_state`.
        unsafe {
            asm!(
                "xsave64 [{}]",
                in(reg) &raw mut self.0, in("eax") 7, in("edx") 0,
                options(nostack)
            );
        }
    }

    pub fn load(&self) {
        // SAFETY: The content comes from `new` or `save`, cells cannot reach it.
        // The segment registers are cleared so that they carry nothing over.
        unsafe {
            asm!(
                "xrstor64 [{}]",
                "mov ds, {null:e}",
                "mov es, {null:e}",
                "mov fs, {null:e}",
                "mov gs, {null:e}",
                in(reg) &raw const self.0,
                null = in(reg) 0u64,
                in("eax") 7, in("edx") 0,
                options(nostack)
            );
        }
    }
}

/// Lets processors into the kernel one at a time, whoever comes first.
///
/// They do not queue. In a virtual machine, the host can stop the one whose turn
/// it is, and then all others would wait for it although the lock is free. With
/// more virtual processors than real ones, EvolOS stood still for a minute.
///
/// Nothing guarantees a turn. But each holder leaves soon and does something
/// else before it comes back, so there is a chance for the others every time.
pub struct Lock(AtomicBool);

impl Lock {
    pub const fn new() -> Self {
        Lock(AtomicBool::new(false))
    }

    pub fn acquire(&self) {
        while self.0.swap(true, Ordering::Acquire) {
            // Only reading leaves the bus to the one that holds the lock.
            while self.0.load(Ordering::Relaxed) {
                core::hint::spin_loop();
            }
        }
    }

    pub fn release(&self) {
        self.0.store(false, Ordering::Release);
    }
}
