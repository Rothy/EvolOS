//! Cards of their own: what is special about their start.

use crate::registers::*;
use core::time::Duration;
use evolos_cell::Memory;

/// Kilobytes of the memory in the card that are for receiving.
const RECEIVE_MEMORY: u32 = 32;
const NVM_IS_LOADED: u32 = 1 << 9;
const NO_L0S_IN_L1: u32 = 1 << 27;

pub fn reset<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Result<(), Reason> {
    card.write(PBA, RECEIVE_MEMORY);
    card.stop();
    card.take_phy()?;
    card.change(CTRL, 0, ctrl::RESET);
    card.pause(20);
    card.leave_phy();
    if !card.wait_until(10, 1, |card| card.has(EECD, NVM_IS_LOADED)) {
        return Err("does not come back from its reset");
    }
    card.pause(25);
    card.no_interrupts();
    Ok(())
}

pub fn set_up<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) {
    for register in TXDCTL {
        card.change(register, 0, txdctl::COUNT_DESCRIPTORS);
    }
    card.change(TARC[0], 0xF << 27, 1 << 26);
    card.change(CTRL, 1 << 29, 0);
    card.change(CTRL_EXT, 1 << 23, 1 << 22);
    card.change(GCR, NO_L0S_IN_L1, 1 << 22);
    card.change(GCR2, 0, 1);
    card.change(RFCTL, 0, rfctl::NO_FAST_ACK);
    card.change(TXDCTL[0], txdctl::WRITE_BACK, txdctl::WRITE_BACK_EACH);
}
