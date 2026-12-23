//! Interrupt controllers and clock.

use core::{
    arch::{
        asm,
        x86_64::{__cpuid_count, _rdtsc},
    },
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

use crate::cpu::{port_write, read_msr, write_msr};

pub const TIMER_VECTOR: u8 = 32;
pub const WAKE_VECTOR: u8 = 33;
pub const SPURIOUS_VECTOR: u8 = 255;
const TICK_NANOSECONDS: u64 = 4_000_000;

const BASE: u32 = 0x1B;
const ID: u32 = 0x20;
const TASK_PRIORITY: u32 = 0x80;
const END_OF_INTERRUPT: u32 = 0xB0;
const SPURIOUS: u32 = 0xF0;
const COMMAND: u32 = 0x300;
const TIMER: u32 = 0x320;
const TIMER_START: u32 = 0x380;
const TIMER_NOW: u32 = 0x390;
const TIMER_DIVIDE: u32 = 0x3E0;
const MASKED: u32 = 1 << 16;

/// Address of the registers, or 0 if they are reached as model specific registers.
static REGISTERS: AtomicU64 = AtomicU64::new(0);
static TICK: AtomicU32 = AtomicU32::new(0);
static CLOCK_START: AtomicU64 = AtomicU64::new(0);
/// Nanoseconds per clock step, shifted left by 32 bits.
static CLOCK_SCALE: AtomicU64 = AtomicU64::new(0);

fn read(register: u32) -> u32 {
    let base = REGISTERS.load(Ordering::Relaxed);
    // SAFETY: Only constants of this file are passed in.
    unsafe {
        if base == 0 {
            read_msr(0x800 + (register >> 4)) as u32
        } else {
            ((base + u64::from(register)) as *const u32).read_volatile()
        }
    }
}

fn write(register: u32, value: u32) {
    let base = REGISTERS.load(Ordering::Relaxed);
    // SAFETY: As above.
    unsafe {
        if base == 0 {
            write_msr(0x800 + (register >> 4), value.into());
        } else {
            ((base + u64::from(register)) as *mut u32).write_volatile(value);
        }
    }
}

/// Address range the kernel keeps to itself.
pub fn registers() -> u64 {
    match REGISTERS.load(Ordering::Relaxed) {
        0 => 0xFEE0_0000,
        address => address,
    }
}

/// Finds out how the firmware left the controller of the first processor.
pub fn detect() {
    // SAFETY: Exists on every x86-64 processor.
    let base = unsafe { read_msr(BASE) };
    let extended = base & 1 << 10 != 0;
    let address = if extended { 0 } else { base & 0xF_FFFF_F000 };
    REGISTERS.store(address, Ordering::Relaxed);
}

/// Processors can start with different clocks. The first one calls this first
/// and the others take over its offset.
pub fn align_clock() {
    const OFFSET: u32 = 0x3B;
    static FIRST: AtomicU64 = AtomicU64::new(0);
    static KNOWN: AtomicBool = AtomicBool::new(false);
    if __cpuid_count(7, 0).ebx >> 1 & 1 == 0 {
        return;
    }
    // SAFETY: The processor has the register, and only the clock depends on it.
    unsafe {
        let own = read_msr(OFFSET);
        if !KNOWN.swap(true, Ordering::Relaxed) {
            FIRST.store(own, Ordering::Relaxed);
        } else if own != FIRST.load(Ordering::Relaxed) {
            write_msr(OFFSET, FIRST.load(Ordering::Relaxed));
        }
    }
}

pub fn own_id() -> u32 {
    let id = read(ID);
    if REGISTERS.load(Ordering::Relaxed) == 0 {
        id
    } else {
        id >> 24
    }
}

/// Starts the clock. `wait` must take ten milliseconds.
pub fn calibrate_clock(wait: impl Fn()) {
    // The shortest of several attempts was disturbed the least.
    let steps = (0..5)
        .map(|_| {
            let start = clock_steps();
            wait();
            clock_steps() - start
        })
        .min()
        .unwrap_or(1);
    CLOCK_SCALE.store((10_000_000 << 32) / steps.max(1), Ordering::Relaxed);
    CLOCK_START.store(clock_steps(), Ordering::Relaxed);
}

fn clock_steps() -> u64 {
    // SAFETY: Only reads a counter.
    unsafe { _rdtsc() }
}

/// Nanoseconds since the start.
pub fn now() -> u64 {
    let steps = clock_steps().saturating_sub(CLOCK_START.load(Ordering::Relaxed));
    ((u128::from(steps) * u128::from(CLOCK_SCALE.load(Ordering::Relaxed))) >> 32) as u64
}

pub fn pause(nanoseconds: u64) {
    let end = now() + nanoseconds;
    while now() < end {
        core::hint::spin_loop();
    }
}

/// Silences the old interrupt controller. Devices are asked instead of heard.
pub fn mask_old_controller() {
    port_write(0x21, 1, 0xFF);
    port_write(0xA1, 1, 0xFF);
}

/// # Safety
/// `address` must belong to an I/O interrupt controller.
pub unsafe fn mask_devices(address: u64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let select = address as *mut u32;
        let window = (address + 0x10) as *mut u32;
        select.write_volatile(1);
        let last = window.read_volatile() >> 16 & 0xFF;
        for entry in 0..=last {
            select.write_volatile(0x10 + 2 * entry);
            window.write_volatile(MASKED);
        }
    }
}

/// Starts the regular interruption of this processor.
pub fn activate() {
    if REGISTERS.load(Ordering::Relaxed) == 0 {
        // SAFETY: Same mode as on the first processor.
        unsafe { write_msr(BASE, read_msr(BASE) | 3 << 10) }
    }
    write(TASK_PRIORITY, 0);
    // The entry for temperature events may belong to the firmware and stays.
    for local in [0x340, 0x350, 0x360, 0x370] {
        write(local, MASKED);
    }
    write(SPURIOUS, 0x100 | u32::from(SPURIOUS_VECTOR));
    write(TIMER_DIVIDE, 3);
    if TICK.load(Ordering::Relaxed) == 0 {
        write(TIMER, MASKED);
        write(TIMER_START, u32::MAX);
        pause(TICK_NANOSECONDS);
        TICK.store((u32::MAX - read(TIMER_NOW)).max(1), Ordering::Relaxed);
    }
    write(TIMER, 1 << 17 | u32::from(TIMER_VECTOR));
    write(TIMER_START, TICK.load(Ordering::Relaxed));
}

pub fn end_of_interrupt() {
    write(END_OF_INTERRUPT, 0);
}

fn send(target: u32, command: u32) {
    if REGISTERS.load(Ordering::Relaxed) == 0 {
        // SAFETY: Earlier writes must be visible to the other processor first.
        unsafe {
            asm!("mfence", "lfence", options(nostack));
            write_msr(
                0x800 + (COMMAND >> 4),
                u64::from(target) << 32 | u64::from(command),
            );
        }
        return;
    }
    write(COMMAND + 0x10, target << 24);
    write(COMMAND, command);
    while read(COMMAND) & 1 << 12 != 0 {
        core::hint::spin_loop();
    }
}

pub fn wake(target: u32) {
    send(target, u32::from(WAKE_VECTOR));
}

/// Interrupts all other processors, whatever they do.
pub fn stop_others() {
    send(0, 0b11 << 18 | 4 << 8);
}

/// Starts a processor at a page below 1 MB. Returns once `alive` does.
pub fn start(target: u32, page: u64, alive: impl Fn() -> bool) -> bool {
    send(target, 5 << 8 | 1 << 14 | 1 << 15);
    pause(200_000);
    send(target, 5 << 8 | 1 << 15);
    pause(10_000_000);
    for _ in 0..2 {
        send(target, 6 << 8 | (page >> 12) as u32);
        let end = now() + 50_000_000;
        while now() < end {
            if alive() {
                return true;
            }
            core::hint::spin_loop();
        }
    }
    false
}
