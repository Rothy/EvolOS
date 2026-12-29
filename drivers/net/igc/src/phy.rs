//! The PHY is the part of the card that drives the cable. Its registers are
//! reached through one register of the card.

use crate::registers::*;
use core::time::Duration;
use evolos_cell::Memory;

pub const CONTROL: u8 = 0;
pub const ID: [u8; 2] = [2, 3];
pub const OFFER: u8 = 4;
pub const OFFER_GIGABIT: u8 = 9;
/// These two lead to the registers of newer standards.
pub const EXTRA_CONTROL: u8 = 13;
pub const EXTRA_DATA: u8 = 14;

pub mod control {
    pub const RESTART_NEGOTIATION: u16 = 1 << 9;
    pub const POWER_DOWN: u16 = 1 << 11;
    pub const NEGOTIATE: u16 = 1 << 12;
}

/// 10 and 100 megabits, each with half and full duplex.
pub const OFFER_ALL: u16 = 0xF << 5;
const OFFER_PAUSE: u16 = 3 << 10;
const GIGABIT_HALF: u16 = 1 << 8;
pub const GIGABIT_FULL: u16 = 1 << 9;

/// The part of the PHY that negotiates, and its register for higher speeds.
const NEGOTIATION: u16 = 7;
const OFFER_FASTER: u16 = 0x20;
pub const GIGABITS_2_5: u16 = 1 << 7;
/// The data is a value and not the number of a register.
const IS_VALUE: u16 = 1 << 14;

/// Reads of a register are slow enough to wait for the PHY without a pause.
const BUSY_READS: usize = 500;

const SILENT: Reason = "gets no answer from its cable port";
const KEPT: Reason = "keeps its cable port to itself";

/// Only exists while the firmware keeps away from the PHY.
pub struct Phy<'a, R, P> {
    card: &'a Hardware<R, P>,
}

impl<R: Memory, P: Fn(Duration)> Hardware<R, P> {
    /// Without it, nobody may change `SW_FW_SYNC`.
    fn take_semaphore(&self) -> Result<(), Reason> {
        let is_free = |card: &Self| !card.has(SWSM, swsm::DRIVER);
        if !self.wait_until(100, 1, is_free) {
            // Nobody but this driver takes it, so it is left from an earlier life.
            self.leave_semaphore();
            if !self.wait_until(100, 1, is_free) {
                return Err(KEPT);
            }
        }
        let is_taken = |card: &Self| {
            card.change(SWSM, 0, swsm::SOFTWARE);
            card.has(SWSM, swsm::SOFTWARE)
        };
        if self.wait_until(100, 1, is_taken) {
            return Ok(());
        }
        self.leave_semaphore();
        Err(KEPT)
    }

    fn leave_semaphore(&self) {
        self.change(SWSM, swsm::DRIVER | swsm::SOFTWARE, 0);
    }

    fn take_phy(&self) -> Result<(), Reason> {
        for _ in 0..200 {
            self.take_semaphore()?;
            let is_free = !self.has(SW_FW_SYNC, sw_fw_sync::FIRMWARE_USES_PHY);
            if is_free {
                self.change(SW_FW_SYNC, 0, sw_fw_sync::SOFTWARE_USES_PHY);
            }
            self.leave_semaphore();
            if is_free {
                return Ok(());
            }
            self.pause(5);
        }
        Err(KEPT)
    }

    fn leave_phy(&self) -> Result<(), Reason> {
        self.take_semaphore()?;
        self.change(SW_FW_SYNC, sw_fw_sync::SOFTWARE_USES_PHY, 0);
        self.leave_semaphore();
        Ok(())
    }

    pub fn with_phy(
        &self,
        work: impl FnOnce(&Phy<'_, R, P>) -> Result<(), Reason>,
    ) -> Result<(), Reason> {
        self.take_phy()?;
        let result = work(&Phy { card: self });
        self.leave_phy()?;
        result
    }
}

impl<R: Memory, P: Fn(Duration)> Phy<'_, R, P> {
    fn transfer(&self, number: u8, command: u32) -> Result<u16, Reason> {
        let card = self.card;
        let command = command | u32::from(number) << 16;
        card.write(MDIC, command);
        let is_ready = |card: &Hardware<R, P>| card.has(MDIC, mdic::READY);
        if !(0..BUSY_READS).any(|_| is_ready(card)) && !card.wait_until(100, 1, is_ready) {
            return Err(SILENT);
        }
        let answer = card.read(MDIC);
        if answer & mdic::ERROR != 0 || (answer ^ command) & mdic::REGISTER != 0 {
            return Err(SILENT);
        }
        Ok(answer as u16)
    }

    fn read(&self, register: u8) -> Result<u16, Reason> {
        self.transfer(register, mdic::READ)
    }

    fn write(&self, register: u8, value: u16) -> Result<(), Reason> {
        self.transfer(register, mdic::WRITE | u32::from(value))?;
        Ok(())
    }

    fn change(&self, register: u8, clear: u16, set: u16) -> Result<(), Reason> {
        let value = self.read(register)?;
        self.write(register, value & !clear | set)
    }

    /// Clears whatever the firmware or an earlier driver has changed.
    pub fn reset(&self) -> Result<(), Reason> {
        let card = self.card;
        // It remembers the end of an earlier reset until somebody reads it.
        card.read(PHPM);
        card.change(CTRL, 0, ctrl::PHY_RESET);
        card.flush();
        card.pause(1);
        card.change(CTRL, ctrl::PHY_RESET, 0);
        card.flush();
        card.pause(1);
        // A PHY that takes longer does not answer below.
        card.wait_until(20, 1, |card| card.has(PHPM, phpm::RESET_DONE));
        let has_id = || ID.iter().all(|id| matches!(self.read(*id), Ok(1..=0xFFFE)));
        (has_id() || has_id()).then_some(()).ok_or(SILENT)
    }

    /// Offers every speed to the other end of the cable. Without pauses, since
    /// the driver never falls so far behind.
    pub fn negotiate(&self) -> Result<(), Reason> {
        self.change(CONTROL, control::POWER_DOWN, 0)?;
        self.card.pause(1);
        self.change(OFFER, OFFER_PAUSE, OFFER_ALL)?;
        self.change(OFFER_GIGABIT, GIGABIT_HALF, GIGABIT_FULL)?;
        self.offer_2_5_gigabits()?;
        let start = control::NEGOTIATE | control::RESTART_NEGOTIATION;
        self.change(CONTROL, 0, start)
    }

    fn offer_2_5_gigabits(&self) -> Result<(), Reason> {
        self.write(EXTRA_CONTROL, NEGOTIATION)?;
        self.write(EXTRA_DATA, OFFER_FASTER)?;
        self.write(EXTRA_CONTROL, NEGOTIATION | IS_VALUE)?;
        self.change(EXTRA_DATA, 0, GIGABITS_2_5)?;
        self.write(EXTRA_CONTROL, 0)
    }
}
