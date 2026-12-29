//! Memory that the card and the driver share: the places for received packets,
//! for commands and for frames to send.

use crate::hardware::{Hardware, Host};
use crate::registers::{FREE_END, QUEUE_END};
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use evolos_cell::{DeviceMemory, Memory};

pub const CONTEXT: usize = 0;
pub const SCRATCH: usize = 0x1000;
pub const INFO: usize = 0x2000;
pub const FREE: usize = 0x3000;
pub const USED: usize = 0x5000;
pub const STATUS: usize = 0x9000;
pub const COMMANDS: usize = 0xa000;
pub const FRAMES: usize = 0x1_a000;
pub const LENGTHS: usize = 0x2_a000;
const COMMAND: usize = 0x2_b000;
const TABLES_END: usize = 0x2_c000;

/// Places in the ring of received packets.
pub const RECEIVED: usize = 512;
/// Places in the rings for commands and for frames.
pub const PLACES: usize = 256;
/// Some places stay free, so that a full ring never looks like an empty one.
const MAX_WAITING: u16 = 224;

const DESCRIPTOR: usize = 256;
const PACKET: usize = 4096;
const FRAME: usize = 2048;
/// The content of a frame starts here, behind what the card has to know.
const BODY: usize = 64;
/// The card reads the first bytes of each entry in one piece of this size.
const FIRST: usize = 20;
const MAX_COMMAND: usize = 4096;

pub const FRAME_QUEUE: u32 = 1;

const NOTHING: u32 = 0x5555_0000;
const LENGTH: u32 = 0x3fff;
const LONG_GROUP: u8 = 1;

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

/// Describes one entry of a ring as pieces of memory.
fn describe(memory: &impl Memory, entry: usize, pieces: &[(u64, usize)]) {
    for (index, (address, length)) in pieces.iter().enumerate() {
        let piece = entry + 2 + 10 * index;
        memory.write(piece, *length as u16);
        for part in 0..4 {
            memory.write(piece + 2 + 2 * part, (address >> (16 * part)) as u16);
        }
    }
    memory.write(entry, pieces.len() as u16);
}

/// Counts entries. In the new cards, the number goes on after the last place.
#[derive(Clone, Copy, Default)]
struct Counter(u16);

impl Counter {
    fn place(self) -> usize {
        self.0 as usize % PLACES
    }

    fn advance(&mut self, is_new: bool) {
        self.0 = match is_new {
            true => self.0.wrapping_add(1),
            false => (self.0 + 1) % PLACES as u16,
        };
    }
}

pub struct Rings<M> {
    tables: M,
    packets: M,
    frames: M,
    is_new: bool,
    received: usize,
    command: Counter,
    next: Counter,
    oldest: Counter,
    waiting: u16,
}

impl<M: DeviceMemory> Rings<M> {
    pub fn new(host: &impl Host<Memory = M>, is_new: bool) -> Option<Self> {
        Some(Rings {
            tables: host.memory(TABLES_END)?,
            packets: host.memory(RECEIVED * PACKET)?,
            frames: host.memory(PLACES * FRAME)?,
            is_new,
            received: 0,
            command: Counter::default(),
            next: Counter::default(),
            oldest: Counter::default(),
            waiting: 0,
        })
    }

    /// The address of a table as the card sees it.
    pub fn bus(&self, table: usize) -> u64 {
        self.tables.bus() + table as u64
    }

    pub fn write_table(&self, offset: usize, data: &[u8]) {
        store(&self.tables, offset, data);
    }

    /// Tells the card where received packets go. The places never move.
    pub fn offer<R: Memory>(&self, hardware: &Hardware<R, impl Host<Memory = M>>) {
        for place in 0..RECEIVED {
            let address = self.packets.bus() + (place * PACKET) as u64;
            if self.is_new {
                self.tables.write(FREE + 16 * place, place as u64);
                self.tables.write(FREE + 16 * place + 8, address);
            } else {
                self.tables.write(FREE + 8 * place, address | place as u64);
            }
        }
        fence(Ordering::SeqCst);
        hardware.write(FREE_END, 8);
    }

    /// Takes all packets that arrived.
    pub fn receive<R: Memory>(
        &mut self,
        hardware: &Hardware<R, impl Host<Memory = M>>,
    ) -> Vec<Packet> {
        let mut packets = Vec::new();
        let end = self.tables.read::<u16>(STATUS) as usize % RECEIVED;
        if end == self.received {
            return packets;
        }
        fence(Ordering::SeqCst);
        while self.received != end {
            self.read_packets(self.received * PACKET, &mut packets);
            self.received = (self.received + 1) % RECEIVED;
        }
        fence(Ordering::SeqCst);
        // The card wants multiples of 8 here.
        let last = ((end + RECEIVED - 1) % RECEIVED) & !7;
        hardware.write(FREE_END, last as u32);
        packets
    }

    /// Only the old cards put several packets into one place.
    fn read_packets(&self, start: usize, packets: &mut Vec<Packet>) {
        let mut offset = 0;
        while offset + 8 < PACKET {
            let head: u32 = self.packets.read(start + offset);
            let kind: u32 = self.packets.read(start + offset + 4);
            let [code, group, place, queue] = kind.to_le_bytes();
            let length = 4 + (head & LENGTH) as usize;
            let is_nothing = head == NOTHING || kind & 0x7fff_ffff == 0;
            if is_nothing || !(8..=PACKET - offset).contains(&length) {
                return;
            }
            packets.push(Packet {
                // Commands of group 0 travel in group 1, and so do the answers.
                group: if group == LONG_GROUP { 0 } else { group },
                code,
                place,
                queue,
                data: load(&self.packets, start + offset + 8, length - 8),
            });
            if self.is_new {
                return;
            }
            offset += length.next_multiple_of(64);
        }
    }

    /// Hands over a command and returns its place. There is only one at a time.
    pub fn command<R: Memory>(
        &mut self,
        hardware: &Hardware<R, impl Host<Memory = M>>,
        (group, code, version): (u8, u8, u8),
        content: &[u8],
    ) -> u8 {
        let place = self.command.place();
        let length = 8 + content.len();
        assert!(length <= MAX_COMMAND);
        let [low, high] = (content.len() as u16).to_le_bytes();
        let group = group.max(LONG_GROUP);
        let header = [code, group, place as u8, 0, low, high, 0, version];
        store(&self.tables, COMMAND, &header);
        store(&self.tables, COMMAND + 8, content);
        let address = self.bus(COMMAND);
        let first = length.min(FIRST);
        let pieces = [(address, first), (address + FIRST as u64, length - first)];
        let count = if length > FIRST { 2 } else { 1 };
        let entry = COMMANDS + place * DESCRIPTOR;
        describe(&self.tables, entry, &pieces[..count]);
        self.command.advance(self.is_new);
        fence(Ordering::SeqCst);
        hardware.write(QUEUE_END, self.command.0.into());
        place as u8
    }

    pub fn has_room(&self) -> bool {
        self.waiting < MAX_WAITING
    }

    pub fn waiting(&self) -> u16 {
        self.waiting
    }

    /// Hands over a frame. `head` is what the card has to know about it, with
    /// the header of the frame. `length` counts the bytes in the air.
    pub fn send<R: Memory>(
        &mut self,
        hardware: &Hardware<R, impl Host<Memory = M>>,
        code: u8,
        (head, body): (&[u8], &[u8]),
        length: usize,
    ) {
        let place = self.next.place();
        let start = place * FRAME;
        let first = [&[code, 0, place as u8, FRAME_QUEUE as u8], head].concat();
        assert!(first.len() <= BODY && BODY + body.len() <= FRAME);
        store(&self.frames, start, &first);
        store(&self.frames, start + BODY, body);
        let address = self.frames.bus() + start as u64;
        let pieces = [
            (address, FIRST),
            (address + FIRST as u64, first.len() - FIRST),
            (address + BODY as u64, body.len()),
        ];
        let count = if body.is_empty() { 2 } else { 3 };
        let entry = FRAMES + place * DESCRIPTOR;
        describe(&self.tables, entry, &pieces[..count]);
        // The new cards count bytes here, the others words.
        let length = match self.is_new {
            true => length,
            false => length.div_ceil(4),
        };
        self.tables.write(LENGTHS + 2 * place, length as u16);
        self.next.advance(self.is_new);
        self.waiting += 1;
        fence(Ordering::SeqCst);
        hardware.write(QUEUE_END, FRAME_QUEUE << 16 | u32::from(self.next.0));
    }

    /// The card is done with all frames before this number.
    pub fn sent(&mut self, end: u16) {
        while self.waiting > 0 && self.oldest.0 != end {
            let place = self.oldest.place();
            let entry = FRAMES + place * DESCRIPTOR;
            for offset in (12..32).step_by(2) {
                self.tables.write(entry + offset, 0u16);
            }
            self.tables.write(entry, 1u16);
            self.tables.write(LENGTHS + 2 * place, 0u16);
            self.oldest.advance(self.is_new);
            self.waiting -= 1;
        }
    }

    /// Empties the ring for frames, before the card gets a new queue.
    pub fn forget_frames(&mut self) {
        for offset in (FRAMES..COMMAND).step_by(8) {
            self.tables.write(offset, 0u64);
        }
        (self.next, self.oldest, self.waiting) = Default::default();
    }
}
