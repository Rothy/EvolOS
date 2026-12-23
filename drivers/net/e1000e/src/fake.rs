//! Registers for tests that react like those of a card.

use crate::{phy::Register, registers::*};
use core::cell::{Cell, RefCell};
use evolos_cell::{Memory, Word, fake::Ram};
use std::{collections::HashMap, rc::Rc};

#[derive(Clone)]
pub struct Behavior {
    pub address: [u8; 6],
    pub phy_answers: bool,
    /// The PHY only listens to SMBus until the driver changes that.
    pub sleeps: bool,
    pub shares_phy: bool,
    pub resets: bool,
    pub has_firmware: bool,
    pub may_reset_phy: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Behavior {
            address: [0x52, 0x54, 0, 0x12, 0x34, 0x56],
            phy_answers: true,
            sleeps: false,
            shares_phy: true,
            resets: true,
            has_firmware: false,
            may_reset_phy: true,
        }
    }
}

/// By address, page and register.
type PhyRegisters = HashMap<(u32, u16, u8), u16>;

#[derive(Clone)]
pub struct Fake {
    pub ram: Ram,
    pub writes: Rc<RefCell<Vec<(usize, u32)>>>,
    behavior: Rc<Behavior>,
    has_pages: bool,
    phy: Rc<RefCell<PhyRegisters>>,
    page: Rc<Cell<u16>>,
    /// Transfers that will fail.
    failures: Rc<Cell<usize>>,
}

const SMBUS: (u32, u16, u8) = (1, 769, 23);

impl Fake {
    pub fn new(has_pages: bool, behavior: Behavior) -> Fake {
        let ram = Ram::new(0x20000, 0);
        let mut firmware = 0;
        if behavior.has_firmware {
            firmware |= fwsm::HAS_FIRMWARE;
        }
        if behavior.may_reset_phy {
            firmware |= fwsm::PHY_RESET_ALLOWED;
        }
        ram.write(FWSM, firmware);
        ram.write(FEXTNVM, 1u32 << 27);
        let main = if has_pages { 2 } else { 1 };
        let mut phy = HashMap::from([((main, 0, 2), 0x0154), ((main, 0, 3), 0x00A0)]);
        if behavior.sleeps {
            phy.insert(SMBUS, 1);
        }
        Fake {
            ram,
            writes: Rc::default(),
            behavior: Rc::new(behavior),
            has_pages,
            phy: Rc::new(RefCell::new(phy)),
            page: Rc::default(),
            failures: Rc::default(),
        }
    }

    pub fn get(&self, register: usize) -> u32 {
        self.ram.read(register)
    }

    pub fn written(&self, register: usize) -> Vec<u32> {
        let writes = self.writes.borrow();
        let writes = writes.iter().filter(|(offset, _)| *offset == register);
        writes.map(|(_, value)| *value).collect()
    }

    pub fn resets(&self) -> usize {
        let commands = self.written(CTRL);
        let resets = commands.iter().filter(|value| *value & ctrl::RESET != 0);
        resets.count()
    }

    pub fn connect(&self, status: u32) {
        self.ram.write(STATUS, status);
    }

    fn place(&self, register: Register) -> (u32, u16, u8) {
        let is_low = self.has_pages && register.page < 768;
        (1 + u32::from(is_low), register.page, register.number)
    }

    pub fn phy(&self, register: Register) -> u16 {
        let place = self.place(register);
        self.phy.borrow().get(&place).copied().unwrap_or(0)
    }

    pub fn set_phy(&self, register: Register, value: u16) {
        self.phy.borrow_mut().insert(self.place(register), value);
    }

    pub fn fail_phy(&self, transfers: usize) {
        self.failures.set(transfers);
    }

    fn transfer(&self, command: u32) -> u32 {
        assert_ne!(self.get(EXTCNF_CTRL) & extcnf::SOFTWARE, 0, "not taken");
        if let Some(left) = self.failures.get().checked_sub(1) {
            self.failures.set(left);
            return command | mdic::READY | mdic::ERROR;
        }
        let mut phy = self.phy.borrow_mut();
        let over_smbus = self.get(CTRL_EXT) & ctrl_ext::FORCE_SMBUS != 0;
        let wants_smbus = phy.get(&SMBUS).is_some_and(|value| value & 1 != 0);
        if !self.behavior.phy_answers || over_smbus != wants_smbus {
            return command | mdic::READY | mdic::ERROR;
        }
        let (address, number) = (command >> 21 & 0x1F, (command >> 16 & 0x1F) as u8);
        let value = command as u16;
        let is_write = command & mdic::WRITE != 0;
        if self.has_pages && address == 1 && number == 31 {
            assert!(is_write);
            self.page.set(value >> 5);
            return command | mdic::READY;
        }
        let page = match (self.has_pages, address, number) {
            (false, 1, _) | (true, 2, ..=15) => 0,
            (true, 2, _) => {
                assert_eq!(self.page.get(), 0);
                0
            }
            (true, 1, 16..) if self.page.get() == 0 => 768,
            (true, 1, 16..) => self.page.get(),
            other => panic!("nobody is there: {other:?}"),
        };
        let place = (address, page, number);
        if is_write {
            let old = phy.insert(place, value).unwrap_or(0);
            let is_lost = place == SMBUS && (old ^ value) & 1 != 0;
            let error = if is_lost { mdic::ERROR } else { 0 };
            return command | mdic::READY | error;
        }
        let value = phy.get(&place).copied().unwrap_or(0);
        command & 0xFFFF_0000 | u32::from(value) | mdic::READY
    }

    fn reset(&self) {
        for register in [CTRL, CTRL_EXT, RCTL, TCTL, EXTCNF_CTRL] {
            self.ram.write(register, 0u32);
        }
        let [a, b, c, d, e, f] = self.behavior.address;
        self.ram.write(RAL, u32::from_le_bytes([a, b, c, d]));
        self.ram.write(RAH, u32::from_le_bytes([e, f, 0, 0x80]));
        self.ram.write(EECD, 1u32 << 9);
        self.ram.write(STATUS, status::INIT_DONE);
    }
}

impl Memory for Fake {
    fn read<T: Word>(&self, offset: usize) -> T {
        self.ram.read(offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        assert_eq!(size_of::<T>(), 4);
        let scratch = Ram::new(8, 0);
        scratch.write(0, value);
        let value: u32 = scratch.read(0);
        self.writes.borrow_mut().push((offset, value));
        match offset {
            CTRL if value & ctrl::RESET != 0 && self.behavior.resets => self.reset(),
            MDIC => self.ram.write(MDIC, self.transfer(value)),
            EXTCNF_CTRL if !self.behavior.shares_phy => {}
            _ => self.ram.write(offset, value),
        }
    }
}
