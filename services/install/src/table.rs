//! The partition table with its copy, and the first block of the disk, which
//! says that there is one.
//! Source: UEFI Specification, "GUID Partition Table (GPT) Disk Layout".

use alloc::{vec, vec::Vec};
use evolos_protocol::BLOCK;
use evolos_saved::checksum;

use crate::volume::START;

const ENTRIES: usize = 128;
const ENTRY_BYTES: usize = 128;
/// Of all entries together.
const ENTRY_BLOCKS: u64 = (ENTRIES * ENTRY_BYTES / BLOCK) as u64;
/// Blocks at the end of the disk.
pub const COPY_BLOCKS: u64 = ENTRY_BLOCKS + 1;
const HEADER_BYTES: usize = 92;
/// C12A7328-F81F-11D2-BA4B-00A0C93EC93B, from which the firmware starts.
const SYSTEM: [u8; 16] = *b"\x28\x73\x2A\xC1\x1F\xF8\xD2\x11\xBA\x4B\x00\xA0\xC9\x3E\xC9\x3B";
const NAME: &str = "EvolOS";

pub struct Table {
    pub disk_blocks: u64,
    pub partition_blocks: u64,
    pub disk_id: [u8; 16],
    pub partition_id: [u8; 16],
}

impl Table {
    /// First block and content of the copy, which comes first.
    pub fn copy(&self) -> (u64, Vec<u8>) {
        let last = self.disk_blocks - 1;
        let start = last - ENTRY_BLOCKS;
        let mut data = self.entries();
        data.extend(self.header(last, 1, start));
        (start, data)
    }

    pub fn main(&self) -> (u64, Vec<u8>) {
        let mut data = self.header(1, self.disk_blocks - 1, 2);
        data.extend(self.entries());
        (1, data)
    }

    /// One partition over the whole disk, for programs that only know the old
    /// table. The firmware looks at it before it looks at the new one.
    pub fn first_block(&self) -> Vec<u8> {
        let mut block = vec![0; BLOCK];
        block[446..454].copy_from_slice(&[0, 0, 2, 0, 0xEE, 0xFF, 0xFF, 0xFF]);
        let count = u32::try_from(self.disk_blocks - 1).unwrap_or(u32::MAX);
        block[454..458].copy_from_slice(&1_u32.to_le_bytes());
        block[458..462].copy_from_slice(&count.to_le_bytes());
        block[510..].copy_from_slice(&[0x55, 0xAA]);
        block
    }

    fn entries(&self) -> Vec<u8> {
        let mut data = vec![0; ENTRIES * ENTRY_BYTES];
        data[..16].copy_from_slice(&SYSTEM);
        data[16..32].copy_from_slice(&random_id(self.partition_id));
        data[32..40].copy_from_slice(&START.to_le_bytes());
        let last = START + self.partition_blocks - 1;
        data[40..48].copy_from_slice(&last.to_le_bytes());
        for (place, letter) in data[56..].chunks_mut(2).zip(NAME.encode_utf16()) {
            place.copy_from_slice(&letter.to_le_bytes());
        }
        data
    }

    fn header(&self, own: u64, other: u64, entries: u64) -> Vec<u8> {
        let mut header = Vec::from(*b"EFI PART\x00\x00\x01\x00");
        header.extend((HEADER_BYTES as u32).to_le_bytes());
        header.extend([0; 8]);
        let first_usable = 2 + ENTRY_BLOCKS;
        let last_usable = self.disk_blocks - 1 - COPY_BLOCKS;
        for place in [own, other, first_usable, last_usable] {
            header.extend(place.to_le_bytes());
        }
        header.extend(random_id(self.disk_id));
        header.extend(entries.to_le_bytes());
        header.extend((ENTRIES as u32).to_le_bytes());
        header.extend((ENTRY_BYTES as u32).to_le_bytes());
        header.extend(checksum(&[&self.entries()]).to_le_bytes());
        // Its own checksum counts as 0.
        let sum = checksum(&[&header]);
        header[16..20].copy_from_slice(&sum.to_le_bytes());
        header.resize(BLOCK, 0);
        header
    }
}

/// RFC 9562, version 4, in the order of the bytes that the table has.
fn random_id(mut id: [u8; 16]) -> [u8; 16] {
    id[7] = id[7] & 0x0F | 0x40;
    id[8] = id[8] & 0x3F | 0x80;
    id
}
