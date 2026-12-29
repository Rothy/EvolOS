//! Starts on the device from a USB stick, runs only in its memory and shows that it runs.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

#[cfg(target_os = "none")]
mod am335x;

#[cfg(target_os = "none")]
mod start {
    use crate::am335x;
    use core::{arch::global_asm, panic::PanicInfo};
    use evolos_ti::Sign;

    // The bootloader jumps here with interrupts, caches and address
    // translation off. Any fault of the processor leads to `fault`.
    global_asm!(
        ".section .text.start, \"ax\"",
        ".global _start",
        ".arm",
        "_start:",
        "    cpsid if, #0x13",
        "    ldr sp, =stack_end",
        "    ldr r0, =vectors",
        "    mcr p15, 0, r0, c12, c0, 0",
        "    mrc p15, 0, r0, c1, c0, 0",
        "    bic r0, r0, #0x2000",
        "    mcr p15, 0, r0, c1, c0, 0",
        "    isb",
        "    ldr r0, =bss_start",
        "    ldr r1, =bss_end",
        "    mov r2, #0",
        "1:  cmp r0, r1",
        "    strlo r2, [r0], #4",
        "    blo 1b",
        "    bl run",
        ".balign 32",
        "vectors:",
        "    b _start",
        "    b caught",
        "    b caught",
        "    b caught",
        "    b caught",
        "    b caught",
        "    b caught",
        "    b caught",
        "caught:",
        "    cpsid if, #0x13",
        "    ldr sp, =stack_end",
        "    bl fault",
        ".ltorg",
    );

    #[unsafe(no_mangle)]
    extern "C" fn run() -> ! {
        am335x::stop_watchdog();
        am335x::say("\r\nEvolOS Embedded runs in memory. Nothing was installed.\r\n");
        signal(Sign::Runs)
    }

    #[unsafe(no_mangle)]
    extern "C" fn fault() -> ! {
        am335x::say("\r\nEvolOS Embedded stopped: a fault of the processor.\r\n");
        signal(Sign::Failed)
    }

    #[panic_handler]
    fn panic(_: &PanicInfo) -> ! {
        am335x::say("\r\nEvolOS Embedded stopped: a mistake in the program.\r\n");
        signal(Sign::Failed)
    }

    /// Prepares everything itself, because a fault can come before anything else.
    fn signal(sign: Sign) -> ! {
        am335x::start_clock();
        am335x::prepare_lights();
        let mut step = 0u32;
        loop {
            am335x::show(sign.lights(step));
            am335x::wait(sign.step_milliseconds());
            step = step.wrapping_add(1);
        }
    }
}

#[cfg(not(target_os = "none"))]
fn main() {
    println!("This program runs only on the device, see embedded/ti/README.md.");
}
