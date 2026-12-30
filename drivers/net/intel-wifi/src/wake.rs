//! Wakes any of the cards and lets it sleep again.

use crate::hardware::{Hardware, Host, micros, millis};
use crate::registers::*;
use alloc::string::String;
use evolos_cell::Memory;

/// Asks the firmware of the PC to leave the card to us.
pub fn prepare<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    let is_ready = |card: &Hardware<R, _>| {
        card.set(CONFIG, CONFIG_IS_READY);
        let is_ready = card.wait_for(micros(50), micros(10), |card| {
            card.read(CONFIG) & CONFIG_IS_READY != 0
        });
        if is_ready {
            card.set(MAILBOX, MAILBOX_ALIVE);
        }
        is_ready
    };
    if is_ready(card) {
        return Ok(());
    }
    card.set(LINK, LINK_STAYS);
    card.host.pause(millis(1));
    for _ in 0..10 {
        card.set(CONFIG, CONFIG_PREPARE);
        if card.wait_for(millis(150), micros(200), is_ready) {
            return Ok(());
        }
        card.host.pause(millis(25));
    }
    Err("does not get ready".into())
}

pub fn start_clock<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    card.set(CONTROL, CONTROL_START);
    let runs = card.wait_for(millis(25), micros(10), |card| {
        card.read(CONTROL) & CONTROL_CLOCK != 0
    });
    match runs {
        true => Ok(()),
        false => Err("does not start its clock".into()),
    }
}

pub fn check_switch<R: Memory>(card: &Hardware<R, impl Host>) -> Result<(), String> {
    match is_switched_off(card.registers()) {
        true => Err("is switched off with a switch or a key of this PC".into()),
        false => Ok(()),
    }
}

/// Works also while the program of the card does not run.
pub fn is_switched_off(registers: &impl Memory) -> bool {
    registers.read::<u32>(CONTROL) & CONTROL_RADIO_ALLOWED == 0
}

/// Turns the card off. Before that, it has to stop to write into the memory of
/// the PC. After that, it needs a reset.
pub fn sleep<R: Memory>(card: &Hardware<R, impl Host>) {
    card.set(LINK, LINK_STAYS);
    card.set(CONFIG, CONFIG_PREPARE | CONFIG_WAKE_UP_PC);
    card.host.pause(millis(1));
    card.clear(LINK, LINK_STAYS);
    card.host.pause(millis(5));
    card.set(RESET, RESET_QUIET_BUS);
    card.wait_for(micros(100), micros(10), |card| {
        card.read(RESET) & RESET_BUS_IS_QUIET != 0
    });
    card.clear(CONTROL, CONTROL_START);
}
