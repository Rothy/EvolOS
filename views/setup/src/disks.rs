//! Which disk of this PC could hold EvolOS. Fixed rules decide, nobody else.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{DiskContent, DiskInfo};

use crate::size;

/// Leaves room for EvolOS and several language models of up to 4 GB each.
pub const LEAST: u64 = 32_000_000_000;

/// Bytes of the blocks that EvolOS can write.
const BLOCK: u32 = 512;

/// More than any PC has, and a limit for a storage that makes them up.
const MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// EvolOS started from it.
    Start,
    /// It is not inside the PC, or its driver cannot write.
    Outside,
    /// Its blocks have another size.
    Blocks,
    TooSmall,
    /// EvolOS can be installed there, and that erases it.
    Ready,
}

pub fn verdict(disk: &DiskInfo) -> Verdict {
    match disk.inside {
        _ if disk.is_start => Verdict::Start,
        None => Verdict::Outside,
        Some(inside) if inside.block != BLOCK => Verdict::Blocks,
        Some(_) if disk.bytes < LEAST => Verdict::TooSmall,
        Some(_) => Verdict::Ready,
    }
}

/// Why, in one sentence.
pub fn reason(disk: &DiskInfo) -> String {
    match (verdict(disk), disk.content) {
        (Verdict::Start, _) => "EvolOS started from here.".into(),
        (Verdict::Outside, _) => "This is not an NVMe disk inside the PC.".into(),
        (Verdict::Blocks, _) => "EvolOS cannot write to a disk of this kind yet.".into(),
        (Verdict::TooSmall, _) => format!("It is smaller than {}.", size(LEAST)),
        (Verdict::Ready, DiskContent::Windows) => "Windows is on it.".into(),
        (Verdict::Ready, DiskContent::Linux) => "Linux is on it.".into(),
        (Verdict::Ready, DiskContent::Data) => "There are files on it.".into(),
        (Verdict::Ready, DiskContent::Empty) => "It is empty.".into(),
        (Verdict::Ready, DiskContent::Unknown) => "EvolOS cannot read what is on it.".into(),
    }
}

/// Keeps one entry for each disk, in the order in which they were found.
pub fn found(disks: &mut Vec<DiskInfo>, disk: DiskInfo) {
    if let Some(known) = disks.iter_mut().find(|known| known.number == disk.number) {
        *known = disk;
    } else if disks.len() < MOST {
        disks.push(disk);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use evolos_protocol::InnerDisk;

    pub fn disk(number: u32, bytes: u64, content: DiskContent) -> DiskInfo {
        DiskInfo {
            number,
            name: format!("Disk {number}"),
            bytes,
            content,
            about: "2 partitions".into(),
            is_start: false,
            inside: Some(InnerDisk { number, block: 512 }),
        }
    }

    #[test]
    fn only_a_large_disk_inside_the_pc_is_ready() {
        use DiskContent::*;
        for content in [Unknown, Windows, Linux, Data, Empty] {
            for (bytes, expected) in [
                (0, Verdict::TooSmall),
                (LEAST - 1, Verdict::TooSmall),
                (LEAST, Verdict::Ready),
                (u64::MAX, Verdict::Ready),
            ] {
                let mut disk = disk(1, bytes, content);
                assert_eq!(verdict(&disk), expected);
                assert!(!reason(&disk).is_empty());
                for block in [0, 520, 4096, u32::MAX] {
                    disk.inside = Some(InnerDisk { number: 1, block });
                    assert_eq!(verdict(&disk), Verdict::Blocks);
                }
                disk.inside = None;
                assert_eq!(verdict(&disk), Verdict::Outside);
                disk.is_start = true;
                assert_eq!(verdict(&disk), Verdict::Start);
            }
        }
    }

    #[test]
    fn every_disk_is_listed_once() {
        let mut disks = Vec::new();
        for number in 0..1000 {
            found(&mut disks, disk(number, 1, DiskContent::Unknown));
        }
        found(&mut disks, disk(3, 2, DiskContent::Empty));
        assert_eq!(disks.len(), MOST);
        assert_eq!(disks[3].bytes, 2);
    }
}
