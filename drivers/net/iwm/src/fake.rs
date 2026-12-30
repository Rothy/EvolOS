//! A made-up card for tests. It reads the shared memory as a real one does and
//! answers at once.

use crate::about::tests::answer as about;
use crate::chip::settings;
use crate::commands::{self, Name};
use crate::image::tests::{FAR, LONG, programs};
use crate::registers::*;
use crate::ring::{FRAME_QUEUE, HELPER_QUEUE, PLACES};
use evolos_cell::fake::Ram;
use evolos_cell::{Memory, Word};
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::fake::Computer;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// The one without and the one with a list of countries, and the one with a
/// section for channels.
pub const OLD: u16 = 0x08b1;
pub const NEW: u16 = 0x3166;
pub const ODD: u16 = 0x24fb;

/// Where the program in the card notes its errors, and the state of the queues.
const ERRORS: u32 = 0x80_0000;
const STATES: u32 = 0x1000;
pub const ERROR: u32 = 0x3456;
/// The number under which the card stays on the channel.
pub const STAY: u32 = 77;

/// A frame that the card sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub flags: u32,
    pub rate: u32,
    pub header: [u8; 24],
    pub content: Vec<u8>,
}

#[derive(Default)]
struct Program {
    is_first: bool,
    received: usize,
    /// The next place in each queue that is open.
    queues: BTreeMap<usize, usize>,
    /// Frames that the card keeps.
    kept: Vec<usize>,
}

struct State {
    computer: Computer,
    device: u16,
    registers: Ram,
    parts: RefCell<BTreeMap<u32, u32>>,
    /// The memory of the card, as far as the driver wrote to it.
    inner: RefCell<BTreeMap<u32, u32>>,
    loaded: RefCell<BTreeMap<u32, Vec<u8>>>,
    causes: Cell<u32>,
    transfers: Cell<u32>,
    program: RefCell<Option<Program>>,
    commands: RefCell<Vec<(u8, u8, Vec<u8>)>>,
    sent: RefCell<Vec<Sent>>,
    answers: RefCell<BTreeMap<(u8, u8), Vec<u8>>>,
    refused: RefCell<BTreeSet<(u8, u8)>>,
    radio_is_off: Cell<bool>,
    is_silent: Cell<bool>,
    keeps_frames: Cell<bool>,
    never_lets_go: Cell<bool>,
    is_gone: Cell<bool>,
}

#[derive(Clone)]
pub struct Fake(Rc<State>);

impl Fake {
    pub fn new(device: u16) -> Fake {
        let revision = if device == NEW { 0x210 } else { 0x144 };
        let fake = Fake(Rc::new(State {
            computer: Computer::default(),
            device,
            registers: Ram::new(0x2000, 0),
            parts: RefCell::default(),
            inner: RefCell::default(),
            loaded: RefCell::default(),
            causes: Cell::default(),
            transfers: Cell::default(),
            program: RefCell::default(),
            commands: RefCell::default(),
            sent: RefCell::default(),
            answers: RefCell::default(),
            refused: RefCell::default(),
            radio_is_off: Cell::default(),
            is_silent: Cell::default(),
            keeps_frames: Cell::default(),
            never_lets_go: Cell::default(),
            is_gone: Cell::default(),
        }));
        fake.put_register(REVISION, revision);
        let file = settings(device).unwrap().file(revision);
        let version = if device == OLD { 17 } else { 29 };
        fake.computer().put_file(file, programs(version));
        fake
    }

    pub fn device(&self) -> u16 {
        self.0.device
    }

    fn register(&self, register: usize) -> u32 {
        self.0.registers.read(register)
    }

    fn put_register(&self, register: usize, value: u32) {
        self.0.registers.write(register, value);
    }

    pub fn computer(&self) -> &Computer {
        &self.0.computer
    }

    pub fn switch_radio(&self, is_off: bool) {
        self.0.radio_is_off.set(is_off);
        self.cause(RADIO_SWITCHED);
    }

    /// The card takes commands and does not answer.
    pub fn be_silent(&self, is_silent: bool) {
        self.0.is_silent.set(is_silent);
    }

    /// The card takes frames and does not send them.
    pub fn keep_frames(&self, keeps: bool) {
        self.0.keeps_frames.set(keeps);
    }

    /// Not even an order to drop its frames helps.
    pub fn never_let_go(&self) {
        self.0.never_lets_go.set(true);
    }

    /// Somebody pulled the card out.
    pub fn go_away(&self) {
        self.0.is_gone.set(true);
    }

    pub fn answer_with(&self, (group, code, _): Name, data: &[u8]) {
        let mut answers = self.0.answers.borrow_mut();
        answers.insert((group, code), data.into());
    }

    pub fn refuse(&self, (group, code, _): Name) {
        self.0.refused.borrow_mut().insert((group, code));
    }

    pub fn cause(&self, bits: u32) {
        self.0.causes.set(self.0.causes.get() | bits);
    }

    /// The commands since the last question.
    pub fn commands(&self) -> Vec<(u8, u8, Vec<u8>)> {
        self.0.commands.take()
    }

    pub fn sent(&self) -> Vec<Sent> {
        self.0.sent.take()
    }

    /// Whether the card may still use the memory of the PC.
    pub fn is_stopped(&self) -> bool {
        let channels = (0..CHANNELS).all(|number| self.register(channel(number)) == 0);
        channels && self.register(RECEIVE) == 0 && self.0.program.borrow().is_none()
    }

    fn load(&self, address: u64, length: usize) -> Vec<u8> {
        self.0.computer.load(address, length)
    }

    fn is_awake(&self) -> bool {
        self.register(CONTROL) & CONTROL_STAY_AWAKE != 0
    }

    fn part(&self, address: u32) -> u32 {
        let parts = self.0.parts.borrow();
        parts.get(&(address & 0xf_ffff)).copied().unwrap_or(0)
    }

    /// Copies a part of the program into the card.
    fn copy(&self) {
        assert_eq!(self.register(LOADING_STATE), LOADING_IS_READY);
        let length = self.register(LOADING_LENGTH);
        let high = u64::from(length >> 28) << 32;
        let from = high | u64::from(self.register(LOADING_FROM));
        let data = self.load(from, (length & 0xfff_ffff) as usize);
        let to = self.register(LOADING_TO);
        let has_hint = self.part(part::LOADER) & part::LOADER_FAR != 0;
        assert_eq!(has_hint, to == FAR);
        self.0.loaded.borrow_mut().insert(to, data);
        self.0.transfers.set(self.0.transfers.get() | 2);
    }

    /// Everything that the driver has to do before the program runs.
    fn start_program(&self) {
        let loaded = self.0.loaded.take();
        let is_first = loaded.len() == 1;
        if is_first {
            assert_eq!(loaded[&0x100], [1; 10]);
        } else {
            let data = [&loaded[&0x100][..], &loaded[&0x2_0100]].concat();
            assert_eq!((data, &loaded[&FAR][..]), (vec![2; LONG], &[3; 9][..]));
        }
        assert_eq!(self.register(RECEIVE), RECEIVE_ON);
        assert_eq!(self.register(RECEIVE_END), 8);
        assert_eq!(self.part(part::POWER) & part::POWER_SOURCE, 0);
        assert_ne!(self.part(part::POWER) & part::POWER_NO_EARLY_RESET, 0);
        let clock = self.part(part::CLOCK) & part::CLOCK_ALWAYS != 0;
        assert_eq!(clock, self.0.device == OLD);
        // The radio of the made-up program, and the revision of the card.
        let revision = self.register(REVISION) & 0xf;
        assert_eq!(self.register(CONFIG) & CONFIG_CHIP, 0x6000 | revision);
        for queue in 0..31 {
            assert_ne!(self.register(queue_address(queue)), 0);
        }
        self.0.program.replace(Some(Program {
            is_first,
            ..Program::default()
        }));
        self.cause(PROGRAM_RUNS);
        let alive = Bytes::default().u16(0xcafe).until(20).u32(ERRORS);
        let alive = alive.until(40).u32(STATES);
        self.tell(commands::RUNS, &alive.until(68).0);
    }

    /// Puts packets into the next place.
    fn put_packets(&self, packets: &[(u8, u8, u8, u8, Vec<u8>)]) {
        let mut program = self.0.program.borrow_mut();
        let program = program.as_mut().expect("no program runs");
        let end = self.register(RECEIVE_END) as usize;
        assert_ne!(program.received, end, "no place is free");
        let places = u64::from(self.register(RECEIVE_PLACES)) << 8;
        let entry = self.load(places + 4 * program.received as u64, 4);
        let entry = u64::from(u32_at(&entry, 0).unwrap()) << 8;
        let mut offset = 0;
        for (group, code, place, queue, data) in packets {
            let head = Bytes::default().u32(data.len() as u32 + 4);
            let packet = head.put(&[*code, *group, *place, *queue]).put(data).0;
            self.0.computer.store(entry + offset, &packet);
            offset += packet.len().next_multiple_of(64) as u64;
        }
        if offset + 8 <= 4096 {
            let end = 0x5555_0000u32.to_le_bytes();
            self.0.computer.store(entry + offset, &end);
        }
        program.received = (program.received + 1) % PLACES;
        let state = u64::from(self.register(RECEIVE_STATUS)) << 4;
        // Only the lowest 12 bits count.
        let count = 0xf000 | program.received as u16;
        self.0.computer.store(state, &count.to_le_bytes());
        self.cause(1 << 31);
    }

    /// The card tells something on its own.
    pub fn tell(&self, name: Name, data: &[u8]) {
        self.tell_all(&[(name, data.into())]);
    }

    pub fn tell_all(&self, packets: &[(Name, Vec<u8>)]) {
        let packets = packets.iter().map(|((group, code, _), data)| {
            let data = data.clone();
            (*group, *code, 0, 0x80, data)
        });
        self.put_packets(&packets.collect::<Vec<_>>());
    }

    /// The pieces of memory of an entry in a queue.
    fn entry(&self, queue: usize, place: usize) -> Vec<Vec<u8>> {
        let ring = u64::from(self.register(queue_address(queue))) << 8;
        let entry = self.load(ring + 128 * place as u64, 128);
        assert!((1..=20).contains(&entry[3]));
        let pieces = entry[4..].as_chunks::<6>().0;
        let piece = |piece: &[u8; 6]| {
            let low = u64::from(u32_at(piece, 0).unwrap());
            let high = u16_at(piece, 4).unwrap();
            assert_ne!(high >> 4, 0);
            self.load(low | u64::from(high & 0xf) << 32, (high >> 4).into())
        };
        pieces[..entry[3].into()].iter().map(piece).collect()
    }

    fn length(&self, queue: usize, place: usize) -> u16 {
        let tables = u64::from(self.part(part::QUEUES_LENGTHS)) << 10;
        let start = tables + 640 * queue as u64;
        let at = |place: usize| u16_at(&self.load(start + 2 * place as u64, 2), 0).unwrap();
        if place < 64 {
            assert_eq!(at(place), at(256 + place), "the first ones come again");
        }
        at(place)
    }

    /// The driver filled a queue up to this place.
    fn take(&self, queue: usize, end: usize) {
        let place = {
            let mut program = self.0.program.borrow_mut();
            // Before the program runs, the driver only says where a queue starts.
            let Some(program) = program.as_mut() else {
                return;
            };
            let next = program.queues.entry(queue).or_default();
            let place = *next;
            if place == end {
                return;
            }
            *next = (place + 1) % PLACES;
            assert_eq!(*next, end);
            place
        };
        match queue {
            0 => self.take_command(place),
            FRAME_QUEUE => self.take_frame(place),
            _ => panic!("nobody fills this queue"),
        }
    }

    fn take_command(&self, place: usize) {
        assert!(self.is_awake(), "the card may sleep over a command");
        assert_ne!(self.part(part::QUEUES_RUN), 0);
        assert_ne!(self.part(part::QUEUES_ON) & 1, 0);
        assert_eq!(self.0.inner.borrow()[&(STATES + 0x604)], 0x40_0040);
        assert_eq!(self.length(0, place), 2);
        let entry = self.entry(0, place);
        assert_eq!(entry.len(), 1);
        let [code, group, index, queue] = *entry[0].first_chunk().unwrap();
        assert_eq!((usize::from(index), queue), (place, 0));
        let content = match group {
            0 => &entry[0][4..],
            _ => {
                let length = u16_at(&entry[0], 4).unwrap();
                assert_eq!(entry[0].len(), 8 + usize::from(length));
                &entry[0][8..]
            }
        };
        let name = (group, code);
        self.0
            .commands
            .borrow_mut()
            .push((group, code, content.into()));
        if self.0.is_silent.get() {
            return;
        }
        if self.0.refused.borrow().contains(&name) {
            return self.put_packets(&[(0, commands::REFUSED.1, index, 0, vec![0; 20])]);
        }
        let own = self.0.answers.borrow().get(&name).cloned();
        let answer = own.unwrap_or_else(|| self.answer(name, content));
        self.put_packets(&[(group, code, index, 0, answer)]);
        self.work(name);
    }

    fn answer(&self, (group, code): (u8, u8), content: &[u8]) -> Vec<u8> {
        let length = content.len();
        match (group, code, 0) {
            commands::ABOUT_CARD => about(content, self.0.device == ODD),
            commands::BINDING => {
                assert_eq!(length, 24);
                vec![0; 4]
            }
            commands::STATION => {
                assert_eq!(length, 44);
                vec![1, 0, 0, 0]
            }
            commands::STAY_ON_CHANNEL => {
                assert_eq!(length, 36);
                Bytes::default().all(&[0, 0, STAY, 0]).0
            }
            commands::END_SCAN => vec![1, 0, 0, 0],
            commands::OPEN_QUEUE => {
                assert!([HELPER_QUEUE, FRAME_QUEUE].contains(&content[3].into()));
                Vec::new()
            }
            commands::KEY => {
                assert_eq!(length, 64);
                Vec::new()
            }
            commands::SHARES => {
                assert_eq!(length, 48);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// What the card does after a command.
    fn work(&self, (group, code): (u8, u8)) {
        let is_first = self.0.program.borrow().as_ref().unwrap().is_first;
        match (group, code, 0) {
            commands::CALIBRATION if is_first => {
                let measured = |kind: u16, content: &[u8]| {
                    let note = Bytes::default().u16(kind).u16(content.len() as u16);
                    (commands::MEASURED, note.put(content).0)
                };
                self.tell_all(&[
                    measured(4, &[1, 0, 5]),
                    measured(1, &[6; 5]),
                    measured(2, &[7; 7]),
                ]);
                self.tell(commands::PREPARED, &[]);
            }
            commands::END_SCAN => {
                let round = (commands::SCAN_ROUND_DONE, vec![]);
                self.tell_all(&[round, (commands::SCAN_DONE, vec![])]);
            }
            commands::FLUSH if !self.0.never_lets_go.get() => {
                let kept = {
                    let mut program = self.0.program.borrow_mut();
                    std::mem::take(&mut program.as_mut().unwrap().kept)
                };
                for place in kept {
                    self.tell_sent(place);
                }
            }
            _ => {}
        }
    }

    fn tell_sent(&self, place: usize) {
        // The number of the frame goes on after the last place.
        let end = 0x700 | (place as u32 + 1) & 0xff;
        let answer = Bytes::default().u8(1).until(40).u32(end).0;
        self.put_packets(&[(0, commands::SEND.1, place as u8, FRAME_QUEUE as u8, answer)]);
    }

    fn take_frame(&self, place: usize) {
        let entry = self.entry(FRAME_QUEUE, place);
        assert_eq!(entry[0].len(), 16);
        let head = [&entry[0][..], &entry[1]].concat();
        assert_eq!(head[..4], [commands::SEND.1, 0, place as u8, 5]);
        let command = &head[4..];
        let header: [u8; 24] = *command[56..].first_chunk().unwrap();
        assert_eq!(command.len(), 80);
        let content = entry[2..].concat();
        assert_eq!(u16_at(command, 0), Some(24 + content.len() as u16));
        // The card writes the number of tries into the same piece of memory.
        let tries = u64::from(u32_at(command, 44).unwrap()) | u64::from(command[48]) << 32;
        assert_eq!(self.load(tries, 4), [0; 4]);
        self.0.computer.store(tries, &[1, 0, 0, 0]);
        let ring = u64::from(self.register(queue_address(FRAME_QUEUE))) << 8;
        let start = self.load(ring + 128 * place as u64 + 4, 6);
        let start = u64::from(u32_at(&start, 0).unwrap()) | u64::from(start[4] & 0xf) << 32;
        assert_eq!(tries, start + 12);
        let proof = if command[17] == 0 { 0 } else { 8 };
        let words = (24 + content.len() + proof + 8).div_ceil(4);
        assert_eq!(usize::from(self.length(FRAME_QUEUE, place)), words);
        self.0.sent.borrow_mut().push(Sent {
            flags: u32_at(command, 4).unwrap(),
            rate: u32_at(command, 12).unwrap(),
            header,
            content,
        });
        if self.0.keeps_frames.get() {
            let mut program = self.0.program.borrow_mut();
            program.as_mut().unwrap().kept.push(place);
        } else {
            self.tell_sent(place);
        }
    }

    fn write_register(&self, register: usize, value: u32) {
        let window = || {
            assert!(self.is_awake(), "a sleeping card has no parts");
            let window = self.register(PART_WRITE_ADDRESS);
            assert_eq!(window >> 24, 3);
            window & 0xf_ffff
        };
        match register {
            CAUSES => self.0.causes.set(self.0.causes.get() & !value),
            TRANSFERS => self.0.transfers.set(self.0.transfers.get() & !value),
            RESET if value & RESET_ALL != 0 => {
                self.0.program.take();
                self.0.loaded.take();
                self.0.parts.take();
                self.0.inner.take();
                self.0.causes.set(0);
                self.0.transfers.set(0);
                for register in [CONTROL, RESET, CONFIG] {
                    self.put_register(register, 0);
                }
            }
            RESET if value == 0 && !self.0.loaded.borrow().is_empty() => self.start_program(),
            PART_WRITE => {
                self.0.parts.borrow_mut().insert(window(), value);
            }
            INNER_WRITE => {
                assert!(self.is_awake());
                let address = self.register(INNER_WRITE_ADDRESS);
                self.0.inner.borrow_mut().insert(address, value);
                self.put_register(INNER_WRITE_ADDRESS, address + 4);
            }
            INNER_READ_ADDRESS => self.put_register(INNER_READ, 1),
            QUEUE_END => self.take((value >> 8) as usize, (value & 0xff) as usize),
            _ if register == channel(LOADING) && value & CHANNEL_ON != 0 => self.copy(),
            _ => {}
        }
    }

    fn read_register(&self, register: usize) {
        let stored = self.register(register);
        let is_off = self.0.radio_is_off.get();
        let value = match register {
            // As long as something is copied, its cause comes again.
            CAUSES if self.0.transfers.get() & 3 != 0 => self.0.causes.get() | COPIED,
            CAUSES => self.0.causes.get(),
            CONTROL => {
                let runs = u32::from(stored & CONTROL_START != 0) * CONTROL_CLOCK;
                let radio = u32::from(!is_off) * CONTROL_RADIO_ALLOWED;
                stored & !CONTROL_RADIO_ALLOWED | runs | radio
            }
            RESET => stored | RESET_BUS_IS_QUIET,
            RECEIVE_STATE => RECEIVE_IS_IDLE,
            CHANNEL_STATE => 0xff << 16,
            PART_READ => {
                assert!(self.is_awake(), "a sleeping card has no parts");
                self.part(self.register(PART_READ_ADDRESS))
            }
            _ => stored,
        };
        self.put_register(register, value);
    }
}

impl Memory for Fake {
    fn read<T: Word>(&self, offset: usize) -> T {
        if self.0.is_gone.get() {
            let nothing = Ram::new(8, 0);
            nothing.write(0, u64::MAX);
            return nothing.read(0);
        }
        let register = offset & !3;
        // The second read of the table about errors has the number.
        if register == INNER_READ {
            let value: T = self.0.registers.read(offset);
            self.put_register(INNER_READ, ERROR);
            return value;
        }
        self.read_register(register);
        self.0.registers.read(offset)
    }

    fn write<T: Word>(&self, offset: usize, value: T) {
        let register = offset & !3;
        self.0.registers.write(offset, value);
        self.write_register(register, self.0.registers.read(register));
    }
}
