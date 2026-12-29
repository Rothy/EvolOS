//! A card for tests. It reacts as the data sheet of the I210 describes, and
//! panics where that forbids an access. `SOURCES.md` names the document.

use crate::{registers::*, ring::BYTES};
use core::{
    cell::{Cell, RefCell},
    time::Duration,
};
use evolos_cell::{DeviceMemory, Memory, Word, fake::Ram};
use std::{collections::HashMap, rc::Rc};

pub const ADDRESS: [u8; 6] = [0x52, 0x54, 0, 0x12, 0x34, 0x56];

const COUNT: u32 = 128;
const RECEIVE: usize = 0x2800;
const SEND: usize = 0x3800;
const HEAD: usize = 0x10;
const TAIL: usize = 0x18;
const QUEUE_CONTROL: usize = 0x28;

#[derive(Clone)]
pub struct Behavior {
    pub address: [u8; 6],
    pub phy_answers: bool,
    pub resets: bool,
    pub starts_queues: bool,
    /// The firmware never gives the semaphore away.
    pub keeps_semaphore: bool,
    /// How often the firmware is still busy with the PHY when asked.
    pub firmware_rounds: usize,
    /// The firmware needs the connection for itself.
    pub keeps_connection: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Behavior {
            address: ADDRESS,
            phy_answers: true,
            resets: true,
            starts_queues: true,
            keeps_semaphore: false,
            firmware_rounds: 0,
            keeps_connection: false,
        }
    }
}

/// The part and the register behind the registers 13 and 14, or part 0 and
/// one of the first 32 registers.
type PhyRegisters = HashMap<(u16, u16), u16>;

#[derive(Clone)]
pub struct Fake {
    pub ram: Ram,
    pub writes: Rc<RefCell<Vec<(usize, u32)>>>,
    pub phy_writes: Rc<RefCell<Vec<(u16, u16)>>>,
    behavior: Rc<Behavior>,
    phy: Rc<RefCell<PhyRegisters>>,
    /// The register that the PHY has open for its data register.
    opened: Rc<Cell<u16>>,
    time: Rc<Cell<Duration>>,
    card_rests_until: Rc<Cell<Duration>>,
    phy_rests_until: Rc<Cell<Duration>>,
    firmware_rounds: Rc<Cell<usize>>,
}

fn phy_defaults() -> PhyRegisters {
    HashMap::from([
        ((0, 0), 0x1140),
        ((0, 2), 0x67C9),
        ((0, 3), 0xDC00),
        ((0, 4), 0x0DE1),
        ((0, 9), 0x0300),
    ])
}

impl Fake {
    pub fn new(behavior: Behavior) -> Fake {
        let ram = Ram::new(0x20000, 0);
        if behavior.keeps_connection {
            ram.write(MANC, 1u32 << 18);
        }
        // What the firmware of the PC has left behind.
        ram.write(RECEIVE + QUEUE_CONTROL, 1u32 << 25);
        ram.write(RECEIVE + HEAD, 5u32);
        ram.write(PHPM, 1u32 << 8 | 1 << 5);
        Fake {
            ram,
            writes: Rc::default(),
            phy_writes: Rc::default(),
            firmware_rounds: Rc::new(Cell::new(behavior.firmware_rounds)),
            behavior: Rc::new(behavior),
            phy: Rc::new(RefCell::new(phy_defaults())),
            opened: Rc::default(),
            time: Rc::default(),
            card_rests_until: Rc::default(),
            phy_rests_until: Rc::default(),
        }
    }

    /// Lets time pass, as the pause of the driver.
    pub fn clock(&self) -> Box<dyn Fn(Duration)> {
        let time = self.time.clone();
        Box::new(move |pause| time.set(time.get() + pause))
    }

    pub fn get(&self, register: usize) -> u32 {
        self.ram.read(register)
    }

    pub fn written(&self, register: usize) -> Vec<u32> {
        let writes = self.writes.borrow();
        let writes = writes.iter().filter(|(offset, _)| *offset == register);
        writes.map(|(_, value)| *value).collect()
    }

    pub fn connect(&self, status: u32) {
        self.ram.write(STATUS, status);
    }

    pub fn phy(&self, part: u16, register: u16) -> u16 {
        let phy = self.phy.borrow();
        phy.get(&(part, register)).copied().unwrap_or(0)
    }

    fn is_off(&self, ring: usize) -> bool {
        self.get(ring + QUEUE_CONTROL) & 1 << 25 == 0
    }

    fn transfer(&self, command: u32) -> u32 {
        const READY: u32 = 1 << 28;
        const ERROR: u32 = 1 << 30;
        let owner = self.get(SW_FW_SYNC);
        assert_eq!(owner & 0x0002_0002, 2, "the PHY belongs to somebody else");
        assert!(self.time.get() >= self.phy_rests_until.get(), "too early");
        assert_eq!(self.get(CTRL) & 1 << 31, 0, "the PHY is in its reset");
        assert_eq!(command >> 21 & 0x1F, 0, "the card has only one PHY");
        assert_eq!(command >> 28, 0, "reserved, or an interrupt");
        if !self.behavior.phy_answers {
            return command | READY | ERROR;
        }
        let number = (command >> 16 & 0x1F) as u16;
        let extra = self.phy(0, 13);
        let place = match (number, extra >> 14) {
            (14, 0) => None,
            (14, 1) => Some((extra & 0x1F, self.opened.get())),
            (14, _) => panic!("steps on by itself"),
            _ => Some((0, number)),
        };
        match command >> 26 & 3 {
            1 => {
                let value = command as u16;
                self.phy_writes.borrow_mut().push((number, value));
                match place {
                    Some(place) => drop(self.phy.borrow_mut().insert(place, value)),
                    None => self.opened.set(value),
                }
                command | READY
            }
            2 => {
                let value = place.map_or(self.opened.get(), |place| self.phy(place.0, place.1));
                command & 0xFFFF_0000 | u32::from(value) | READY
            }
            _ => panic!("neither reads nor writes"),
        }
    }

    fn reset(&self) {
        assert_eq!(self.get(RCTL) & 2, 0, "still receives");
        assert_eq!(self.get(TCTL) & 2, 0, "still sends");
        assert_eq!(self.get(CTRL) & 1 << 2, 1 << 2, "still uses the memory");
        for register in [CTRL, CTRL_EXT, RCTL, TCTL, EECD, WUC] {
            self.ram.write(register, 0u32);
        }
        for ring in [RECEIVE, SEND] {
            for offset in (0..QUEUE_CONTROL + 4).step_by(4) {
                self.ram.write(ring + offset, 0u32);
            }
            // The first queues are on after a reset.
            self.ram.write(ring + QUEUE_CONTROL, 1u32 << 25);
        }
        self.ram.write(RXCSUM, 0x300u32);
        let [a, b, c, d, e, f] = self.behavior.address;
        self.ram.write(RAL, u32::from_le_bytes([a, b, c, d]));
        self.ram.write(RAH, u32::from_le_bytes([e, f, 0, 0x80]));
        self.ram.write(EECD, 1u32 << 9);
        self.ram.write(STATUS, 0u32);
        let rest = Duration::from_millis(3);
        self.card_rests_until.set(self.time.get() + rest);
    }

    fn control(&self, value: u32) {
        let old = self.get(CTRL);
        if value & 1 << 29 != 0 {
            if self.behavior.resets {
                self.reset();
                return;
            }
        } else if (old & !value) >> 31 != 0 {
            *self.phy.borrow_mut() = phy_defaults();
            self.ram.write(PHPM, self.get(PHPM) | 1 << 8);
            let rest = Duration::from_micros(300);
            self.phy_rests_until.set(self.time.get() + rest);
        }
        self.ram.write(CTRL, value);
    }

    fn change_ring(&self, ring: usize, offset: usize, value: u32) {
        match offset {
            TAIL if self.is_off(ring) => {}
            TAIL => {
                assert!(value < COUNT);
                self.ram.write(ring + TAIL, value);
            }
            QUEUE_CONTROL => {
                let goes_on = value & 1 << 25 != 0 && self.is_off(ring);
                if goes_on && !self.behavior.starts_queues {
                    return;
                }
                if goes_on {
                    self.ram.write(ring + HEAD, 0u32);
                    self.ram.write(ring + TAIL, 0u32);
                }
                self.ram.write(ring + QUEUE_CONTROL, value);
            }
            _ => {
                assert!(self.is_off(ring), "{offset:x} of a queue that runs");
                self.ram.write(ring + offset, value);
            }
        }
    }
}

impl Memory for Fake {
    fn read<T: Word>(&self, offset: usize) -> T {
        assert_eq!(size_of::<T>(), 4);
        assert!(self.time.get() >= self.card_rests_until.get(), "too early");
        let old: T = self.ram.read(offset);
        match offset {
            STATUS if self.get(STATUS) != u32::MAX => {
                let is_master = self.get(CTRL) & 1 << 2 == 0;
                let status = self.get(STATUS) & !(1 << 19) | u32::from(is_master) << 19;
                self.ram.write(STATUS, status);
                return self.ram.read(offset);
            }
            SWSM => self.ram.write(SWSM, self.get(SWSM) | 1),
            PHPM => self.ram.write(PHPM, self.get(PHPM) & !(1 << 8)),
            SW_FW_SYNC => {
                let left = self.firmware_rounds.get();
                self.firmware_rounds.set(left.saturating_sub(1));
                let firmware = u32::from(left > 0) << 17;
                let value = self.get(SW_FW_SYNC) & !(1 << 17) | firmware;
                self.ram.write(SW_FW_SYNC, value);
                return self.ram.read(offset);
            }
            _ => {}
        }
        old
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        assert_eq!(size_of::<T>(), 4);
        let scratch = Ram::new(8, 0);
        scratch.write(0, value);
        let value: u32 = scratch.read(0);
        self.writes.borrow_mut().push((offset, value));
        assert!(self.time.get() >= self.card_rests_until.get(), "too early");
        match offset {
            CTRL => self.control(value),
            MDIC => self.ram.write(MDIC, self.transfer(value)),
            SWSM if self.behavior.keeps_semaphore => self.ram.write(SWSM, value & !2),
            SW_FW_SYNC => {
                assert_eq!(self.get(SWSM) & 3, 3, "without the semaphore");
                self.ram.write(SW_FW_SYNC, value);
            }
            RECEIVE..=0x282B => self.change_ring(RECEIVE, offset - RECEIVE, value),
            SEND..=0x382B => self.change_ring(SEND, offset - SEND, value),
            _ => self.ram.write(offset, value),
        }
    }
}

/// The cable end of the card, with the memory of one ring.
pub struct Wire {
    fake: Fake,
    memory: Ram,
}

impl Wire {
    pub fn new(fake: &Fake, bus: u64) -> Wire {
        Wire {
            fake: fake.clone(),
            memory: Ram::new(BYTES, bus),
        }
    }

    pub fn memory(&self) -> Ram {
        self.memory.clone()
    }

    /// The place of the next descriptor that the driver has given away.
    fn next(&self, ring: usize) -> Option<usize> {
        let fake = &self.fake;
        assert!(!fake.is_off(ring));
        let bus = self.memory.bus();
        assert_eq!(fake.get(ring), bus as u32);
        assert_eq!(fake.get(ring + 4), (bus >> 32) as u32);
        assert_eq!(fake.get(ring + 8), COUNT * 16);
        let head = fake.get(ring + HEAD);
        (head != fake.get(ring + TAIL)).then(|| {
            fake.ram.write(ring + HEAD, (head + 1) % COUNT);
            head as usize * 16
        })
    }

    fn buffer(&self, entry: usize) -> usize {
        (self.memory.read::<u64>(entry) - self.memory.bus()) as usize
    }

    /// Writes one buffer, as far as the driver allows.
    pub fn deliver(&self, data: &[u8], status: u32, length: usize) -> bool {
        assert_ne!(self.fake.get(RCTL) & 2, 0, "does not receive");
        // Advanced descriptors with one buffer of 2 KiB.
        assert_eq!(self.fake.get(SRRCTL), 1 << 25 | 2);
        let Some(entry) = self.next(RECEIVE) else {
            return false;
        };
        let second: u64 = self.memory.read(entry + 8);
        assert_eq!(second, 0, "no buffer for headers, and not yet done");
        let buffer = self.buffer(entry);
        for (index, byte) in data.iter().enumerate() {
            self.memory.write(buffer + index, *byte);
        }
        // The answer takes the place of the address.
        self.memory.write(entry, 0xABCD_0123_4567_0001u64);
        self.memory.write(entry + 12, length as u16);
        self.memory.write(entry + 14, 0x0FFFu16);
        self.memory.write(entry + 8, status);
        true
    }

    pub fn deliver_frame(&self, data: &[u8]) -> bool {
        self.deliver(data, 3, data.len())
    }

    /// Takes the next frame that the driver sent.
    pub fn take(&self) -> Option<Vec<u8>> {
        assert_ne!(self.fake.get(TCTL) & 2, 0, "does not send");
        let entry = self.next(SEND)?;
        let command: u32 = self.memory.read(entry + 8);
        // Extended, with a report and a checksum, the last part, kind 3.
        assert_eq!(command >> 16, 0x2B30);
        let length = command & 0xFFFF;
        assert_eq!(self.memory.read::<u32>(entry + 12), length << 14);
        let buffer = self.buffer(entry);
        let frame = (buffer..buffer + length as usize).map(|place| self.memory.read(place));
        let frame = frame.collect();
        self.memory.write(entry, 0xABCD_0123_4567_89ABu64);
        self.memory.write(entry + 8, 0u32);
        self.memory.write(entry + 12, 1u32);
        Some(frame)
    }
}
