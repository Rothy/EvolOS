//! A made-up card for tests. It reads the shared memory as a real one does and
//! answers at once.

use crate::bytes::{Bytes, u16_at, u32_at};
use crate::commands::{self, Name};
use crate::hardware::{Host, millis};
use crate::image::tests::{CARD, program, settings};
use crate::registers::*;
use crate::ring::{PLACES, RECEIVED};
use evolos_cell::fake::Ram;
use evolos_cell::{DeviceMemory, Memory, Word};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

pub const OWN: [u8; 6] = [2, 0, 0, 0, 0, 1];
pub const OLD: u16 = 0x2723;
pub const NEW: u16 = 0x2725;
/// Where the program in the card notes its errors.
const ERRORS: u32 = 0x80_0000;
pub const ERROR: u32 = 0x3456;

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
    free: u64,
    state: u64,
    commands: u64,
    frames: u64,
    lengths: u64,
    received: usize,
    next_command: usize,
    next_frame: usize,
    has_said: bool,
}

struct State {
    is_new: bool,
    registers: Ram,
    parts: RefCell<BTreeMap<u32, u32>>,
    clock: Cell<Duration>,
    memories: RefCell<Vec<(usize, Ram)>>,
    files: RefCell<BTreeMap<String, &'static [u8]>>,
    causes: Cell<u32>,
    program: RefCell<Option<Program>>,
    commands: RefCell<Vec<(u8, u8, Vec<u8>)>>,
    sent: RefCell<Vec<Sent>>,
    answers: RefCell<BTreeMap<(u8, u8), Vec<u8>>>,
    refused: RefCell<BTreeSet<(u8, u8)>>,
    radio_is_off: Cell<bool>,
    is_silent: Cell<bool>,
    keeps_frames: Cell<bool>,
    is_gone: Cell<bool>,
}

#[derive(Clone)]
pub struct Fake(Rc<State>);

impl Fake {
    pub fn new(device: u16) -> Fake {
        let is_new = device == NEW;
        let (revision, radio) = if is_new {
            (0x420, 0x10d000)
        } else {
            (0x340, 0x10a100)
        };
        let fake = Fake(Rc::new(State {
            is_new,
            registers: Ram::new(0x2000, 0),
            parts: RefCell::default(),
            clock: Cell::default(),
            memories: RefCell::default(),
            files: RefCell::default(),
            causes: Cell::default(),
            program: RefCell::default(),
            commands: RefCell::default(),
            sent: RefCell::default(),
            answers: RefCell::default(),
            refused: RefCell::default(),
            radio_is_off: Cell::default(),
            is_silent: Cell::default(),
            keeps_frames: Cell::default(),
            is_gone: Cell::default(),
        }));
        fake.put_register(REVISION, revision);
        fake.put_register(RADIO, radio);
        let [a, b, c, d, e, f] = OWN;
        fake.put_register(ADDRESS_OF_CARD, u32::from_le_bytes([d, c, b, a]));
        fake.put_register(ADDRESS_OF_CARD + 4, u32::from_le_bytes([f, e, 0, 0]));
        let file = if is_new { "IWXTY.FW" } else { "IWXCC.FW" };
        fake.put_file(file, program(is_new));
        if is_new {
            fake.put_file("IWXTYP.FW", settings(0x42, 0x10d));
        }
        fake
    }

    pub fn device(&self) -> u16 {
        if self.0.is_new { NEW } else { OLD }
    }

    fn put_register(&self, register: usize, value: u32) {
        self.0.registers.write(register, value);
    }

    pub fn put_file(&self, name: &str, file: Vec<u8>) {
        let mut files = self.0.files.borrow_mut();
        files.insert(name.into(), file.leak());
    }

    pub fn remove_files(&self) {
        self.0.files.borrow_mut().clear();
    }

    pub fn switch_radio(&self, is_off: bool) {
        self.0.radio_is_off.set(is_off);
        self.cause(RADIO_SWITCHED);
    }

    /// The card takes commands and does not answer.
    pub fn be_silent(&self, is_silent: bool) {
        self.0.is_silent.set(is_silent);
    }

    /// The card takes frames and never says that they are gone.
    pub fn keep_frames(&self, keeps: bool) {
        self.0.keeps_frames.set(keeps);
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

    pub fn wait(&self, time: Duration) {
        self.0.clock.set(self.0.clock.get() + time);
    }

    /// The commands since the last question.
    pub fn commands(&self) -> Vec<(u8, u8, Vec<u8>)> {
        self.0.commands.take()
    }

    pub fn sent(&self) -> Vec<Sent> {
        self.0.sent.take()
    }

    pub fn part(&self, address: u32) -> u32 {
        let address = self.place(address);
        let parts = self.0.parts.borrow();
        parts.get(&address).copied().unwrap_or(0)
    }

    fn place(&self, address: u32) -> u32 {
        address & if self.0.is_new { 0xff_ffff } else { 0xf_ffff }
    }

    fn moved(&self, address: u32) -> u32 {
        address + u32::from(self.0.is_new) * part::NEW_OFFSET
    }

    fn memory_at(&self, address: u64, length: usize) -> (Ram, usize) {
        let memories = self.0.memories.borrow();
        let found = memories.iter().find_map(|(bytes, ram)| {
            let offset = usize::try_from(address.checked_sub(ram.bus())?).ok()?;
            (offset + length <= *bytes).then(|| (ram.clone(), offset))
        });
        found.expect("the card reaches outside of its memory")
    }

    fn load(&self, address: u64, length: usize) -> Vec<u8> {
        let (ram, start) = self.memory_at(address, length);
        (start..start + length)
            .map(|offset| ram.read(offset))
            .collect()
    }

    fn store(&self, address: u64, data: &[u8]) {
        let (ram, start) = self.memory_at(address, data.len());
        for (index, byte) in data.iter().enumerate() {
            ram.write(start + index, *byte);
        }
    }

    fn address(&self, address: u64) -> u64 {
        let bytes = self.load(address, 8);
        u64::from_le_bytes(bytes.try_into().unwrap())
    }

    fn start_program(&self) {
        let low = |register| u64::from(self.0.registers.read::<u32>(register));
        let register = if self.0.is_new { NEW_CONTEXT } else { CONTEXT };
        let context = low(register) | low(register + 4) << 32;
        let at = |offset| self.address(context + offset);
        let (free, state, commands, pieces) = if self.0.is_new {
            let scratch = at(88);
            let (free, pieces) = (self.address(scratch + 48), scratch + 124);
            let loader = low(LOADER) | low(LOADER + 4) << 32;
            let size = self.0.registers.read::<u32>(LOADER_SIZE) as usize;
            assert_eq!(self.load(loader, size), [5; 20]);
            (free, at(16), at(52), pieces)
        } else {
            (at(24), at(40), at(48), context + 192)
        };
        let piece = |index: u64| self.address(pieces + 8 * index);
        assert_eq!(self.load(piece(0), 5000), [2; 5000]);
        assert_eq!(self.load(piece(1), 8), [3; 8]);
        assert_eq!((piece(2), piece(65)), (0, 0));
        assert_eq!(self.load(piece(64), 10), [1; 10]);
        assert_eq!(self.load(piece(128), 100), [4; 100]);
        self.0.program.replace(Some(Program {
            free,
            state,
            commands,
            ..Program::default()
        }));
        self.cause(PROGRAM_RUNS);
    }

    /// Puts packets into the next place, as the old cards do.
    fn put_packets(&self, packets: &[(u8, u8, u8, u8, Vec<u8>)]) {
        let mut program = self.0.program.borrow_mut();
        let program = program.as_mut().expect("no program runs");
        let end = self.0.registers.read::<u32>(FREE_END) as usize;
        assert_ne!(program.received, end % RECEIVED, "no place is free");
        let place = program.received;
        let entry = match self.0.is_new {
            true => self.address(program.free + 16 * place as u64 + 8),
            false => self.address(program.free + 8 * place as u64) & !0xfff,
        };
        let mut offset = 0;
        for (group, code, place, queue, data) in packets {
            let head = Bytes::default().u32(data.len() as u32 + 4);
            let packet = head.put(&[*code, *group, *place, *queue]).put(data).0;
            self.store(entry + offset, &packet);
            offset += packet.len().next_multiple_of(64) as u64;
        }
        if offset + 8 <= 4096 {
            self.store(entry + offset, &0x5555_0000u32.to_le_bytes());
        }
        program.received = (place + 1) % RECEIVED;
        self.store(program.state, &(program.received as u16).to_le_bytes());
        self.cause(1 << 31);
    }

    /// The card tells something on its own.
    pub fn tell(&self, (group, code, _): Name, data: &[u8]) {
        self.put_packets(&[(group, code, 0, 0x80, data.into())]);
    }

    pub fn tell_all(&self, packets: &[(Name, Vec<u8>)]) {
        let packets = packets.iter().map(|((group, code, _), data)| {
            let data = data.clone();
            (*group, *code, 0, 0x80, data)
        });
        self.put_packets(&packets.collect::<Vec<_>>());
    }

    /// The pieces of memory of an entry in a ring, joined.
    fn entry(&self, ring: u64, place: usize) -> Vec<u8> {
        let entry = self.load(ring + 256 * place as u64, 256);
        let count = usize::from(u16_at(&entry, 0).unwrap());
        assert!((1..=25).contains(&count));
        let pieces = entry[2..].as_chunks::<10>().0;
        assert_eq!(u16_at(&pieces[0], 0), Some(20));
        let piece = |piece: &[u8; 10]| {
            let [a, b, address @ ..] = *piece;
            let length = u16::from_le_bytes([a, b]);
            assert_ne!(length, 0);
            self.load(u64::from_le_bytes(address), length.into())
        };
        pieces[..count].iter().flat_map(piece).collect()
    }

    fn take_command(&self, end: usize) {
        let (ring, place) = {
            let mut program = self.0.program.borrow_mut();
            let program = program.as_mut().expect("no program runs");
            let place = program.next_command % PLACES;
            program.next_command = match self.0.is_new {
                true => program.next_command + 1,
                false => (program.next_command + 1) % PLACES,
            };
            assert_eq!(program.next_command & 0xffff, end);
            (program.commands, place)
        };
        let bytes = self.command_entry(ring, place);
        let [code, group, index, queue, low, high, _, _] = *bytes.first_chunk().unwrap();
        assert_eq!((usize::from(index), queue), (place, 0));
        let content = &bytes[8..];
        assert_eq!(content.len(), usize::from(u16::from_le_bytes([low, high])));
        let name = (if group == 1 { 0 } else { group }, code);
        let mut commands = self.0.commands.borrow_mut();
        commands.push((name.0, name.1, content.into()));
        drop(commands);
        if self.0.is_silent.get() {
            return;
        }
        if self.0.refused.borrow().contains(&name) {
            return self.put_packets(&[(0, commands::REFUSED.1, index, 0, vec![0; 20])]);
        }
        let own = self.0.answers.borrow().get(&name).cloned();
        let answer = own.unwrap_or_else(|| self.answer(name, content));
        self.put_packets(&[(group, code, index, 0, answer)]);
        let is = |other: Name| name == (other.0, other.1);
        if is(commands::NO_MORE_SETTINGS) {
            self.tell(commands::PREPARED, &[]);
        } else if is(commands::END_SCAN) {
            self.tell(commands::SCAN_DONE, &[]);
        }
    }

    /// The first piece of a short command is shorter than 20 bytes.
    fn command_entry(&self, ring: u64, place: usize) -> Vec<u8> {
        let entry = self.load(ring + 256 * place as u64, 22);
        match u16_at(&entry, 2) {
            Some(20) => self.entry(ring, place),
            Some(length) => {
                assert_eq!(u16_at(&entry, 0), Some(1));
                let address = u64::from_le_bytes(*entry[4..].first_chunk().unwrap());
                self.load(address, length.into())
            }
            None => unreachable!(),
        }
    }

    fn answer(&self, (group, code): (u8, u8), content: &[u8]) -> Vec<u8> {
        let is = |other: Name| (group, code) == (other.0, other.1);
        let channels = |flags: u32| [flags; 51];
        if is(commands::ABOUT_CARD) {
            let about = Bytes::default().zeros(8).all(&[3, 0, 0, 1, 51]);
            return about.all(&channels(9)).until(468).0;
        }
        if is(commands::COUNTRY) {
            // One channel less than the card can.
            let mut flags = channels(9);
            flags[12] = 0;
            let answer = Bytes::default().zeros(16).u32(51);
            return answer.all(&flags).0;
        }
        if is(commands::BINDING) {
            return vec![0; 4];
        }
        if is(commands::STATION) {
            return vec![1, 0, 0, 0];
        }
        if is(commands::QUEUE) {
            let mut program = self.0.program.borrow_mut();
            let program = program.as_mut().unwrap();
            program.next_frame = 0;
            if u32_at(content, 0) == Some(0) {
                let at = |offset| u64::from_le_bytes(*content[offset..].first_chunk().unwrap());
                (program.lengths, program.frames) = (at(20), at(28));
                return vec![1, 0, 0, 0, 0, 0, 0, 0];
            }
            program.frames = 0;
            return Vec::new();
        }
        if is(commands::FLUSH) {
            let end = self.0.program.borrow().as_ref().unwrap().next_frame as u16;
            let answer = Bytes::default().u16(0).u16(1);
            return answer.u16(15).u16(1).u16(0).u16(end).until(132).0;
        }
        Vec::new()
    }

    fn take_frame(&self, end: usize) {
        let (place, next, frames, lengths) = {
            let mut program = self.0.program.borrow_mut();
            let program = program.as_mut().expect("no program runs");
            assert_ne!(program.frames, 0, "the queue is not open");
            let place = program.next_frame % PLACES;
            program.next_frame = match self.0.is_new {
                true => (program.next_frame + 1) & 0xffff,
                false => (program.next_frame + 1) % PLACES,
            };
            (place, program.next_frame, program.frames, program.lengths)
        };
        assert_eq!(next, end);
        let bytes = self.entry(frames, place);
        assert_eq!(bytes[..4], [commands::SEND.1, 0, place as u8, 1]);
        let command = &bytes[4..];
        let (flags, rest) = match self.0.is_new {
            true => (u16_at(command, 2).unwrap().into(), &command[28..]),
            false => (u32_at(command, 4).unwrap(), &command[20..]),
        };
        let (header, content) = rest.split_first_chunk().unwrap();
        assert_eq!(u16_at(command, 0), Some(rest.len() as u16));
        let length = self.load(lengths + 2 * place as u64, 2);
        let expected = match self.0.is_new {
            true => rest.len(),
            false => rest.len().div_ceil(4),
        };
        assert_eq!(u16_at(&length, 0), Some(expected as u16));
        self.0.sent.borrow_mut().push(Sent {
            flags,
            rate: u32_at(command, 16).unwrap(),
            header: *header,
            content: content.into(),
        });
        if !self.0.keeps_frames.get() {
            let answer = Bytes::default().u8(1).until(40).u32(1).u32(next as u32).0;
            self.put_packets(&[(0, commands::SEND.1, place as u8, 1, answer)]);
        }
    }

    fn write_register(&self, register: usize, value: u32) {
        let window = |register| {
            let window: u32 = self.0.registers.read(register);
            assert_eq!(window >> 24, 3);
            window & 0xff_ffff
        };
        match register {
            CAUSES => self.0.causes.set(self.0.causes.get() & !value),
            RESET if value & RESET_ALL != 0 => {
                self.0.program.take();
                self.0.causes.set(0);
                for register in [CONTROL, RESET, CONFIG] {
                    self.put_register(register, 0);
                }
            }
            PART_WRITE => {
                let address = window(PART_WRITE_ADDRESS);
                self.0.parts.borrow_mut().insert(address, value);
                if address == self.place(self.moved(part::RUN)) && value == 1 {
                    self.start_program();
                }
                if address == self.place(self.moved(part::BELL)) && value == part::BELL_EXTRA {
                    self.tell(commands::EXTRA_DONE, &[0; 4]);
                }
            }
            FREE_END => {
                let has_said = match self.0.program.borrow_mut().as_mut() {
                    Some(program) => std::mem::replace(&mut program.has_said, true),
                    None => true,
                };
                if !has_said {
                    let number = if self.0.is_new { CARD } else { [0; 3] };
                    let alive = Bytes::default().u16(0xcafe).until(20).u32(ERRORS);
                    let alive = alive.until(108).u32(ERRORS).until(116).all(&number);
                    self.tell(commands::RUNS, &alive.until(144).0);
                }
            }
            QUEUE_END => match value >> 16 {
                0 => self.take_command(value as usize),
                1 => self.take_frame((value & 0xffff) as usize),
                _ => panic!("an unknown queue"),
            },
            INNER_READ_ADDRESS => self.put_register(INNER_READ, 1),
            _ => {}
        }
    }

    fn read_register(&self, register: usize) {
        let stored: u32 = self.0.registers.read(register);
        let is_off = self.0.radio_is_off.get();
        let value = match register {
            CAUSES => self.0.causes.get(),
            CONTROL => {
                let runs = u32::from(stored & CONTROL_START != 0) * CONTROL_CLOCK;
                let radio = u32::from(!is_off) * CONTROL_RADIO_ALLOWED;
                stored & !CONTROL_RADIO_ALLOWED | runs | radio
            }
            RESET => stored | RESET_BUS_IS_QUIET,
            PART_READ => {
                let address = self.0.registers.read::<u32>(PART_READ_ADDRESS) & 0xff_ffff;
                let states = [part::RECEIVE_STATE, part::RECEIVE_STATE_NEW];
                match states.map(|state| self.place(state)).contains(&address) {
                    true => part::RECEIVE_IS_IDLE,
                    false => self.0.parts.borrow().get(&address).copied().unwrap_or(0),
                }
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

impl Host for Fake {
    type Memory = Ram;

    fn now(&self) -> Duration {
        self.0.clock.get()
    }

    fn pause(&self, time: Duration) {
        assert!(time < millis(100));
        self.wait(time);
    }

    fn memory(&self, bytes: usize) -> Option<Ram> {
        let mut memories = self.0.memories.borrow_mut();
        // The address needs more than 32 bits, so that a lost half is seen.
        let bus = 0x1_0000_0000 + memories.len() as u64 * 0x100_0000;
        let ram = Ram::new(bytes, bus);
        memories.push((bytes, ram.clone()));
        Some(ram)
    }

    fn file(&self, name: &str) -> Option<&'static [u8]> {
        self.0.files.borrow().get(name).copied()
    }
}
