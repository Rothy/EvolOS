//! Memory that the card and the driver share.

use crate::commands::Name;
use crate::hardware::{Hardware, Host};
use alloc::vec::Vec;
use evolos_cell::Memory;

/// The bytes of a place for received packets.
pub const PACKET: usize = 4096;

const NOTHING: u32 = 0x5555_0000;
const LENGTH: u32 = 0x3fff;
/// Commands of group 0 with a long header travel in this one, and so do the
/// answers.
pub const LONG_GROUP: u8 = 1;

/// A message from the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub group: u8,
    pub code: u8,
    /// The place of the command that this answers.
    pub place: u8,
    /// The highest bit says that the card sent this on its own.
    pub queue: u8,
    pub data: Vec<u8>,
}

/// The rings of a card, each in its own way.
pub trait Rings<R, H: Host> {
    /// Tells the card where received packets go, when its program runs.
    fn offer(&self, hardware: &Hardware<R, H>);
    /// Takes all packets that arrived.
    fn receive(&mut self, hardware: &Hardware<R, H>) -> Vec<Packet>;
    /// Hands over a command and returns its place. There is only one at a time.
    fn command(&mut self, hardware: &Hardware<R, H>, name: Name, content: &[u8]) -> u8;
    /// How many frames the card still has.
    fn waiting(&self) -> u16;
    /// Reads up to which frame the card is done, in what it says about one.
    fn read_sent(&self, note: &[u8]) -> Option<u16>;
    /// The card is done with all frames before this number.
    fn sent(&mut self, end: u16);
}

/// Writes to a place that is a multiple of 8.
pub fn store(memory: &impl Memory, offset: usize, data: &[u8]) {
    let (words, rest) = data.as_chunks::<8>();
    for (index, word) in words.iter().enumerate() {
        memory.write(offset + 8 * index, u64::from_le_bytes(*word));
    }
    for (index, byte) in rest.iter().enumerate() {
        memory.write(offset + 8 * words.len() + index, *byte);
    }
}

pub fn load(memory: &impl Memory, offset: usize, length: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(length + 8);
    for word in (0..length).step_by(8) {
        data.extend(memory.read::<u64>(offset + word).to_le_bytes());
    }
    data.truncate(length);
    data
}

/// Reads the packets in one place. Only the old cards put several into one.
pub fn read_packets(
    memory: &impl Memory,
    start: usize,
    is_single: bool,
    packets: &mut Vec<Packet>,
) {
    let mut offset = 0;
    while offset + 8 < PACKET {
        let head: u32 = memory.read(start + offset);
        let kind: u32 = memory.read(start + offset + 4);
        let [code, group, place, queue] = kind.to_le_bytes();
        let length = 4 + (head & LENGTH) as usize;
        let is_nothing = head == NOTHING || kind & 0x7fff_ffff == 0;
        if is_nothing || !(8..=PACKET - offset).contains(&length) {
            return;
        }
        packets.push(Packet {
            group: if group == LONG_GROUP { 0 } else { group },
            code,
            place,
            queue,
            data: load(memory, start + offset + 8, length - 8),
        });
        if is_single {
            return;
        }
        offset += length.next_multiple_of(64);
    }
}
