//! The PHY is the part of the card that drives the cable. Its registers are
//! reached through one register of the card.

use crate::registers::*;
use core::time::Duration;
use evolos_cell::Memory;

/// Pages of a PHY in a chipset. The one in the 82574 needs none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Register {
    pub page: u16,
    pub number: u8,
}

const fn register(page: u16, number: u8) -> Register {
    Register { page, number }
}

pub const CONTROL: Register = register(0, 0);
pub const ID: [Register; 2] = [register(0, 2), register(0, 3)];
pub const OFFER: Register = register(0, 4);
pub const OFFER_GIGABIT: Register = register(0, 9);
pub const EMI_ADDRESS: Register = register(0, 16);
pub const EMI_DATA: Register = register(0, 17);
pub const CROSSOVER: Register = register(0, 18);
pub const CONFIG: Register = register(0, 22);
pub const HOST_WAKE: Register = register(769, 17);
pub const SMBUS: Register = register(769, 23);
pub const OEM: Register = register(768, 25);
pub const ENERGY_EFFICIENT: Register = register(772, 20);
pub const POINTER_GAP: Register = register(776, 20);
pub const DEEP_SLEEP: Register = register(779, 16);

pub mod control {
    pub const RESTART_NEGOTIATION: u16 = 1 << 9;
    pub const POWER_DOWN: u16 = 1 << 11;
    pub const NEGOTIATE: u16 = 1 << 12;
}

/// 10 and 100 megabits, each with half and full duplex.
const OFFER_ALL: u16 = 0xF << 5;
const OFFER_PAUSE: u16 = 3 << 10;
const GIGABIT_HALF: u16 = 1 << 8;
const GIGABIT_FULL: u16 = 1 << 9;

/// Chooses the page, on every page.
const PAGE_SELECT: u8 = 31;
const PAGE_SHIFT: u16 = 5;
/// Registers above are different on each page.
const LAST_COMMON: u8 = 15;
/// Belongs to page 0, but answers at the other address.
const FIRST_HIGH_PAGE: u16 = 768;
const MAIN: u32 = 1;
const LOW_PAGES: u32 = 2;

/// Reads of a register are slow enough to wait for the PHY without a pause.
const BUSY_READS: usize = 500;

pub const SILENT: Reason = "gets no answer from its cable port";

/// Only exists while the firmware keeps away from the PHY.
pub struct Phy<'a, R, P> {
    card: &'a Hardware<R, P>,
    has_pages: bool,
}

impl<R: Memory, P: Fn(Duration)> Hardware<R, P> {
    /// Keeps the firmware away from the PHY.
    pub fn take_phy(&self) -> Result<(), Reason> {
        let is_taken = |card: &Self| card.has(EXTCNF_CTRL, extcnf::SOFTWARE);
        // Nobody but this driver sets it, so it is left from an earlier life.
        if !self.wait_until(100, 1, |card| !is_taken(card)) {
            self.leave_phy();
        }
        self.change(EXTCNF_CTRL, 0, extcnf::SOFTWARE);
        if self.wait_until(1000, 1, is_taken) {
            return Ok(());
        }
        self.leave_phy();
        Err("keeps its cable port to itself")
    }

    pub fn leave_phy(&self) {
        if self.has(EXTCNF_CTRL, extcnf::SOFTWARE) {
            self.change(EXTCNF_CTRL, extcnf::SOFTWARE, 0);
        }
    }

    pub fn with_phy<T>(
        &self,
        has_pages: bool,
        work: impl FnOnce(&Phy<'_, R, P>) -> Result<T, Reason>,
    ) -> Result<T, Reason> {
        self.take_phy()?;
        let result = work(&Phy {
            card: self,
            has_pages,
        });
        self.leave_phy();
        result
    }
}

impl<R: Memory, P: Fn(Duration)> Phy<'_, R, P> {
    fn transfer(&self, address: u32, number: u8, command: u32) -> Result<u16, Reason> {
        let card = self.card;
        let command = command | address << 21 | u32::from(number) << 16;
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

    fn address(&self, register: Register) -> Result<u32, Reason> {
        if !self.has_pages {
            return Ok(MAIN);
        }
        let Register { page, number } = register;
        if number > LAST_COMMON {
            let page = if page == FIRST_HIGH_PAGE { 0 } else { page };
            let page = u32::from(page << PAGE_SHIFT);
            self.transfer(MAIN, PAGE_SELECT, mdic::WRITE | page)?;
        }
        Ok(if page < FIRST_HIGH_PAGE {
            LOW_PAGES
        } else {
            MAIN
        })
    }

    pub fn read(&self, register: Register) -> Result<u16, Reason> {
        let address = self.address(register)?;
        self.transfer(address, register.number, mdic::READ)
    }

    pub fn write(&self, register: Register, value: u16) -> Result<(), Reason> {
        let address = self.address(register)?;
        self.transfer(address, register.number, mdic::WRITE | u32::from(value))?;
        Ok(())
    }

    pub fn change(&self, register: Register, clear: u16, set: u16) -> Result<(), Reason> {
        let value = self.read(register)?;
        self.write(register, value & !clear | set)
    }

    pub fn answers(&self) -> bool {
        let has_id = || ID.iter().all(|id| matches!(self.read(*id), Ok(1..=0xFFFE)));
        has_id() || has_id()
    }

    /// Offers every speed to the other end of the cable. Without pauses, since
    /// the driver never falls so far behind.
    pub fn negotiate(&self) -> Result<(), Reason> {
        self.change(OFFER, OFFER_PAUSE, OFFER_ALL)?;
        self.change(OFFER_GIGABIT, GIGABIT_HALF, GIGABIT_FULL)?;
        self.change(
            CONTROL,
            control::POWER_DOWN,
            control::NEGOTIATE | control::RESTART_NEGOTIATION,
        )
    }
}
