//! The registers of the processor that the start needs. The sources are in `SOURCES.md`.

use core::{
    arch::asm,
    ptr::{read_volatile, write_volatile},
};
use evolos_ti::Lights;

const UART0: usize = 0x44E0_9000;
const UART_THR: usize = 0x00;
const UART_LSR: usize = 0x14;
const TX_EMPTY: u32 = 1 << 5;

const CM_PER_GPIO3_CLKCTRL: usize = 0x44E0_0000 + 0xB4;
const MODULE_ENABLE: u32 = 2;
const IDLE_STATUS: u32 = 3 << 16;

const CONTROL_MODULE: usize = 0x44E1_0000;
const PAD_MII1_RX_DV: usize = CONTROL_MODULE + 0x918;
const PAD_MII1_RX_CLK: usize = CONTROL_MODULE + 0x930;
/// The pin belongs to GPIO, without a resistor and without its receiver.
const PAD_OUTPUT: u32 = 7 | 1 << 3;

const GPIO3: usize = 0x481A_E000;
const GPIO_OE: usize = 0x134;
const GPIO_CLEARDATAOUT: usize = 0x190;
const GPIO_SETDATAOUT: usize = 0x194;
const FIRST_LIGHT: u32 = 1 << 4;
const SECOND_LIGHT: u32 = 1 << 10;

const WDT1: usize = 0x44E3_5000;
const WDT_WWPS: usize = 0x34;
const WDT_WSPR: usize = 0x48;
const PENDING_WSPR: u32 = 1 << 4;

/// The bootloader of the Connector 2 sets this speed. If another one sets less,
/// only the lights are slower.
const STEPS_PER_MILLISECOND: u32 = 720_000;
/// No part of the hardware may stop the start by not answering.
const PATIENCE: u32 = 1_000_000;

fn read(address: usize) -> u32 {
    // SAFETY: Only called with the registers above.
    unsafe { read_volatile(address as *const u32) }
}

fn write(address: usize, value: u32) {
    // SAFETY: Only called with the registers above.
    unsafe { write_volatile(address as *mut u32, value) }
}

fn wait_until(is_ready: impl Fn() -> bool) {
    for _ in 0..PATIENCE {
        if is_ready() {
            return;
        }
    }
}

/// Otherwise the device would start again after some time.
pub fn stop_watchdog() {
    for value in [0xAAAA, 0x5555] {
        write(WDT1 + WDT_WSPR, value);
        wait_until(|| read(WDT1 + WDT_WWPS) & PENDING_WSPR == 0);
    }
}

pub fn prepare_lights() {
    write(CM_PER_GPIO3_CLKCTRL, MODULE_ENABLE);
    wait_until(|| read(CM_PER_GPIO3_CLKCTRL) & IDLE_STATUS == 0);
    write(PAD_MII1_RX_DV, PAD_OUTPUT);
    write(PAD_MII1_RX_CLK, PAD_OUTPUT);
    let directions = read(GPIO3 + GPIO_OE);
    write(GPIO3 + GPIO_OE, directions & !(FIRST_LIGHT | SECOND_LIGHT));
}

pub fn show(lights: Lights) {
    let mut on = 0;
    for (is_on, light) in [(lights.first, FIRST_LIGHT), (lights.second, SECOND_LIGHT)] {
        if is_on {
            on |= light;
        }
    }
    write(
        GPIO3 + GPIO_CLEARDATAOUT,
        (FIRST_LIGHT | SECOND_LIGHT) & !on,
    );
    write(GPIO3 + GPIO_SETDATAOUT, on);
}

/// Writes to the serial port, which the bootloader has set to 115200.
pub fn say(text: &str) {
    for byte in text.bytes() {
        wait_until(|| read(UART0 + UART_LSR) & TX_EMPTY != 0);
        write(UART0 + UART_THR, u32::from(byte));
    }
}

/// Counts the steps of the processor.
pub fn start_clock() {
    // SAFETY: Only changes the counter of steps, which nothing else uses.
    unsafe {
        asm!(
            "mcr p15, 0, {control}, c9, c12, 0",
            "mcr p15, 0, {counter}, c9, c12, 1",
            control = in(reg) 1,
            counter = in(reg) 1u32 << 31,
        );
    }
}

fn steps() -> u32 {
    let steps;
    // SAFETY: Only reads the counter.
    unsafe { asm!("mrc p15, 0, {}, c9, c13, 0", out(reg) steps) };
    steps
}

pub fn wait(milliseconds: u32) {
    for _ in 0..milliseconds {
        let start = steps();
        while steps().wrapping_sub(start) < STEPS_PER_MILLISECOND {}
    }
}
