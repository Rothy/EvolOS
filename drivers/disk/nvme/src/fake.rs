//! A controller for tests. It runs a command as soon as its doorbell rings.

use crate::{
    controller::{About, Controller, Fault, PAGES},
    queue::{ANSWER, COMMAND},
    registers::*,
};
use core::{
    cell::{Cell, RefCell},
    ops::Range,
    time::Duration,
};
use evolos_cell::{DeviceMemory, Memory, Word, fake::Ram};
use evolos_protocol::BLOCK;
use std::{boxed::Box, collections::BTreeMap, rc::Rc};

#[derive(Clone)]
pub struct Namespace {
    pub blocks: u64,
    /// Of its blocks, as a power of two.
    pub shift: u8,
    pub extra_bytes: u8,
    pub format: u8,
    pub is_refused: bool,
}

impl Default for Namespace {
    fn default() -> Self {
        Namespace {
            blocks: 1000,
            shift: 9,
            extra_bytes: 0,
            format: 1,
            is_refused: false,
        }
    }
}

#[derive(Clone)]
pub struct Behavior {
    /// Size of the registers.
    pub bytes: usize,
    pub entries: u32,
    pub stride: u32,
    pub smallest_page: u32,
    pub knows_nvm: bool,
    pub is_gone: bool,
    pub starts: bool,
    pub kind: u8,
    pub command_size: u8,
    /// A command and the status it gets.
    pub refuses: Option<(u8, u32)>,
    pub namespaces: Vec<Namespace>,
}

impl Default for Behavior {
    fn default() -> Self {
        Behavior {
            bytes: 0x2000,
            entries: 1024,
            stride: 0,
            smallest_page: 0,
            knows_nvm: true,
            is_gone: false,
            starts: true,
            kind: 1,
            command_size: 6,
            refuses: None,
            namespaces: vec![Namespace::default()],
        }
    }
}

/// How far a pair of queues is.
#[derive(Clone, Default)]
struct Pair {
    commands: Option<Ram>,
    answers: Option<Ram>,
    entries: usize,
    head: usize,
    tail: usize,
    old_phase: bool,
}

#[derive(Clone)]
pub struct Fake {
    pub ram: Ram,
    behavior: Rc<Behavior>,
    pages: [Ram; PAGES],
    pairs: Rc<RefCell<[Pair; 2]>>,
    /// The queue and the code of each.
    pub commands: Rc<RefCell<Vec<(usize, u8)>>>,
    pub bad_block: Rc<Cell<Option<u64>>>,
    written: Rc<RefCell<Written>>,
    pub is_silent: Rc<Cell<bool>>,
    pub answers_wrong: Rc<Cell<bool>>,
    resets: Rc<Cell<usize>>,
    time: Rc<Cell<Duration>>,
}

/// By namespace and block.
type Written = BTreeMap<(u32, u64), Vec<u8>>;
type Pause = Box<dyn FnMut(Duration) -> Duration>;

pub fn content(namespace: u32, block: u64) -> Vec<u8> {
    let number = (u64::from(namespace) << 32 | block).to_le_bytes();
    number.repeat(BLOCK / 8)
}

impl Fake {
    pub fn new(behavior: Behavior) -> Fake {
        let ram = Ram::new(0x2000, 0);
        ram.write(CAP, 4 << 24 | (behavior.entries - 1));
        let commands = u32::from(behavior.knows_nvm) << 5;
        ram.write(
            CAP + 4,
            behavior.smallest_page << 16 | commands | behavior.stride,
        );
        if behavior.is_gone {
            for register in [CAP, CAP + 4, CC, CSTS] {
                ram.write(register, u32::MAX);
            }
        }
        // Above 4 GB, to see that both halves arrive.
        let page = |index: usize| Ram::new(4096, 0x7_0000_0000 + index as u64 * 4096);
        Fake {
            ram,
            behavior: Rc::new(behavior),
            pages: core::array::from_fn(page),
            pairs: Rc::default(),
            commands: Rc::default(),
            bad_block: Rc::default(),
            written: Rc::default(),
            is_silent: Rc::default(),
            answers_wrong: Rc::default(),
            resets: Rc::default(),
            time: Rc::default(),
        }
    }

    pub fn start(&self) -> Result<(Controller<Fake, Ram, Pause>, About), Fault> {
        let fake = self.clone();
        let pause = move |time| {
            fake.time.set(fake.time.get() + time);
            if fake.get(CC) & cc::ENABLE != 0 && fake.behavior.starts {
                fake.ram.write(CSTS, fake.get(CSTS) | csts::READY);
            }
            fake.time.get()
        };
        let bytes = self.behavior.bytes;
        Controller::start(self.clone(), bytes, self.pages.clone(), Box::new(pause))
    }

    pub fn get(&self, register: usize) -> u32 {
        self.ram.read(register)
    }

    pub fn time(&self) -> Duration {
        self.time.get()
    }

    pub fn runs_already(&self, status: u32) {
        self.ram.write(CC, 0x46_0001u32);
        self.ram.write(CSTS, status);
    }

    pub fn was_reset(&self) -> bool {
        self.resets.get() > 0
    }

    fn page(&self, address: u64) -> Ram {
        let mut pages = self.pages.iter();
        let page = pages.find(|page| page.bus() == address);
        page.expect("the driver owns this page").clone()
    }

    fn enable(&self) {
        let address =
            |register| u64::from(self.get(register + 4)) << 32 | u64::from(self.get(register));
        assert_eq!(self.get(AQA) & 0xFFFF, self.get(AQA) >> 16);
        assert_eq!(self.get(CSTS) & csts::READY, 0);
        self.pairs.borrow_mut()[0] = Pair {
            commands: Some(self.page(address(ASQ))),
            answers: Some(self.page(address(ACQ))),
            entries: (self.get(AQA) & 0xFFF) as usize + 1,
            ..Pair::default()
        };
    }

    fn ring(&self, number: usize, tail: usize) {
        let mut pair = self.pairs.borrow()[number].clone();
        assert_eq!((pair.tail + 1) % pair.entries, tail, "one at a time");
        pair.tail = tail;
        let memory = pair.commands.as_ref().expect("the queue exists");
        let start = pair.head * COMMAND;
        let words: Vec<u32> = (0..COMMAND)
            .step_by(4)
            .map(|place| memory.read(start + place))
            .collect();
        for unused in [2, 3, 4, 5, 8, 9, 13, 14, 15] {
            assert_eq!(words[unused], 0);
        }
        pair.head = tail;
        self.pairs.borrow_mut()[number] = pair;
        if self.is_silent.get() {
            return;
        }
        let code = words[0] as u8;
        self.commands.borrow_mut().push((number, code));
        let status = match self.behavior.refuses {
            Some((refused, status)) if refused == code => status,
            _ => self.run(number, code, &words),
        };
        self.answer(number, (words[0] >> 16) as u16, status);
    }

    fn answer(&self, number: usize, id: u16, status: u32) {
        let pair = &mut self.pairs.borrow_mut()[number];
        let memory = pair.answers.as_ref().unwrap();
        // The controller has its own position, which is the one before.
        let place = (pair.head + pair.entries - 1) % pair.entries * ANSWER;
        let id = u32::from(id) + u32::from(self.answers_wrong.get());
        let phase = u32::from(!pair.old_phase);
        memory.write(place + 12, status << 17 | phase << 16 | id);
        pair.old_phase ^= pair.head == 0;
    }

    fn run(&self, queue: usize, code: u8, words: &[u32]) -> u32 {
        let address = u64::from(words[7]) << 32 | u64::from(words[6]);
        let namespace = words[1] as usize;
        match (queue, code) {
            (0, 0x06) if words[10] == 1 => self.tell_about_controller(&self.page(address)),
            (0, 0x06) => {
                assert_eq!(words[10], 0);
                let namespace = &self.behavior.namespaces[namespace - 1];
                if namespace.is_refused {
                    return 0x00B;
                }
                tell_about(namespace, &self.page(address));
            }
            (0, 0x09) => assert_eq!((words[10], words[11]), (7, 0)),
            (0, 0x05) => {
                assert_eq!((words[10] & 0xFFFF, words[11]), (1, 1));
                let pair = &mut self.pairs.borrow_mut()[1];
                pair.answers = Some(self.page(address));
                pair.entries = (words[10] >> 16) as usize + 1;
                assert!(pair.entries as u32 <= self.behavior.entries);
            }
            (0, 0x01) => {
                let pair = &mut self.pairs.borrow_mut()[1];
                assert!(pair.answers.is_some());
                let size = pair.entries as u32 - 1;
                assert_eq!((words[10], words[11]), (size << 16 | 1, 1 << 16 | 1));
                pair.commands = Some(self.page(address));
            }
            (0, 0x00) => {
                assert_eq!((words[10], words[11]), (1, 0));
                let pair = &mut self.pairs.borrow_mut()[1];
                assert!(pair.commands.take().is_some());
            }
            (0, 0x04) => {
                assert_eq!((words[10], words[11]), (1, 0));
                let pair = &mut self.pairs.borrow_mut()[1];
                assert!(pair.commands.is_none() && pair.answers.take().is_some());
            }
            (1, 0x02) => return self.read_blocks(words, &self.page(address)),
            (1, 0x01) => return self.write_blocks(words, &self.page(address)),
            (1, 0x00) => assert_eq!((address, &words[10..13]), (0, &[0; 3][..])),
            other => panic!("not a command of this driver: {other:?}"),
        }
        0
    }

    fn tell_about_controller(&self, page: &Ram) {
        let put = |place: usize, bytes: &[u8]| {
            for (index, byte) in bytes.iter().enumerate() {
                page.write(place + index, *byte);
            }
        };
        put(4, b"SECRET-SERIAL-NUMBER");
        put(24, format!("{:40}", "Fast Disk 1").as_bytes());
        put(111, &[self.behavior.kind]);
        put(512, &[0x60 | self.behavior.command_size, 0x44]);
        put(516, &(self.behavior.namespaces.len() as u32).to_le_bytes());
    }

    /// The blocks that a command is about, in units of [`BLOCK`].
    fn row(&self, words: &[u32]) -> Option<Range<u64>> {
        let namespace = &self.behavior.namespaces[words[1] as usize - 1];
        let start = u64::from(words[11]) << 32 | u64::from(words[10]);
        let end = start + u64::from(words[12]) + 1;
        assert!(end <= namespace.blocks);
        let per_read = 1 << (namespace.shift - 9);
        assert!((end - start) * per_read * BLOCK as u64 <= 4096);
        let is_bad = self
            .bad_block
            .get()
            .is_some_and(|bad| (start..end).contains(&bad));
        (!is_bad).then_some(start * per_read..end * per_read)
    }

    fn read_blocks(&self, words: &[u32], page: &Ram) -> u32 {
        let Some(row) = self.row(words) else {
            return 0x281;
        };
        let written = self.written.borrow();
        for (index, block) in row.enumerate() {
            let known = written.get(&(words[1], block)).cloned();
            let content = known.unwrap_or_else(|| content(words[1], block));
            for (place, byte) in content.into_iter().enumerate() {
                page.write(index * BLOCK + place, byte);
            }
        }
        0
    }

    fn write_blocks(&self, words: &[u32], page: &Ram) -> u32 {
        let Some(row) = self.row(words) else {
            return 0x280;
        };
        for (index, block) in row.enumerate() {
            let places = (0..BLOCK).map(|place| page.read(index * BLOCK + place));
            let mut written = self.written.borrow_mut();
            written.insert((words[1], block), places.collect());
        }
        0
    }
}

fn tell_about(namespace: &Namespace, page: &Ram) {
    for place in (0..4096).step_by(8) {
        page.write(place, 0u64);
    }
    page.write(0, namespace.blocks);
    let format = namespace.format;
    page.write(25, 63u8);
    page.write(26, format & 0xF | format >> 4 << 5);
    let place = 128 + usize::from(format) * 4;
    page.write(place, u16::from(namespace.extra_bytes));
    page.write(place + 2, namespace.shift);
}

impl Memory for Fake {
    fn read<T: Word>(&self, offset: usize) -> T {
        assert!(offset < DOORBELLS, "doorbells cannot be read");
        assert_eq!(size_of::<T>(), 4);
        self.ram.read(offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        assert_eq!(size_of::<T>(), 4);
        let scratch = Ram::new(8, 0);
        scratch.write(0, value);
        let value: u32 = scratch.read(0);
        if let Some(doorbell) = offset.checked_sub(DOORBELLS) {
            let stride = 4 << self.behavior.stride;
            assert!(doorbell.is_multiple_of(stride) && doorbell / stride < 4);
            let number = doorbell / stride;
            if number.is_multiple_of(2) {
                self.ring(number / 2, value as usize);
            }
            return;
        }
        let was_enabled = self.get(CC) & cc::ENABLE != 0;
        self.ram.write(offset, value);
        if offset == CC && self.get(CAP) != u32::MAX {
            match (was_enabled, value & cc::ENABLE != 0) {
                (false, true) => {
                    assert_eq!(value, 0x46_0001);
                    self.enable();
                }
                (true, false) => {
                    self.resets.set(self.resets.get() + 1);
                    self.ram.write(CSTS, 0u32);
                }
                (true, true) => {
                    assert_eq!(value, 0x46_4001);
                    if !self.is_silent.get() {
                        self.ram.write(CSTS, csts::READY | csts::AT_REST);
                    }
                }
                _ => {}
            }
        }
    }
}
