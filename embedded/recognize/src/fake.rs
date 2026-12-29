//! A board for tests. With the feature `fake`, tests of other parts can use it.

use std::collections::BTreeMap;

use evolos_device::{
    About, Reply, Request,
    frame::{self, MAX_FRAME, Receiver},
};
use md5::{Digest, Md5};

use crate::{SPEED, Todo};

/// A board that behaves like a real one, as far as a look can see.
pub struct Board {
    pub runs: Runs,
    /// Whether it waits for commands of the bootloader.
    pub waits: bool,
    pub boot: bool,
    pub reset: bool,
    pub has_buttons_only: bool,
    /// The USB connection is inside the chip.
    pub inside: bool,
    pub chip: Option<u32>,
    pub flags: u32,
    pub encryption: u8,
    pub registers: BTreeMap<u32, u32>,
    pub memory: Vec<u8>,
    pub cannot_read: bool,
    pub packet: Vec<u8>,
    pub receiver: Receiver,
    pub starts: usize,
    pub wrote: Vec<u32>,
    /// Without it, every command that changes something is a mistake.
    pub may_write: bool,
    /// The speeds of the chip and of the port.
    pub speeds: (u32, u32),
    /// Where the piece begins that is written now.
    writes_at: usize,
    /// How many more blocks arrive damaged, in both directions.
    pub damaged: usize,
    /// How many more answers get lost.
    pub lost: usize,
}

pub enum Runs {
    Evolos(About),
    /// Sends without end.
    Noise,
}

impl Board {
    pub fn new(chip: Option<u32>) -> Self {
        Self {
            runs: Runs::Noise,
            waits: false,
            boot: false,
            reset: false,
            has_buttons_only: false,
            inside: false,
            chip,
            flags: 0,
            encryption: 0,
            registers: BTreeMap::new(),
            memory: vec![0xFF; 0x2_0000],
            cannot_read: false,
            packet: Vec::new(),
            receiver: Receiver::new(),
            starts: 0,
            wrote: Vec::new(),
            may_write: false,
            speeds: (SPEED, SPEED),
            writes_at: 0,
            damaged: 0,
            lost: 0,
        }
    }

    pub fn put(&mut self, at: usize, data: &[u8]) {
        self.memory[at..at + data.len()].copy_from_slice(data);
    }

    pub fn do_it(&mut self, todo: Todo) -> Vec<u8> {
        match todo {
            Todo::Speed(speed) => {
                self.speeds.1 = speed;
                Vec::new()
            }
            // It keeps the wish for the bootloader until the reset.
            Todo::Lines { dtr, rts } if self.inside => {
                match (dtr, rts) {
                    (false, false) => self.boot = false,
                    (true, false) => self.boot = true,
                    (false, true) => {
                        self.starts += 1;
                        self.speeds.0 = SPEED;
                        self.waits = self.boot;
                    }
                    (true, true) => {}
                }
                Vec::new()
            }
            Todo::Lines { dtr, rts } => {
                // Both at once do nothing on a usual board.
                let (reset, boot) = (rts && !dtr, dtr && !rts);
                if self.reset && !reset {
                    self.starts += 1;
                    self.speeds.0 = SPEED;
                    self.waits = (boot || self.boot) && !self.has_buttons_only;
                }
                self.reset = reset;
                self.boot = boot;
                Vec::new()
            }
            Todo::Send(data) if self.waits && self.speeds.0 != self.speeds.1 => {
                vec![0xC0; data.len() / 8]
            }
            Todo::Send(data) if self.waits => {
                data.iter().flat_map(|&byte| self.command(byte)).collect()
            }
            Todo::Send(data) => {
                let mut answer = Vec::new();
                for byte in data {
                    if let Some(request) = self.receiver.push::<Request>(byte)
                        && let Runs::Evolos(about) = &self.runs
                    {
                        let reply = Reply::About(about.clone());
                        let mut buffer = [0; MAX_FRAME];
                        answer.extend(frame::write(request.number, &reply, &mut buffer).unwrap());
                    }
                }
                answer
            }
        }
    }

    fn command(&mut self, byte: u8) -> Vec<u8> {
        if byte != 0xC0 {
            self.packet.push(byte);
            return Vec::new();
        }
        let packet = std::mem::take(&mut self.packet);
        if packet.is_empty() {
            return Vec::new();
        }
        let mut plain = Vec::new();
        let mut bytes = packet.into_iter();
        while let Some(byte) = bytes.next() {
            plain.push(match byte {
                0xDB => match bytes.next().unwrap() {
                    0xDC => 0xC0,
                    0xDD => 0xDB,
                    other => panic!("{other}"),
                },
                other => other,
            });
        }
        assert_eq!(plain[0], 0);
        let data = &plain[8..];
        assert_eq!(
            usize::from(u16::from_le_bytes([plain[2], plain[3]])),
            data.len()
        );
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let good = [0; 4];
        let bad = [1, 5, 0, 0];
        let locked = self.flags & 4 != 0;
        if plain[1] != 0x08 && self.lost > 0 {
            self.lost -= 1;
            return Vec::new();
        }
        let (value, answer) = match plain[1] {
            0x08 => (0x1234, good.to_vec()),
            0x14 => match self.chip {
                Some(chip) => {
                    let mut answer = self.flags.to_le_bytes().to_vec();
                    answer.push(self.encryption);
                    answer.extend([0; 7]);
                    answer.extend(chip.to_le_bytes());
                    answer.extend([0; 4]);
                    answer.extend(good);
                    (0, answer)
                }
                None => (0, bad.to_vec()),
            },
            _ if locked => (0, bad.to_vec()),
            0x0A => (*self.registers.get(&word(0)).unwrap_or(&0), good.to_vec()),
            0x09 => {
                self.wrote.push(word(0));
                (0, good.to_vec())
            }
            0x0D => (0, good.to_vec()),
            0x0E if self.cannot_read => (0, bad.to_vec()),
            0x0E => {
                let start = word(0) as usize;
                let mut answer = self.memory[start..start + 64].to_vec();
                if self.damaged > 0 {
                    self.damaged -= 1;
                    answer[7] ^= 1;
                }
                answer.extend(good);
                (0, answer)
            }
            _ if !self.may_write => panic!("this could change something: {plain:x?}"),
            0x0B => {
                assert_eq!(word(4) as usize, self.memory.len());
                (0, good.to_vec())
            }
            0x0F => {
                // It counts with a clock that it measured wrong by a tenth.
                self.speeds.0 = (u64::from(word(0)) * 10 / 11) as u32;
                self.speeds.0 = self.speeds.0.next_multiple_of(100);
                (0, good.to_vec())
            }
            0x13 => {
                let (start, length) = (word(0) as usize, word(4) as usize);
                let sum = Md5::digest(&self.memory[start..start + length]);
                let text: String = sum.iter().map(|byte| format!("{byte:02x}")).collect();
                (0, [text.as_bytes(), &good].concat())
            }
            0x02 => {
                // The first ESP32 does not know the word about encryption.
                let words = if self.chip.is_none() { 4 } else { 5 };
                assert_eq!(data.len(), 4 * words);
                self.writes_at = word(12) as usize;
                self.memory[self.writes_at..][..word(0) as usize].fill(0xFF);
                (0, good.to_vec())
            }
            0x03 => {
                let block = &data[16..];
                assert_eq!(word(0) as usize, block.len());
                let sum = block.iter().fold(0xEF, |sum, byte| sum ^ byte);
                assert_eq!(plain[4], sum);
                let start = self.writes_at + word(4) as usize * 0x400;
                // An erased memory can only lose bits.
                for (old, new) in self.memory[start..].iter_mut().zip(block) {
                    *old &= new;
                }
                if self.damaged > 0 {
                    self.damaged -= 1;
                    self.memory[start] ^= 1;
                }
                self.wrote.push(start as u32);
                (0, good.to_vec())
            }
            other => panic!("this command could change something: {other:#x}"),
        };
        let mut reply = vec![1, plain[1]];
        reply.extend((answer.len() as u16).to_le_bytes());
        reply.extend(u32::to_le_bytes(value));
        reply.extend(answer);
        let mut sent = vec![0xC0];
        for byte in reply {
            match byte {
                0xC0 => sent.extend([0xDB, 0xDC]),
                0xDB => sent.extend([0xDB, 0xDD]),
                other => sent.push(other),
            }
        }
        sent.push(0xC0);
        // The first command gets several answers.
        sent.repeat(if plain[1] == 0x08 { 8 } else { 1 })
    }
}
