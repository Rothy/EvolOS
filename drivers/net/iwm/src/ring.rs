//! Memory that the card and the driver share: the places for received packets,
//! for commands and for frames to send.

use crate::registers::{QUEUE_END, RECEIVE_END, queue_address};
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use evolos_cell::{DeviceMemory, Memory};
use evolos_intel_wifi::bytes::u32_at;
use evolos_intel_wifi::commands::{Name, SEND};
use evolos_intel_wifi::hardware::{Hardware, Host};
use evolos_intel_wifi::ring::{self, PACKET, Packet, read_packets, store};

const PLACES_FOR_PACKETS: usize = 0;
pub const STATUS: usize = 0x400;
pub const KEEP_WARM: usize = 0x1000;
pub const LENGTHS: usize = 0x2000;
const COMMANDS: usize = 0x8000;
const FRAMES: usize = 0x1_0000;
/// Queues that the driver does not use.
const UNUSED: usize = 0x1_8000;
const COMMAND: usize = 0x2_0000;
const TABLES_END: usize = 0x2_1000;

/// The card copies its program in parts of at most this size.
pub const LOAD: usize = 0x2_0000;

/// Places in each ring.
pub const PLACES: usize = 256;
/// Some places stay free, so that a full ring never looks like an empty one.
const MAX_WAITING: u16 = 224;

const QUEUES: usize = 31;
const COMMAND_QUEUE: usize = 0;
pub const HELPER_QUEUE: usize = 1;
pub const FRAME_QUEUE: usize = 5;

const DESCRIPTOR: usize = 128;
const FRAME: usize = 2048;
const HEAD: usize = 4;
/// The content of a frame starts here, behind what the card has to know.
const BODY: usize = 96;
/// The card reads the first bytes of each frame in one piece of this size.
const FIRST: usize = 16;
const MAX_COMMAND: usize = 4096;
/// Where the card notes in the head of a frame how often it tried.
const TRIES: usize = HEAD + 8;

/// The lengths of a queue: one for each place, and the first ones again.
const LENGTHS_OF_QUEUE: usize = 2 * 320;
const REPEATED: usize = 64;

/// The card has 36 bits for an address.
const MAX_ADDRESS: u64 = 1 << 36;

/// Describes one entry of a ring as pieces of memory.
fn describe(memory: &impl Memory, entry: usize, pieces: &[(u64, usize)]) {
    for (index, (address, length)) in pieces.iter().enumerate() {
        let piece = entry + 4 + 6 * index;
        memory.write(piece, *address as u16);
        memory.write(piece + 2, (address >> 16) as u16);
        let high = (address >> 32) as u16 & 0xf;
        memory.write(piece + 4, high | (*length as u16) << 4);
    }
    memory.write(entry + 3, pieces.len() as u8);
}

fn note_length(memory: &impl Memory, queue: usize, place: usize, words: u16) {
    let start = LENGTHS + queue * LENGTHS_OF_QUEUE;
    memory.write(start + 2 * place, words);
    if place < REPEATED {
        memory.write(start + 2 * (PLACES + place), words);
    }
}

/// Tells the card up to which place a queue is filled.
fn ring_bell<R: Memory>(hardware: &Hardware<R, impl Host>, queue: usize, end: usize) {
    fence(Ordering::SeqCst);
    hardware.write(QUEUE_END, (queue << 8 | end) as u32);
}

/// Says that a queue starts at its first place, before the card opens it.
pub fn start_queue<R: Memory>(hardware: &Hardware<R, impl Host>, queue: usize) {
    ring_bell(hardware, queue, 0);
}

pub struct Rings<M> {
    tables: M,
    packets: M,
    frames: M,
    /// For the parts of the program on their way into the card.
    pub load: M,
    received: usize,
    command: usize,
    next: usize,
    oldest: usize,
    waiting: u16,
}

impl<M: DeviceMemory> Rings<M> {
    pub fn new(host: &impl Host<Memory = M>) -> Option<Self> {
        let memory = |bytes: usize| {
            let memory = host.memory(bytes)?;
            (memory.bus() + bytes as u64 <= MAX_ADDRESS).then_some(memory)
        };
        Some(Rings {
            tables: memory(TABLES_END)?,
            packets: memory(PLACES * PACKET)?,
            frames: memory(PLACES * FRAME)?,
            load: memory(LOAD)?,
            received: 0,
            command: 0,
            next: 0,
            oldest: 0,
            waiting: 0,
        })
    }

    /// The address of a table as the card sees it.
    pub fn bus(&self, table: usize) -> u64 {
        self.tables.bus() + table as u64
    }

    /// Where the places for packets are.
    pub fn places(&self) -> u64 {
        self.bus(PLACES_FOR_PACKETS)
    }

    /// Everything starts at the first place again. The card must not use the
    /// rings now.
    pub fn start_over(&mut self) {
        for offset in (LENGTHS..COMMANDS).step_by(8) {
            self.tables.write(offset, 0u64);
        }
        self.tables.write(STATUS, 0u64);
        self.tables.write(STATUS + 8, 0u64);
        for place in 0..PLACES {
            // The places never move.
            let address = self.packets.bus() + (place * PACKET) as u64;
            let entry = PLACES_FOR_PACKETS + 4 * place;
            self.tables.write(entry, (address >> 8) as u32);
        }
        (self.received, self.command) = (0, 0);
        (self.next, self.oldest, self.waiting) = (0, 0, 0);
        fence(Ordering::SeqCst);
    }

    /// Tells the card where the queues are.
    pub fn show_queues<R: Memory>(&self, hardware: &Hardware<R, impl Host>) {
        for queue in 0..QUEUES {
            let ring = match queue {
                COMMAND_QUEUE => COMMANDS,
                FRAME_QUEUE => FRAMES,
                _ => UNUSED,
            };
            hardware.write(queue_address(queue), (self.bus(ring) >> 8) as u32);
        }
    }

    pub fn has_room(&self) -> bool {
        self.waiting < MAX_WAITING
    }

    /// Where the card notes how often it tried to send the next frame.
    pub fn tries(&self) -> u64 {
        self.frames.bus() + (self.next * FRAME + TRIES) as u64
    }

    /// Hands over a frame. `head` is what the card has to know about it, with
    /// the header of the frame. `words` is its length in the air.
    pub fn send<R: Memory>(
        &mut self,
        hardware: &Hardware<R, impl Host<Memory = M>>,
        (head, body): (&[u8], &[u8]),
        words: u16,
    ) {
        let place = self.next;
        let start = place * FRAME;
        let first = [&[SEND.1, 0, place as u8, FRAME_QUEUE as u8], head].concat();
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
        note_length(&self.tables, FRAME_QUEUE, place, words);
        self.next = (place + 1) % PLACES;
        self.waiting += 1;
        ring_bell(hardware, FRAME_QUEUE, self.next);
    }
}

impl<R: Memory, H: Host> ring::Rings<R, H> for Rings<H::Memory> {
    /// The card knows the places already.
    fn offer(&self, _: &Hardware<R, H>) {}

    fn receive(&mut self, hardware: &Hardware<R, H>) -> Vec<Packet> {
        let mut packets = Vec::new();
        let end = self.tables.read::<u16>(STATUS) as usize % PLACES;
        if end == self.received {
            return packets;
        }
        fence(Ordering::SeqCst);
        while self.received != end {
            let start = self.received * PACKET;
            read_packets(&self.packets, start, false, &mut packets);
            self.received = (self.received + 1) % PLACES;
        }
        fence(Ordering::SeqCst);
        // The card wants multiples of 8 here.
        let last = ((end + PLACES - 1) % PLACES) & !7;
        hardware.write(RECEIVE_END, last as u32);
        packets
    }

    fn command(&mut self, hardware: &Hardware<R, H>, name: Name, content: &[u8]) -> u8 {
        let (group, code, version) = name;
        let place = self.command;
        let [low, high] = (content.len() as u16).to_le_bytes();
        let short = [code, 0, place as u8, COMMAND_QUEUE as u8];
        let long = [
            code,
            group,
            place as u8,
            COMMAND_QUEUE as u8,
            low,
            high,
            0,
            version,
        ];
        let header = if group == 0 { &short[..] } else { &long };
        let command = [header, content].concat();
        assert!(command.len() < MAX_COMMAND);
        store(&self.tables, COMMAND, &command);
        let entry = COMMANDS + place * DESCRIPTOR;
        describe(&self.tables, entry, &[(self.bus(COMMAND), command.len())]);
        // The proof and the checksum count as well, although there are none.
        note_length(&self.tables, COMMAND_QUEUE, place, 2);
        self.command = (place + 1) % PLACES;
        ring_bell(hardware, COMMAND_QUEUE, self.command);
        place as u8
    }

    fn waiting(&self) -> u16 {
        self.waiting
    }

    fn read_sent(&self, note: &[u8]) -> Option<u16> {
        let is_single = note.first() == Some(&1);
        let end = u32_at(note, 40).filter(|_| is_single)?;
        Some(end as u16 % PLACES as u16)
    }

    fn sent(&mut self, end: u16) {
        while self.waiting > 0 && self.oldest != usize::from(end) {
            note_length(&self.tables, FRAME_QUEUE, self.oldest, 1);
            self.oldest = (self.oldest + 1) % PLACES;
            self.waiting -= 1;
        }
    }
}
