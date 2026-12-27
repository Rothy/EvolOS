//! Which disk of this PC could hold EvolOS. Fixed rules decide, nobody else.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{DiskContent, DiskInfo};

use crate::size;

/// Leaves room for EvolOS and several language models of up to 4 GB each.
const LEAST: u64 = 32_000_000_000;

/// More than any PC has, and a limit for a storage that makes them up.
const MOST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// EvolOS started from it.
    Start,
    /// It is known to be empty and it is large enough.
    Suitable,
    TooSmall,
    /// Installing would erase what is there.
    HasData,
    Unknown,
}

pub fn verdict(disk: &DiskInfo) -> Verdict {
    match disk.content {
        _ if disk.is_start => Verdict::Start,
        DiskContent::Unknown => Verdict::Unknown,
        DiskContent::Windows | DiskContent::Linux | DiskContent::Data => Verdict::HasData,
        DiskContent::Empty if disk.bytes < LEAST => Verdict::TooSmall,
        DiskContent::Empty => Verdict::Suitable,
    }
}

/// Why, in one sentence.
pub fn reason(disk: &DiskInfo) -> String {
    let holds = |what: &str| format!("Holds {what}. Installing would erase it.");
    match (verdict(disk), disk.content) {
        (Verdict::Start, _) => "EvolOS started from here.".into(),
        (Verdict::Suitable, _) => "Empty and large enough.".into(),
        (Verdict::TooSmall, _) => format!("Empty, but smaller than {}.", size(LEAST)),
        (Verdict::HasData, DiskContent::Windows) => holds("Windows"),
        (Verdict::HasData, DiskContent::Linux) => holds("Linux"),
        (Verdict::HasData, _) => holds("data"),
        (Verdict::Unknown, _) => "EvolOS cannot read it, so it may hold something.".into(),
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
    fn only_an_empty_disk_is_suitable() {
        const LARGE: u64 = 500_000_000_000;
        use DiskContent::*;
        for (content, expected) in [
            (Unknown, Verdict::Unknown),
            (Windows, Verdict::HasData),
            (Linux, Verdict::HasData),
            (Data, Verdict::HasData),
            (Empty, Verdict::Suitable),
        ] {
            let mut disk = disk(1, LARGE, content);
            assert_eq!(verdict(&disk), expected);
            assert!(!reason(&disk).is_empty());
            disk.bytes = u64::MAX;
            assert_eq!(verdict(&disk), expected);
            disk.bytes = LEAST - 1;
            assert_ne!(verdict(&disk), Verdict::Suitable);
            (disk.bytes, disk.is_start) = (LARGE, true);
            assert_eq!(verdict(&disk), Verdict::Start);
        }
        assert_eq!(verdict(&disk(1, LEAST, Empty)), Verdict::Suitable);
        assert_eq!(verdict(&disk(1, 0, Empty)), Verdict::TooSmall);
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
