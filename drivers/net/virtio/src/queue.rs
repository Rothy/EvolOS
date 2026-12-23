//! A ring of buffers that goes in one direction. Buffer and descriptor of the
//! same number always belong together.

use crate::DeviceMemory;
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use evolos_protocol::MAX_FRAME;

pub const MOST_BUFFERS: u16 = 64;

/// Before every frame. All zero means that the driver asks for nothing special.
const HEADER: usize = 12;
const BUFFER: usize = 2048;
const FIRST_BUFFER: usize = 4096;
/// Bytes of a queue with the most buffers.
pub const BYTES: usize = FIRST_BUFFER + MOST_BUFFERS as usize * BUFFER;

pub const DESCRIPTORS: usize = 0;
pub const AVAILABLE: usize = 1024;
pub const USED: usize = 2048;

const DESCRIPTOR: usize = 16;
const DEVICE_WRITES: u16 = 2;
/// The driver looks by itself, so it wants no interrupts.
const NO_INTERRUPT: u16 = 1;
const NO_NOTIFY: u16 = 1;
const INDEX: usize = 2;
const RING: usize = 4;

/// The device broke the rules, so nothing it says can be trusted.
#[derive(Debug, PartialEq, Eq)]
pub struct Broken;

pub struct Queue<M> {
    memory: M,
    size: u16,
    /// Buffers that the device holds.
    lent: Vec<bool>,
    offered: u16,
    taken: u16,
}

impl<M: DeviceMemory> Queue<M> {
    /// Takes over zeroed memory. The size is a power of two.
    fn new(memory: M, size: u16, flags: u16) -> Queue<M> {
        assert!(size.is_power_of_two() && size <= MOST_BUFFERS);
        for number in 0..usize::from(size) {
            let descriptor = DESCRIPTORS + number * DESCRIPTOR;
            let bus = memory.bus() + buffer(number) as u64;
            memory.write(descriptor, bus);
            memory.write(descriptor + 8, BUFFER as u32);
            memory.write(descriptor + 12, flags);
        }
        memory.write(AVAILABLE, NO_INTERRUPT);
        Queue {
            memory,
            size,
            lent: alloc::vec![false; size.into()],
            offered: 0,
            taken: 0,
        }
    }

    /// A queue that offers all its buffers to the device.
    pub fn receiving(memory: M, size: u16) -> Queue<M> {
        let mut queue = Queue::new(memory, size, DEVICE_WRITES);
        (0..size).for_each(|number| queue.offer(number));
        queue
    }

    pub fn sending(memory: M, size: u16) -> Queue<M> {
        Queue::new(memory, size, 0)
    }

    pub fn bus(&self) -> u64 {
        self.memory.bus()
    }

    fn offer(&mut self, number: u16) {
        self.lent[usize::from(number)] = true;
        let place = usize::from(self.offered % self.size);
        self.memory.write(AVAILABLE + RING + 2 * place, number);
        self.offered = self.offered.wrapping_add(1);
        // The device may only see the new index after everything else.
        fence(Ordering::SeqCst);
        self.memory.write(AVAILABLE + INDEX, self.offered);
    }

    /// Takes the next buffer back, with the number of bytes in it.
    fn take(&mut self) -> Result<Option<(u16, usize)>, Broken> {
        if self.memory.read::<u16>(USED + INDEX) == self.taken {
            return Ok(None);
        }
        fence(Ordering::SeqCst);
        let place = USED + RING + 8 * usize::from(self.taken % self.size);
        let number: u32 = self.memory.read(place);
        let bytes: u32 = self.memory.read(place + 4);
        self.taken = self.taken.wrapping_add(1);
        match self.lent.get_mut(number as usize) {
            Some(lent) if *lent => *lent = false,
            _ => return Err(Broken),
        }
        Ok(Some((number as u16, bytes as usize)))
    }

    /// The next frame that arrived.
    pub fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        let Some((number, bytes)) = self.take()? else {
            return Ok(None);
        };
        if !(HEADER..=HEADER + MAX_FRAME).contains(&bytes) {
            return Err(Broken);
        }
        let start = buffer(number.into()) + HEADER;
        let length = bytes - HEADER;
        let mut frame = Vec::with_capacity(length.next_multiple_of(4));
        for offset in (0..length).step_by(4) {
            frame.extend(self.memory.read::<u32>(start + offset).to_le_bytes());
        }
        frame.truncate(length);
        self.offer(number);
        Ok(Some(frame))
    }

    /// Returns false if the device still holds all buffers.
    pub fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        while self.take()?.is_some() {}
        let Some(number) = self.lent.iter().position(|lent| !lent) else {
            return Ok(false);
        };
        let start = buffer(number) + HEADER;
        for (index, part) in frame[..frame.len().min(MAX_FRAME)].chunks(4).enumerate() {
            let mut word = [0; 4];
            word[..part.len()].copy_from_slice(part);
            let word = u32::from_le_bytes(word);
            self.memory.write(start + 4 * index, word);
        }
        let length = (HEADER + frame.len().min(MAX_FRAME)) as u32;
        self.memory
            .write(DESCRIPTORS + number * DESCRIPTOR + 8, length);
        self.offer(number as u16);
        Ok(true)
    }

    /// Whether the device wants to hear about new buffers.
    pub fn should_notify(&self) -> bool {
        fence(Ordering::SeqCst);
        self.memory.read::<u16>(USED) & NO_NOTIFY == 0
    }
}

fn buffer(number: usize) -> usize {
    FIRST_BUFFER + number * BUFFER
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{Memory, fake::Ram};

    const BUS: u64 = 0x1_2340_0000;

    /// The other side of a queue, written after the same specification.
    pub struct Device {
        pub memory: Ram,
        pub size: u16,
        seen: u16,
        used: u16,
    }

    impl Device {
        pub fn new(memory: Ram, size: u16) -> Device {
            Device {
                memory,
                size,
                seen: 0,
                used: 0,
            }
        }

        fn next(&mut self) -> Option<(u16, usize, u32, u16)> {
            if self.memory.read::<u16>(AVAILABLE + 2) == self.seen {
                return None;
            }
            let place = AVAILABLE + 4 + 2 * usize::from(self.seen % self.size);
            self.seen = self.seen.wrapping_add(1);
            let number: u16 = self.memory.read(place);
            let descriptor = 16 * usize::from(number);
            let address: u64 = self.memory.read(descriptor);
            let offset = (address - self.memory.bus()) as usize;
            let length = self.memory.read(descriptor + 8);
            Some((number, offset, length, self.memory.read(descriptor + 12)))
        }

        pub fn finish(&mut self, number: u32, bytes: u32) {
            let place = USED + 4 + 8 * usize::from(self.used % self.size);
            self.memory.write(place, number);
            self.memory.write(place + 4, bytes);
            self.used = self.used.wrapping_add(1);
            self.memory.write(USED + 2, self.used);
        }

        pub fn deliver(&mut self, frame: &[u8]) -> bool {
            let Some((number, offset, length, flags)) = self.next() else {
                return false;
            };
            assert_eq!(flags, 2);
            assert!(length >= 1526);
            for (index, byte) in frame.iter().enumerate() {
                self.memory.write(offset + 12 + index, *byte);
            }
            self.finish(number.into(), 12 + frame.len() as u32);
            true
        }

        pub fn collect(&mut self) -> Option<Vec<u8>> {
            let (number, offset, length, flags) = self.next()?;
            assert_eq!(flags, 0);
            for index in 0..12 {
                assert_eq!(self.memory.read::<u8>(offset + index), 0);
            }
            let frame = (12..length as usize)
                .map(|index| self.memory.read(offset + index))
                .collect();
            self.finish(number.into(), 0);
            Some(frame)
        }
    }

    fn frame(length: usize, seed: usize) -> Vec<u8> {
        (0..length).map(|index| (index * 7 + seed) as u8).collect()
    }

    #[test]
    fn frames_arrive_in_order_for_a_long_time() {
        let memory = Ram::new(BYTES, BUS);
        let mut queue = Queue::receiving(memory.clone(), 8);
        let mut device = Device::new(memory, 8);
        for round in 0..10_000 {
            for index in 0..5 {
                assert!(device.deliver(&frame(14 + (round * 13 + index) % 1501, round + index)));
            }
            for index in 0..5 {
                let expected = frame(14 + (round * 13 + index) % 1501, round + index);
                assert_eq!(queue.receive(), Ok(Some(expected)));
            }
            assert_eq!(queue.receive(), Ok(None));
        }
    }

    #[test]
    fn frames_are_sent_until_all_buffers_are_lent() {
        let memory = Ram::new(BYTES, BUS);
        let mut queue = Queue::sending(memory.clone(), 4);
        let mut device = Device::new(memory, 4);
        for round in 0..20_000 {
            for index in 0..4 {
                assert_eq!(queue.send(&frame(60 + index, round)), Ok(true));
            }
            assert_eq!(queue.send(&frame(60, 0)), Ok(false));
            for index in 0..4 {
                assert_eq!(device.collect(), Some(frame(60 + index, round)));
            }
            assert_eq!(device.collect(), None);
        }
        assert_eq!(queue.send(&frame(MAX_FRAME, 1)), Ok(true));
        assert_eq!(device.collect(), Some(frame(MAX_FRAME, 1)));
    }

    #[test]
    fn a_device_that_breaks_the_rules_is_noticed() {
        for (number, bytes) in [(8, 60), (u32::MAX, 60), (0, 11), (0, 1527), (0, u32::MAX)] {
            let memory = Ram::new(BYTES, BUS);
            let mut queue = Queue::receiving(memory.clone(), 8);
            Device::new(memory, 8).finish(number, bytes);
            assert_eq!(queue.receive(), Err(Broken), "{number} {bytes}");
        }
        let memory = Ram::new(BYTES, BUS);
        let mut queue = Queue::sending(memory.clone(), 8);
        Device::new(memory, 8).finish(0, 0);
        assert_eq!(queue.send(&[1; 60]), Err(Broken), "never offered");
    }

    #[test]
    fn the_device_can_ask_for_silence() {
        let memory = Ram::new(BYTES, BUS);
        let queue = Queue::sending(memory.clone(), 8);
        assert!(queue.should_notify());
        memory.write(USED, 1u16);
        assert!(!queue.should_notify());
    }
}
