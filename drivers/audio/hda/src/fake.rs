//! A device for tests: a controller, and a codec that is wired like those of
//! many PCs. It works while the driver pauses.

use crate::controller::{Controller, FRAME, PAGES};
use crate::registers::*;
use alloc::{rc::Rc, vec::Vec};
use core::{cell::RefCell, time::Duration};
use evolos_cell::{Memory, fake::Ram};

const BYTES: usize = 0x200;
const BUS: u64 = 0x12_3456_7000;
/// The first output comes after one input.
pub const STREAM: usize = STREAMS + super::registers::STREAM;

pub const CONVERTER: u8 = 2;
pub const DIGITAL_CONVERTER: u8 = 3;
pub const MIXER: u8 = 4;
pub const LOOP: u8 = 5;
pub const SPEAKERS: u8 = 6;
pub const HEADPHONES: u8 = 7;
pub const MICROPHONE: u8 = 8;
pub const DIGITAL: u8 = 9;

type Pause = alloc::boxed::Box<dyn FnMut(Duration)>;
pub type FakeController = Controller<Ram, Ram, Pause>;

pub struct Device {
    pub registers: Ram,
    pub memory: Ram,
    read: u16,
    written: u16,
    /// Every change that a codec was asked for: the node and the rest.
    pub changes: Vec<(u8, u32)>,
    pub is_plugged: bool,
    /// The codec no longer answers.
    pub is_deaf: bool,
}

impl Device {
    pub fn new() -> Rc<RefCell<Device>> {
        let registers = Ram::new(BYTES, 0);
        // One input and two outputs.
        registers.write(GCAP, 2u16 << 12 | 1 << 8 | 1);
        registers.write(VMAJ, 1u8);
        registers.write(CORBSIZE, 0x40u8);
        registers.write(RIRBSIZE, 0x40u8);
        Rc::new(RefCell::new(Device {
            registers,
            memory: Ram::new(PAGES * 4096, BUS),
            read: 0,
            written: 0,
            changes: Vec::new(),
            is_plugged: false,
            is_deaf: false,
        }))
    }

    pub fn start(device: &Rc<RefCell<Device>>) -> Result<FakeController, &'static str> {
        let (registers, memory) = {
            let device = device.borrow();
            (device.registers.clone(), device.memory.clone())
        };
        let device = device.clone();
        let pause: Pause = alloc::boxed::Box::new(move |_| device.borrow_mut().work());
        Controller::start(registers, BYTES, memory, pause)
    }

    fn work(&mut self) {
        let runs = self.registers.read::<u32>(GCTL) & gctl::RUNS != 0;
        self.registers.write(STATESTS, u16::from(runs));
        if !runs {
            return;
        }
        if self.registers.read::<u16>(RIRBWP) & ring::RESET != 0 {
            self.written = 0;
            self.registers.write(RIRBWP, 0u16);
        }
        let is_on = |ring| self.registers.read::<u8>(ring) & ring::RUN != 0;
        if !is_on(CORBCTL) || !is_on(RIRBCTL) || self.is_deaf {
            return;
        }
        while self.read != self.registers.read::<u16>(CORBWP) {
            self.read = (self.read + 1) % 256;
            let place = self.offset(CORBLBASE) + usize::from(self.read) * 4;
            let command: u32 = self.memory.read(place);
            let answer = self.answer(command);
            self.written = (self.written + 1) % 256;
            let place = self.offset(RIRBLBASE) + usize::from(self.written) * 8;
            self.memory.write(place, answer);
            self.memory.write(place + 4, command >> 28);
            self.registers.write(RIRBWP, self.written);
        }
    }

    fn offset(&self, base: usize) -> usize {
        let [low, high] = [0, 4].map(|half| self.registers.read::<u32>(base + half));
        ((u64::from(high) << 32 | u64::from(low)) - BUS) as usize
    }

    fn answer(&mut self, command: u32) -> u32 {
        assert_eq!(command >> 28, 0, "there is only one codec");
        let node = (command >> 20) as u8;
        let verb = (command >> 8 & 0xFFF) as u16;
        let data = command as u8;
        match verb {
            verb::PARAMETER => parameter(node, data),
            verb::CONNECTIONS => inputs(node).1,
            verb::PLACE => match node {
                SPEAKERS => 0x9017_0110,
                HEADPHONES => 0x0321_1020,
                MICROPHONE => 0x03A1_1030,
                DIGITAL => 0x4045_0040,
                _ => 0,
            },
            verb::SENSE => u32::from(self.is_plugged) << 31,
            verb::AMPLIFIER_SWITCH => 1,
            _ => {
                self.changes.push((node, command & 0xF_FFFF));
                0
            }
        }
    }

    /// The device plays so many frames, and returns them.
    pub fn play(&mut self, frames: usize) -> Vec<u32> {
        assert_eq!(self.registers.read::<u8>(STREAM), stream::RUN);
        let list = self.offset(STREAM + stream::LIST_LOW);
        let sound = self.memory.read::<u32>(list) as usize - BUS as u32 as usize;
        let bytes = self.registers.read::<u32>(STREAM + stream::BYTES) as usize;
        let place = STREAM + stream::POSITION;
        let read = (0..frames).map(|_| {
            let position = self.registers.read::<u32>(place) as usize;
            let next = (position + FRAME) % bytes;
            self.registers.write(place, next as u32);
            self.memory.read(sound + position)
        });
        read.collect()
    }
}

/// How many inputs, and the list of them.
fn inputs(node: u8) -> (u32, u32) {
    let list: &[u8] = match node {
        MIXER => &[LOOP, CONVERTER],
        LOOP => &[MICROPHONE],
        SPEAKERS => &[MIXER],
        HEADPHONES => &[LOOP, MIXER],
        DIGITAL => &[DIGITAL_CONVERTER],
        _ => &[],
    };
    let mut bytes = [0; 4];
    bytes[..list.len()].copy_from_slice(list);
    (list.len() as u32, u32::from_le_bytes(bytes))
}

fn parameter(node: u8, which: u8) -> u32 {
    const PIN: u32 = 4 << 20;
    match (node, which) {
        (0, parameter::MAKER) => 0x10EC_0255,
        (0, parameter::NODES) => 1 << 16 | 1,
        (1, parameter::NODES) => 2 << 16 | 8,
        (1, parameter::GROUP) => 1,
        // 0 dB is step 0x57 of 0x57. Not every part can be silent.
        (1, parameter::OUTPUT_VOLUME) => 0x0002_5757,
        (1, parameter::INPUT_VOLUME) => volume::CAN_MUTE,
        (_, parameter::CONNECTIONS) => inputs(node).0,
        (_, parameter::WIDGET) => match node {
            CONVERTER => widget::HAS_OUTPUT_VOLUME | widget::HAS_POWER,
            DIGITAL_CONVERTER => widget::IS_DIGITAL,
            MIXER | LOOP => 2 << 20 | widget::HAS_CONNECTIONS | widget::HAS_INPUT_VOLUME,
            MICROPHONE => PIN,
            DIGITAL => PIN | widget::HAS_CONNECTIONS | widget::IS_DIGITAL,
            _ => PIN | widget::HAS_CONNECTIONS,
        },
        (SPEAKERS, parameter::PIN) => pin::IS_OUTPUT | pin::HAS_AMPLIFIER_SWITCH,
        (HEADPHONES, parameter::PIN) => pin::IS_OUTPUT | pin::DRIVES_HEADPHONES | pin::FEELS_PLUG,
        (DIGITAL, parameter::PIN) => pin::IS_OUTPUT,
        _ => 0,
    }
}
