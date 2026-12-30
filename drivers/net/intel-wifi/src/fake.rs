//! Parts of made-up cards, for tests on a development computer.

use crate::bytes::Bytes;
use crate::frames::HEADER;
use crate::hardware::{Host, millis};
use crate::image::{HEADER as HEAD, MAGIC};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use core::cell::{Cell, RefCell};
use core::time::Duration;
use evolos_cell::fake::Ram;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{RadioKey, RadioKeyKind, RadioRequest, Station};

pub const OWN: [u8; 6] = [2, 0, 0, 0, 0, 1];
/// The access point.
pub const POINT: [u8; 6] = [2, 0, 0, 0, 0, 9];
pub const OTHER: [u8; 6] = [2, 0, 0, 0, 0, 5];
pub const HOME: &[u8] = b"Home";

/// The computer around a card. A clone is the same one, for the other side.
#[derive(Clone, Default)]
pub struct Computer {
    clock: Rc<Cell<Duration>>,
    memories: Rc<RefCell<Vec<(usize, Ram)>>>,
    files: Rc<RefCell<BTreeMap<String, &'static [u8]>>>,
}

impl Computer {
    pub fn put_file(&self, name: &str, file: Vec<u8>) {
        self.files.borrow_mut().insert(name.into(), file.leak());
    }

    pub fn remove_files(&self) {
        self.files.borrow_mut().clear();
    }

    pub fn wait(&self, time: Duration) {
        self.clock.set(self.clock.get() + time);
    }

    fn memory_at(&self, address: u64, length: usize) -> (Ram, usize) {
        let memories = self.memories.borrow();
        let found = memories.iter().find_map(|(bytes, ram)| {
            let offset = usize::try_from(address.checked_sub(ram.bus())?).ok()?;
            (offset + length <= *bytes).then(|| (ram.clone(), offset))
        });
        found.expect("the card reaches outside of its memory")
    }

    /// Reads as the card does.
    pub fn load(&self, address: u64, length: usize) -> Vec<u8> {
        let (ram, start) = self.memory_at(address, length);
        (start..start + length)
            .map(|offset| ram.read(offset))
            .collect()
    }

    pub fn store(&self, address: u64, data: &[u8]) {
        let (ram, start) = self.memory_at(address, data.len());
        for (index, byte) in data.iter().enumerate() {
            ram.write(start + index, *byte);
        }
    }
}

impl Host for Computer {
    type Memory = Ram;

    fn now(&self) -> Duration {
        self.clock.get()
    }

    fn pause(&self, time: Duration) {
        assert!(time < millis(100));
        self.wait(time);
    }

    fn memory(&self, bytes: usize) -> Option<Ram> {
        let mut memories = self.memories.borrow_mut();
        // The address needs more than 32 bits, so that a lost half is seen.
        let bus = 0x1_0000_0000 + memories.len() as u64 * 0x100_0000;
        let ram = Ram::new(bytes, bus);
        memories.push((bytes, ram.clone()));
        Some(ram)
    }

    fn file(&self, name: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(name).map(|file| file.to_vec())
    }
}

/// A part of a file with a program.
pub fn part(kind: u32, data: &[u8]) -> Vec<u8> {
    let bytes = Bytes::default().u32(kind).u32(data.len() as u32).put(data);
    let length = bytes.0.len().next_multiple_of(4);
    bytes.until(length).0
}

/// A file with a program that consists of these parts.
pub fn file(parts: &[Vec<u8>]) -> Vec<u8> {
    let header = Bytes::default().u32(0).u32(MAGIC).until(HEAD);
    header.put(&parts.concat()).0
}

/// A frame of the access point.
pub fn frame(start: [u8; 2], to: [u8; 6], number: u16, content: &[u8]) -> Vec<u8> {
    let header = Bytes::default().put(&start).zeros(2).put(&to).put(&POINT);
    header.put(&OTHER).u16(number << 4).put(content).0
}

pub fn station(channel: u8) -> Station {
    Station {
        address: POINT,
        channel,
        interval: 100,
        rates: [0x82, 0x84, 12, 108].into(),
        short_preamble: false,
        short_slot: true,
        protect: false,
        safe_farewells: false,
    }
}

pub fn beacon() -> Vec<u8> {
    let body = Bytes::default().zeros(12).put(&[0, 4]).put(HOME);
    let body = body.put(&[5, 4, 0, 1, 0, 0]);
    frame([0x80, 0], [0xff; 6], 1, &body.0)
}

pub fn key(kind: RadioKeyKind, id: u8) -> RadioRequest {
    RadioRequest::Key(RadioKey {
        kind,
        id,
        key: [7; 16],
        counter: [0; 6],
    })
}

/// What a card says about a frame that arrived whole.
pub const WHOLE: u32 = 3;
/// The same, and the card opened it with a key.
pub const OPENED: u32 = WHOLE | 1 << 6 | 2 << 8 | 1 << 11;

/// Data for the network, with the number of a key and its own number if it is
/// encrypted. In front of it is what the card says about it.
pub fn data(to: [u8; 6], number: Option<(u8, u8)>, kind: u16, content: &[u8]) -> (u32, Vec<u8>) {
    let typed = [&[0xaa, 0xaa, 3, 0, 0, 0], &kind.to_be_bytes()[..], content].concat();
    match number {
        None => (WHOLE, frame([8, 2], to, 1, &typed)),
        Some((id, number)) => {
            let number = [number, 0, 0, id << 6 | 0x20, 0, 0, 0, 0];
            let content = [&number[..], &typed].concat();
            (OPENED, frame([8, 0x42], to, 1, &content))
        }
    }
}

/// A frame that this PC wants to send.
pub fn ethernet(to: [u8; 6]) -> Vec<u8> {
    [&to[..], &OWN, &[8, 0], b"hello"].concat()
}

/// A frame of the length that a card says, with random content. Half of them
/// look like frames of the access point.
pub fn noise(random: &mut impl FnMut() -> u32) -> Vec<u8> {
    let length = random() as usize % 200;
    let mut bytes: Vec<u8> = (0..length).map(|_| random() as u8).collect();
    if bytes.len() > HEADER && random().is_multiple_of(2) {
        bytes[10..16].copy_from_slice(&POINT);
        bytes[0] &= 0x8c;
    }
    bytes
}

/// Always the same row of random numbers.
pub fn random() -> impl FnMut() -> u32 {
    let mut seed = 1u32;
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    }
}
