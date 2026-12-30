//! Starts the controller, asks the codecs and lets one stream play in a circle.

use crate::registers::*;
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};

const PAGE: usize = 4096;
/// Pages of memory that the controller needs, in one piece.
pub const PAGES: usize = 1 + SOUND_PAGES;
const SOUND_PAGES: usize = 8;
/// Two sides with 16 bits each.
pub const FRAME: usize = 4;
/// Frames that the device plays again and again.
pub const CIRCLE: usize = SOUND_PAGES * PAGE / FRAME;

const COMMANDS: usize = 0;
const LIST: usize = 0x400;
const ANSWERS: usize = 0x800;
const SOUND: usize = PAGE;
/// The device wants at least two parts.
const PARTS: usize = 4;
/// What the codecs listen to. Zero means nothing.
pub const NUMBER: u8 = 1;

const PAUSE: Duration = Duration::from_millis(1);
/// Most answers come before the first pause would end.
const QUICK_LOOKS: usize = 2000;
const LOOKS: usize = 100;
const MOST_CODECS: u8 = 15;

/// Continues the sentence "The sound ...".
pub type Problem = &'static str;

/// Asks a node of a codec. There is no answer if the codec is gone.
pub trait Talk {
    fn ask(&mut self, codec: u8, node: u8, verb: u16, data: u8) -> Option<u32>;
    fn ask_long(&mut self, codec: u8, node: u8, verb: u8, data: u16) -> Option<u32>;
}

/// `P` waits.
pub struct Controller<R, M, P> {
    registers: R,
    memory: M,
    pause: P,
    /// Of each ring.
    entries: u16,
    sent: u16,
    read: u16,
    stream: usize,
    codecs: u16,
}

impl<R: Memory, M: DeviceMemory, P: FnMut(Duration)> Controller<R, M, P> {
    /// `bytes` is the size of the registers. The memory has to be zero.
    pub fn start(registers: R, bytes: usize, memory: M, pause: P) -> Result<Self, Problem> {
        if bytes < STREAMS + STREAM {
            return Err("has too few registers");
        }
        let streams: u16 = registers.read(GCAP);
        if streams == u16::MAX {
            return Err("does not answer");
        }
        if registers.read::<u8>(VMAJ) != 1 {
            return Err("follows a version that EvolOS does not know");
        }
        let [inputs, outputs] = [8, 12].map(|shift| usize::from(streams >> shift & 0xF));
        let others = usize::from(streams >> 3 & 0x1F);
        let count = inputs + outputs + others;
        if outputs == 0 || bytes < STREAMS + count * STREAM {
            return Err("has no output");
        }
        let mut controller = Controller {
            registers,
            memory,
            pause,
            entries: 0,
            sent: 0,
            read: 0,
            stream: STREAMS + inputs * STREAM,
            codecs: 0,
        };
        controller.reset(count)?;
        controller.start_rings()?;
        Ok(controller)
    }

    fn reset(&mut self, streams: usize) -> Result<(), Problem> {
        self.registers.write(INTCTL, 0u32);
        for stream in 0..streams {
            let control = STREAMS + stream * STREAM + stream::CONTROL;
            self.registers.write(control, 0u8);
        }
        for ring in [CORBCTL, RIRBCTL] {
            self.registers.write(ring, 0u8);
        }
        for half in [DPIBLBASE, DPIBUBASE] {
            self.registers.write(half, 0u32);
        }
        for runs in [0, gctl::RUNS] {
            let control: u32 = self.registers.read(GCTL);
            self.registers.write(GCTL, control & !gctl::RUNS | runs);
            let is_done = |registers: &R| registers.read::<u32>(GCTL) & gctl::RUNS == runs;
            if !self.wait_until(is_done) {
                return Err("does not start again");
            }
            // The codecs need about half of it to say that they are there.
            (self.pause)(PAUSE);
        }
        self.registers.write(WAKEEN, 0u16);
        self.registers.write(INTCTL, 0u32);
        self.codecs = self.registers.read(STATESTS);
        Ok(())
    }

    fn start_rings(&mut self) -> Result<(), Problem> {
        // Both can have different sizes, but the smaller one is enough for both.
        let sizes = [CORBSIZE, RIRBSIZE].map(|ring| self.registers.read::<u8>(ring) >> 4);
        let both = sizes[0] & sizes[1];
        let sizes = [(1 << 2, 2u8, 256), (1 << 1, 1, 16), (1, 0, 2)];
        let size = sizes.iter().find(|(can, _, _)| both & can != 0);
        let &(_, code, entries) = size.unwrap_or(&sizes[0]);
        self.entries = entries;

        let bus = self.memory.bus();
        for (low, place) in [(CORBLBASE, COMMANDS), (RIRBLBASE, ANSWERS)] {
            let address = bus + place as u64;
            self.registers.write(low, address as u32);
            self.registers.write(low + 4, (address >> 32) as u32);
        }
        for ring in [CORBSIZE, RIRBSIZE] {
            self.registers.write(ring, code);
        }
        self.registers.write(CORBWP, 0u16);
        self.registers.write(CORBRP, ring::RESET);
        // Some devices show the bit only after a moment, some never.
        let shows = |registers: &R| registers.read::<u16>(CORBRP) & ring::RESET != 0;
        self.wait_a_little(shows);
        self.registers.write(CORBRP, 0u16);
        let is_reset = |registers: &R| registers.read::<u16>(CORBRP) & ring::RESET == 0;
        if !self.wait_until(is_reset) {
            return Err("does not take commands");
        }
        self.registers.write(RIRBWP, ring::RESET);
        self.registers.write(RINTCNT, 1u16);
        self.registers.write(RIRBSTS, ring::CLEAR);
        // Nothing interrupts, but some devices note answers only with this.
        self.registers
            .write(RIRBCTL, ring::RUN | ring::NOTES_ANSWERS);
        self.registers.write(CORBCTL, ring::RUN);
        Ok(())
    }

    fn wait_a_little(&self, is_done: impl Fn(&R) -> bool) -> bool {
        (0..QUICK_LOOKS).any(|_| is_done(&self.registers))
    }

    fn wait_until(&mut self, is_done: impl Fn(&R) -> bool) -> bool {
        if self.wait_a_little(&is_done) {
            return true;
        }
        (0..LOOKS).any(|_| {
            (self.pause)(PAUSE);
            is_done(&self.registers)
        })
    }

    pub fn pause(&mut self, time: Duration) {
        (self.pause)(time);
    }

    /// The addresses of the codecs that are there.
    pub fn codecs(&self) -> impl Iterator<Item = u8> + use<R, M, P> {
        let there = self.codecs;
        (0..MOST_CODECS).filter(move |codec| there >> codec & 1 != 0)
    }

    /// One command at a time, so the answer belongs to it.
    fn send(&mut self, codec: u8, node: u8, command: u32) -> Option<u32> {
        // An answer that came too late belongs to nobody.
        self.read = self.answered();
        self.sent = (self.sent + 1) % self.entries;
        let command = u32::from(codec) << 28 | u32::from(node) << 20 | command;
        let place = COMMANDS + usize::from(self.sent) * 4;
        self.memory.write(place, command);
        self.memory.flush(place, 4);
        self.registers.write(CORBWP, self.sent);
        for _ in 0..4 {
            let read = self.read;
            let has_more = |registers: &R| registers.read::<u16>(RIRBWP) & 0xFF != read;
            if !self.wait_until(has_more) {
                return None;
            }
            self.read = (self.read + 1) % self.entries;
            let place = ANSWERS + usize::from(self.read) * 8;
            self.memory.flush(place, 8);
            let [answer, about] = [0, 4].map(|half| self.memory.read::<u32>(place + half));
            self.registers.write(RIRBSTS, ring::CLEAR);
            const UNASKED: u32 = 1 << 4;
            if about & UNASKED == 0 && about & 0xF == u32::from(codec) {
                return Some(answer);
            }
        }
        None
    }

    fn answered(&self) -> u16 {
        self.registers.read::<u16>(RIRBWP) & 0xFF
    }

    /// Prepares the stream. It is silent until something is written.
    pub fn prepare(&mut self) -> Result<(), Problem> {
        self.stop();
        let control = self.stream + stream::CONTROL;
        for reset in [stream::RESET, 0] {
            self.registers.write(control, reset);
            let is_done = |registers: &R| registers.read::<u8>(control) & stream::RESET == reset;
            if !self.wait_until(is_done) {
                return Err("does not prepare its output");
            }
        }
        self.registers
            .write(self.stream + stream::STATUS, stream::CLEAR);
        self.write(0, CIRCLE, |_| 0);
        let bus = self.memory.bus();
        let bytes = CIRCLE * FRAME;
        for part in 0..PARTS {
            let entry = LIST + part * 16;
            let address = bus + (SOUND + part * bytes / PARTS) as u64;
            self.memory.write(entry, address as u32);
            self.memory.write(entry + 4, (address >> 32) as u32);
            self.memory.write(entry + 8, (bytes / PARTS) as u32);
            self.memory.write(entry + 12, 0u32);
        }
        self.memory.flush(LIST, PARTS * 16);
        let list = bus + LIST as u64;
        for (register, value) in [
            (stream::BYTES, bytes as u32),
            (stream::LIST_LOW, list as u32),
            (stream::LIST_HIGH, (list >> 32) as u32),
        ] {
            self.registers.write(self.stream + register, value);
        }
        self.registers
            .write(self.stream + stream::LAST, PARTS as u16 - 1);
        self.registers.write(self.stream + stream::FORMAT, FORMAT);
        self.registers
            .write(self.stream + stream::NUMBER, NUMBER << 4);
        Ok(())
    }

    pub fn run(&mut self) {
        self.registers
            .write(self.stream + stream::CONTROL, stream::RUN);
    }

    /// The device reads nothing more after this.
    pub fn stop(&mut self) {
        let control = self.stream + stream::CONTROL;
        self.registers.write(control, 0u8);
        self.wait_until(|registers| registers.read::<u8>(control) & stream::RUN == 0);
    }

    /// The frame that the device reads next.
    pub fn position(&self) -> usize {
        let bytes: u32 = self.registers.read(self.stream + stream::POSITION);
        bytes as usize / FRAME % CIRCLE
    }

    /// Writes frames from `start` on, at most the whole circle. Both sides of a
    /// frame are one number, the left one in its lower half.
    pub fn write(&self, start: usize, count: usize, sides: impl Fn(usize) -> u32) {
        let start = start % CIRCLE;
        let first = count.min(CIRCLE - start);
        for (place, skipped, count) in [(start, 0, first), (0, first, count - first)] {
            for frame in 0..count {
                let place = SOUND + (place + frame) * FRAME;
                self.memory.write(place, sides(skipped + frame));
            }
            self.memory.flush(SOUND + place * FRAME, count * FRAME);
        }
    }
}

impl<R: Memory, M: DeviceMemory, P: FnMut(Duration)> Talk for Controller<R, M, P> {
    fn ask(&mut self, codec: u8, node: u8, verb: u16, data: u8) -> Option<u32> {
        self.send(codec, node, u32::from(verb) << 8 | u32::from(data))
    }

    fn ask_long(&mut self, codec: u8, node: u8, verb: u8, data: u16) -> Option<u32> {
        self.send(codec, node, u32::from(verb) << 16 | u32::from(data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Device;

    #[test]
    fn a_device_that_is_not_there_or_cannot_play_is_refused() {
        for (streams, version, problem) in [
            (u16::MAX, 0xFF, "does not answer"),
            (0x2101, 2, "follows a version that EvolOS does not know"),
            (0x0101, 1, "has no output"),
            (0xFF01, 1, "has no output"),
        ] {
            let device = Device::new();
            device.borrow().registers.write(GCAP, streams);
            device.borrow().registers.write(VMAJ, version as u8);
            assert_eq!(Device::start(&device).err(), Some(problem));
        }
    }

    #[test]
    fn codecs_answer_one_command_after_the_other() {
        let device = Device::new();
        let mut controller = Device::start(&device).unwrap();
        assert!(controller.codecs().eq([0]));
        // More than the ring has places.
        for _ in 0..600 {
            let maker = controller.ask(0, 0, verb::PARAMETER, parameter::MAKER);
            assert_eq!(maker, Some(0x10EC_0255));
        }
        device.borrow_mut().is_deaf = true;
        assert_eq!(controller.ask(0, 0, verb::PARAMETER, 0), None);
        // The answer that comes too late is not taken for the next one.
        device.borrow_mut().is_deaf = false;
        controller.pause(PAUSE);
        let nodes = controller.ask(0, 0, verb::PARAMETER, parameter::NODES);
        assert_eq!(nodes, Some(1 << 16 | 1));
    }

    #[test]
    fn the_device_gets_the_whole_circle() {
        let device = Device::new();
        let mut controller = Device::start(&device).unwrap();
        controller.prepare().unwrap();
        controller.write(CIRCLE - 2, 4, |frame| frame as u32 + 7);
        controller.run();
        let mut device = device.borrow_mut();
        let read = |register| device.registers.read::<u16>(crate::fake::STREAM + register);
        assert_eq!([read(stream::LAST), read(stream::FORMAT)], [3, FORMAT]);
        assert_eq!(read(stream::NUMBER) & 0xFF, 0x10);
        let heard = device.play(CIRCLE);
        assert_eq!([heard[0], heard[1], heard[2]], [9, 10, 0]);
        assert_eq!(heard[CIRCLE - 2..], [7, 8]);
    }
}
