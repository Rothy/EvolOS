//! Rings of frames in memory that driver and card share. The card owns the
//! places from its head to its tail, the driver all others.

use crate::registers::*;
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{Broken, MAX_FRAME};

pub const COUNT: usize = 128;
const ENTRY: usize = 16;
const BUFFER: usize = 2048;
const BUFFERS: usize = 4096;
/// Size of the memory for one ring with its buffers.
pub const BYTES: usize = BUFFERS + COUNT * BUFFER;
/// Shorter frames are not allowed on the cable.
const SHORTEST: usize = 60;

/// What the cards that use these rings do not have in common.
pub struct Layout {
    /// Status bits of a damaged frame.
    pub damaged: u32,
    /// Bits that the command to send a frame needs in addition.
    pub command: u32,
    /// The first bit of the length where the card wants it a second time.
    pub total: Option<u32>,
}

pub const EXTENDED: Layout = Layout {
    damaged: 0x9700_0000,
    command: 0,
    total: None,
};

mod received {
    pub const STATUS: usize = 8;
    pub const LENGTH: usize = 12;
    pub const DONE: u32 = 1 << 0;
    pub const IS_LAST: u32 = 1 << 1;
}

mod sent {
    pub const COMMAND: usize = 8;
    pub const STATUS: usize = 12;
    pub const DONE: u32 = 1 << 0;
    pub const IS_LAST: u32 = 1 << 24;
    pub const ADD_CHECKSUM: u32 = 1 << 25;
    pub const REPORT: u32 = 1 << 27;
}

/// Tells the card where a ring is. Both kinds have the same registers.
fn announce(registers: &impl Memory, memory: &impl DeviceMemory, base: usize) {
    let bus = memory.bus();
    registers.write(base, bus as u32);
    registers.write(base + RDBAH - RDBAL, (bus >> 32) as u32);
    registers.write(base + RDLEN - RDBAL, (COUNT * ENTRY) as u32);
    registers.write(base + RDH - RDBAL, 0u32);
    registers.write(base + RDT - RDBAL, 0u32);
}

pub struct Receiving<M> {
    memory: M,
    layout: &'static Layout,
    next: usize,
    /// The start of the current frame is lost.
    is_partial: bool,
}

impl<M: DeviceMemory> Receiving<M> {
    pub fn new(memory: M, registers: &impl Memory, layout: &'static Layout) -> Self {
        let ring = Receiving {
            memory,
            layout,
            next: 0,
            is_partial: false,
        };
        (0..COUNT).for_each(|slot| ring.refill(slot));
        announce(registers, &ring.memory, RDBAL);
        ring
    }

    /// Gives the card all buffers but one, since a tail at the head means none.
    pub fn open(&self, registers: &impl Memory) {
        fence(Ordering::SeqCst);
        registers.write(RDT, (COUNT - 1) as u32);
    }

    fn refill(&self, slot: usize) {
        let entry = slot * ENTRY;
        let buffer = self.memory.bus() + (BUFFERS + slot * BUFFER) as u64;
        self.memory.write(entry, buffer);
        self.memory.write(entry + received::STATUS, 0u64);
    }

    pub fn receive(&mut self, registers: &impl Memory) -> Result<Option<Vec<u8>>, Broken> {
        for _ in 0..COUNT {
            let slot = self.next;
            let entry = slot * ENTRY;
            let status: u32 = self.memory.read(entry + received::STATUS);
            if status & received::DONE == 0 {
                break;
            }
            fence(Ordering::SeqCst);
            let length: u16 = self.memory.read(entry + received::LENGTH);
            let length = usize::from(length);
            if length > BUFFER {
                return Err(Broken);
            }
            let is_last = status & received::IS_LAST != 0;
            let is_good = is_last
                && !self.is_partial
                && status & self.layout.damaged == 0
                && (1..=MAX_FRAME).contains(&length);
            self.is_partial = !is_last;
            let frame = is_good.then(|| self.copy(slot, length));
            self.refill(slot);
            fence(Ordering::SeqCst);
            registers.write(RDT, slot as u32);
            self.next = (slot + 1) % COUNT;
            if frame.is_some() {
                return Ok(frame);
            }
        }
        Ok(None)
    }

    fn copy(&self, slot: usize, length: usize) -> Vec<u8> {
        let start = BUFFERS + slot * BUFFER;
        let mut frame = Vec::with_capacity(length.next_multiple_of(4));
        for offset in (0..length).step_by(4) {
            let word: u32 = self.memory.read(start + offset);
            frame.extend(word.to_le_bytes());
        }
        frame.truncate(length);
        frame
    }
}

pub struct Sending<M> {
    memory: M,
    layout: &'static Layout,
    next: usize,
    /// The first frame that the card has not reported as sent.
    waiting: usize,
}

impl<M: DeviceMemory> Sending<M> {
    pub fn new(memory: M, registers: &impl Memory, layout: &'static Layout) -> Self {
        for slot in 0..COUNT {
            memory.write(slot * ENTRY + sent::STATUS, sent::DONE);
        }
        announce(registers, &memory, TDBAL);
        Sending {
            memory,
            layout,
            next: 0,
            waiting: 0,
        }
    }

    /// The place of the frame that the card should send next, if any.
    pub fn waiting(&mut self) -> Option<usize> {
        while self.waiting != self.next && self.is_free(self.waiting) {
            self.waiting = (self.waiting + 1) % COUNT;
        }
        (self.waiting != self.next).then_some(self.waiting)
    }

    fn is_free(&self, slot: usize) -> bool {
        let status: u32 = self.memory.read(slot * ENTRY + sent::STATUS);
        status & sent::DONE != 0
    }

    /// Returns false if the ring is full, and the frame is lost.
    pub fn send(&mut self, registers: &impl Memory, frame: &[u8]) -> bool {
        let slot = self.next;
        let next = (slot + 1) % COUNT;
        // A tail that reaches the head would mean an empty ring.
        if frame.len() > MAX_FRAME || !self.is_free(slot) || !self.is_free(next) {
            return false;
        }
        let start = BUFFERS + slot * BUFFER;
        let length = frame.len().max(SHORTEST);
        for offset in (0..length).step_by(4) {
            let mut word = [0; 4];
            let part = frame.get(offset..).unwrap_or_default();
            let size = part.len().min(4);
            word[..size].copy_from_slice(&part[..size]);
            self.memory.write(start + offset, u32::from_le_bytes(word));
        }
        let entry = slot * ENTRY;
        let command = sent::IS_LAST | sent::ADD_CHECKSUM | sent::REPORT | self.layout.command;
        let total = self.layout.total.map_or(0, |bit| (length as u32) << bit);
        self.memory.write(entry, self.memory.bus() + start as u64);
        self.memory.write(entry + sent::STATUS, total);
        self.memory
            .write(entry + sent::COMMAND, command | length as u32);
        fence(Ordering::SeqCst);
        registers.write(TDT, next as u32);
        self.next = next;
        true
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_cell::fake::Ram;

    const BUS: u64 = 0x7_1000_0000;

    /// The other side of the rings.
    pub struct Device {
        pub registers: Ram,
        pub memory: Ram,
    }

    impl Device {
        fn new() -> Device {
            Device {
                registers: Ram::new(0x6000, 0),
                memory: Ram::new(BYTES, BUS),
            }
        }

        /// Writes one buffer, as far as the driver allows.
        pub fn deliver(&self, data: &[u8], status: u32, length: usize) -> bool {
            let head = self.registers.read::<u32>(RDH) as usize;
            if head == self.registers.read::<u32>(RDT) as usize {
                return false;
            }
            let entry = head * ENTRY;
            let buffer = (self.memory.read::<u64>(entry) - self.memory.bus()) as usize;
            for (index, byte) in data.iter().enumerate() {
                self.memory.write(buffer + index, *byte);
            }
            self.memory.write(entry + received::LENGTH, length as u16);
            self.memory.write(entry + received::STATUS, status);
            self.registers.write(RDH, ((head + 1) % COUNT) as u32);
            true
        }

        pub fn deliver_frame(&self, data: &[u8]) -> bool {
            self.deliver(data, received::DONE | received::IS_LAST, data.len())
        }

        /// Takes the next frame that the driver sent.
        pub fn take(&self) -> Option<Vec<u8>> {
            let head = self.registers.read::<u32>(TDH) as usize;
            if head == self.registers.read::<u32>(TDT) as usize {
                return None;
            }
            let entry = head * ENTRY;
            let buffer = (self.memory.read::<u64>(entry) - self.memory.bus()) as usize;
            let command: u32 = self.memory.read(entry + sent::COMMAND);
            assert_eq!(command & 0xFFFF_0000, 0x0B00_0000);
            let length = (command & 0xFFFF) as usize;
            let frame = (buffer..buffer + length).map(|place| self.memory.read(place));
            let frame = frame.collect();
            self.memory.write(entry + sent::STATUS, sent::DONE);
            self.registers.write(TDH, ((head + 1) % COUNT) as u32);
            Some(frame)
        }
    }

    fn receiving() -> (Device, Receiving<Ram>) {
        let device = Device::new();
        let ring = Receiving::new(device.memory.clone(), &device.registers, &EXTENDED);
        assert!(!device.deliver_frame(&[1]));
        ring.open(&device.registers);
        (device, ring)
    }

    fn sending() -> (Device, Sending<Ram>) {
        let device = Device::new();
        let ring = Sending::new(device.memory.clone(), &device.registers, &EXTENDED);
        (device, ring)
    }

    #[test]
    fn card_learns_where_the_rings_are() {
        let (device, _ring) = receiving();
        let read = |register| device.registers.read::<u32>(register);
        assert_eq!([read(RDBAL), read(RDBAH)], [0x1000_0000, 7]);
        assert_eq!([read(RDLEN), read(RDH), read(RDT)], [2048, 0, 127]);
        let (device, _ring) = sending();
        let read = |register| device.registers.read::<u32>(register);
        assert_eq!([read(TDBAL), read(TDBAH)], [0x1000_0000, 7]);
        assert_eq!([read(TDLEN), read(TDH), read(TDT)], [2048, 0, 0]);
    }

    #[test]
    fn frames_arrive_in_order_for_many_rounds() {
        let (device, mut ring) = receiving();
        for round in 0..1000usize {
            let frame: Vec<u8> = (0..60 + round).map(|index| (index + round) as u8).collect();
            assert!(device.deliver_frame(&frame));
            assert_eq!(ring.receive(&device.registers), Ok(Some(frame)));
            assert_eq!(ring.receive(&device.registers), Ok(None));
        }
    }

    #[test]
    fn a_full_ring_loses_nothing_that_was_accepted() {
        let (device, mut ring) = receiving();
        let accepted = (0..200u8).take_while(|number| device.deliver_frame(&[*number; 60]));
        assert_eq!(accepted.count(), COUNT - 1);
        for number in 0..COUNT as u8 - 1 {
            let frame = ring.receive(&device.registers).unwrap().unwrap();
            assert_eq!(frame, [number; 60]);
        }
        assert_eq!(ring.receive(&device.registers), Ok(None));
        assert!(device.deliver_frame(&[7; 60]));
    }

    #[test]
    fn damaged_frames_are_dropped() {
        let (device, mut ring) = receiving();
        let good = received::DONE | received::IS_LAST;
        for error in [24, 25, 26, 28, 31] {
            device.deliver(&[1; 60], good | 1 << error, 60);
        }
        device.deliver(&[1; 60], good, 0);
        device.deliver(&[1; 60], good, MAX_FRAME + 1);
        device.deliver_frame(&[2; 60]);
        assert_eq!(ring.receive(&device.registers), Ok(Some(vec![2; 60])));
    }

    #[test]
    fn frames_in_several_parts_are_dropped_as_a_whole() {
        let (device, mut ring) = receiving();
        device.deliver(&[1; 60], received::DONE, BUFFER);
        assert_eq!(ring.receive(&device.registers), Ok(None));
        device.deliver(&[1; 60], received::DONE, BUFFER);
        device.deliver_frame(&[1; 60]);
        device.deliver_frame(&[2; 60]);
        assert_eq!(ring.receive(&device.registers), Ok(Some(vec![2; 60])));
    }

    #[test]
    fn only_damaged_frames_do_not_keep_the_driver_busy() {
        let (device, mut ring) = receiving();
        while device.deliver(&[1; 60], received::DONE | received::IS_LAST | 1 << 24, 60) {}
        assert_eq!(ring.receive(&device.registers), Ok(None));
    }

    #[test]
    fn a_length_beyond_the_buffer_is_refused() {
        let (device, mut ring) = receiving();
        device.deliver(&[1; 60], received::DONE | received::IS_LAST, BUFFER + 1);
        assert_eq!(ring.receive(&device.registers), Err(Broken));
    }

    #[test]
    fn sent_frames_reach_the_card() {
        let (device, mut ring) = sending();
        for length in [60, 61, 1000, MAX_FRAME].repeat(100) {
            let frame: Vec<u8> = (0..length).map(|index| index as u8).collect();
            assert!(ring.send(&device.registers, &frame));
            assert_eq!(device.take(), Some(frame));
            assert_eq!(device.take(), None);
        }
    }

    #[test]
    fn short_frames_are_filled_with_zeros() {
        let (device, mut ring) = sending();
        // What an earlier frame left in the buffers.
        for _ in 0..COUNT {
            assert!(ring.send(&device.registers, &[0xFF; 100]));
            device.take();
        }
        assert!(ring.send(&device.registers, &[5; 14]));
        let mut expected = vec![5; 14];
        expected.resize(SHORTEST, 0);
        assert_eq!(device.take(), Some(expected));
    }

    #[test]
    fn frames_that_do_not_fit_are_refused() {
        let (device, mut ring) = sending();
        assert!(!ring.send(&device.registers, &[0; MAX_FRAME + 1]));
        let mut accepted = 0;
        while ring.send(&device.registers, &[accepted; 60]) {
            accepted += 1;
        }
        assert_eq!(usize::from(accepted), COUNT - 1);
        for number in 0..accepted {
            assert_eq!(device.take(), Some(vec![number; 60]));
        }
        assert_eq!(device.take(), None);
        assert!(ring.send(&device.registers, &[1; 60]));
    }
}
