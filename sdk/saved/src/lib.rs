//! The files on the stick in which EvolOS keeps what it saves. The boot part
//! creates them with the firmware, and the storage service writes them.
//!
//! Settings and views are kept twice, and each copy is a whole [`Record`]. A
//! new one replaces the older one, so a power cut leaves at least one that is
//! complete. The first copies are in one half of a file and the second ones in
//! the other, because the memory of a stick is erased in large pieces.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod models;

use alloc::{format, string::String, vec::Vec};

pub use models::{
    CHOICE, CHOSEN_MODULE, INCLUDED_MODELS, MAX_MODELS, ModelFile, chosen, model_name,
};

/// In the folder EVOLOS of the stick.
pub const FOLDER: &str = "SAVED";
pub const SETTINGS: &str = "SETTINGS.DAT";

/// The devices in the PC as text that anybody can read. Behind it are spaces.
pub const REPORT: &str = "HARDWARE.TXT";
pub const REPORT_BYTES: usize = 32 << 10;
/// Only a file that begins with it is written.
pub const REPORT_HEADER: &str = "EvolOS hardware report 1\n";

pub const BLOCK: usize = 512;
pub const HALF: usize = 512 << 10;
pub const SETTINGS_BYTES: usize = 2 * HALF;
pub const MAX_CONTENT: usize = 16 << 10;

/// The views of the user. Zeros mean that a place is free.
pub const VIEWS: &str = "VIEWS.DAT";
pub const MAX_VIEWS: usize = 32;
/// Room for one copy of one view.
pub const VIEW: usize = 64 << 10;
pub const VIEWS_BYTES: usize = 2 * MAX_VIEWS * VIEW;
pub const MAX_VIEW: usize = VIEW - HEAD;

/// Drawn at random for each stick, so that no other one is written by mistake.
pub type Id = [u8; 16];

const MAGIC: &[u8; 16] = b"EvolOS saved 1\n\0";
const HEAD: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: Id,
    /// The higher one is newer.
    pub counter: u64,
    pub content: Vec<u8>,
}

impl Record {
    /// Returns whole blocks, or `None` if the content has more bytes than
    /// `most`.
    pub fn write(&self, most: usize) -> Option<Vec<u8>> {
        if self.content.len() > most {
            return None;
        }
        let mut data = Vec::with_capacity((HEAD + self.content.len()).next_multiple_of(BLOCK));
        data.extend(MAGIC);
        data.extend(self.id);
        data.extend(self.counter.to_le_bytes());
        data.extend((self.content.len() as u32).to_le_bytes());
        data.extend(checksum(&[&data, &self.content]).to_le_bytes());
        data.extend(&self.content);
        data.resize(data.len().next_multiple_of(BLOCK), 0);
        Some(data)
    }

    /// `None` means that it was not written to the end.
    pub fn read(data: &[u8]) -> Option<Record> {
        let end = content_end(data)?;
        let (head, content) = data.get(..end)?.split_at(HEAD);
        let (checked, sum) = head.split_at(HEAD - 4);
        if checksum(&[checked, content]).to_le_bytes() != sum {
            return None;
        }
        Some(Record {
            id: head[16..32].try_into().ok()?,
            counter: u64::from_le_bytes(head[32..40].try_into().ok()?),
            content: content.into(),
        })
    }
}

/// What the file says until the devices are known. The notice is in the first
/// block, which is written last.
pub fn unfinished_report(about: &str) -> String {
    let notice = "The devices are missing, because EvolOS could not save them.";
    format!("{REPORT_HEADER}\n{notice}\n\nThis PC\n{about}")
}

/// Makes a report as long as its file, or `None` if it is too long.
pub fn fill_report(text: &str) -> Option<Vec<u8>> {
    let mut data = Vec::from(text);
    if data.len() > REPORT_BYTES {
        return None;
    }
    data.resize(REPORT_BYTES, b' ');
    Some(data)
}

/// Reads from the first block how many blocks the record has.
pub fn blocks(start: &[u8], most: usize) -> Option<usize> {
    let end = content_end(start)?;
    (end - HEAD <= most).then_some(end.div_ceil(BLOCK))
}

fn content_end(start: &[u8]) -> Option<usize> {
    let head = start.get(..HEAD)?;
    let length = u32::from_le_bytes(head[40..44].try_into().ok()?) as usize;
    head.starts_with(MAGIC).then_some(HEAD + length)
}

/// CRC-32 as in Ethernet and ZIP.
pub struct Checksum(u32);

impl Default for Checksum {
    fn default() -> Self {
        Checksum(u32::MAX)
    }
}

impl Checksum {
    pub fn add(&mut self, data: &[u8]) {
        const POLYNOMIAL: u32 = 0xEDB8_8320;
        self.0 = data.iter().fold(self.0, |sum, &byte| {
            (0..8).fold(sum ^ u32::from(byte), |sum, _| {
                sum >> 1 ^ if sum & 1 != 0 { POLYNOMIAL } else { 0 }
            })
        });
    }

    pub fn value(&self) -> u32 {
        !self.0
    }
}

pub fn checksum(parts: &[&[u8]]) -> u32 {
    let mut sum = Checksum::default();
    parts.iter().for_each(|part| sum.add(part));
    sum.value()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(length: usize) -> Record {
        Record {
            id: *b"0123456789abcdef",
            counter: 7,
            content: (0..length).map(|index| index as u8).collect(),
        }
    }

    #[test]
    fn records_survive_the_way() {
        for length in [0, 1, BLOCK - HEAD, BLOCK - HEAD + 1, MAX_CONTENT] {
            let data = record(length).write(MAX_CONTENT).unwrap();
            assert!(data.len().is_multiple_of(BLOCK) && data.len() <= HALF);
            let count = Some(data.len() / BLOCK);
            assert_eq!(blocks(&data[..BLOCK], length), count);
            assert_eq!(
                blocks(&data[..BLOCK], length.saturating_sub(1)).is_none(),
                length > 0
            );
            assert_eq!(Record::read(&data), Some(record(length)));
        }
        assert_eq!(record(MAX_CONTENT + 1).write(MAX_CONTENT), None);
        assert_eq!(record(MAX_VIEW).write(MAX_VIEW).unwrap().len(), VIEW);
    }

    #[test]
    fn a_power_cut_is_noticed() {
        let old = Record {
            counter: 6,
            content: vec![0xFF; 3000],
            ..record(0)
        };
        let old = old.write(MAX_CONTENT).unwrap();
        let new = record(3000).write(MAX_CONTENT).unwrap();
        for written in 1..new.len() / BLOCK {
            let mut mixed = new.clone();
            mixed[written * BLOCK..].copy_from_slice(&old[written * BLOCK..]);
            assert_eq!(Record::read(&mixed), None);
        }
    }

    #[test]
    fn every_change_is_noticed() {
        let data = record(20).write(MAX_CONTENT).unwrap();
        for place in 0..HEAD + 20 {
            let mut broken = data.clone();
            broken[place] ^= 0x10;
            assert_eq!(Record::read(&broken), None, "{place}");
        }
        assert_eq!(Record::read(&[]), None);
        assert_eq!(blocks(&[0; BLOCK], MAX_VIEW), None);
        assert_eq!(blocks(&[0xFF; BLOCK], MAX_VIEW), None);
    }

    #[test]
    fn a_report_fills_its_file() {
        let data = fill_report("one\n").unwrap();
        assert_eq!(data.len(), REPORT_BYTES);
        assert_eq!(core::str::from_utf8(&data).unwrap().trim_end(), "one");
        assert!(fill_report(&"x".repeat(REPORT_BYTES)).is_some());
        assert_eq!(fill_report(&"x".repeat(REPORT_BYTES + 1)), None);
    }

    #[test]
    fn an_unfinished_report_says_so() {
        let report = unfinished_report(&"Model: x\n".repeat(100));
        assert!(report.starts_with(REPORT_HEADER));
        assert!(report[..BLOCK].contains("devices are missing"));
        assert!(report.ends_with("Model: x\n"));
    }

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(checksum(&[b"1234", b"56789"]), 0xCBF4_3926);
    }
}
