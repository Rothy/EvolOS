//! Finds the disk inside the PC that EvolOS started from. Its driver only lets
//! this service read it, until the manager opens it.

use alloc::{collections::BTreeMap, vec::Vec};
use evolos_protocol::{ChosenDisk, SavedFiles};

use crate::partitions::Partition;

struct Candidate {
    chosen: ChosenDisk,
    /// The random number and the first block of each partition.
    partitions: Vec<([u8; 16], u64)>,
    was_asked_for: bool,
}

#[derive(Default)]
pub struct StartDisk {
    candidates: BTreeMap<u32, Candidate>,
}

impl StartDisk {
    pub fn add(&mut self, disk: u32, chosen: ChosenDisk, partitions: &[Partition]) {
        let partitions = partitions.iter().map(|it| (it.id, it.start)).collect();
        let candidate = Candidate {
            chosen,
            partitions,
            was_asked_for: false,
        };
        self.candidates.insert(disk, candidate);
    }

    pub fn remove(&mut self, disk: u32) {
        self.candidates.remove(&disk);
    }

    /// The disk to open, only once. `None` if two could be meant.
    pub fn next(&mut self, files: &SavedFiles) -> Option<ChosenDisk> {
        let place = (files.partition?, files.start);
        let all = self.candidates.values_mut();
        let mut fitting = all.filter(|it| it.partitions.contains(&place));
        let candidate = fitting.next().filter(|it| !it.was_asked_for)?;
        if fitting.next().is_some() {
            return None;
        }
        candidate.was_asked_for = true;
        Some(candidate.chosen.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::partitions::{Kind, Partition};

    const FILES: SavedFiles = SavedFiles {
        id: [1; 16],
        start: 2048,
        partition: Some([7; 16]),
    };

    fn partition(id: u8, start: u64) -> Partition {
        Partition {
            kind: Kind::Efi,
            is_active: false,
            start,
            blocks: 5000,
            id: [id; 16],
        }
    }

    fn chosen(number: u32) -> ChosenDisk {
        ChosenDisk {
            number,
            bytes: 1 << 40,
            name: "disk".into(),
        }
    }

    #[test]
    fn only_the_disk_with_exactly_this_partition_is_opened() {
        let mut disks = StartDisk::default();
        disks.add(1, chosen(11), &[partition(6, 2048), partition(7, 4096)]);
        disks.add(2, chosen(12), &[]);
        assert_eq!(disks.next(&FILES), None);
        disks.add(3, chosen(13), &[partition(6, 34), partition(7, 2048)]);
        let from_a_stick = SavedFiles {
            partition: None,
            ..FILES
        };
        assert_eq!(disks.next(&from_a_stick), None);
        assert_eq!(disks.next(&FILES), Some(chosen(13)));
        assert_eq!(disks.next(&FILES), None, "asked already");
        disks.remove(3);
        disks.add(4, chosen(1), &[partition(7, 2048)]);
        assert_eq!(disks.next(&FILES), Some(chosen(1)), "the driver is back");
    }

    #[test]
    fn a_copy_of_the_disk_is_not_opened() {
        let mut disks = StartDisk::default();
        disks.add(1, chosen(11), &[partition(7, 2048)]);
        disks.add(2, chosen(12), &[partition(7, 2048)]);
        assert_eq!(disks.next(&FILES), None);
        disks.remove(1);
        assert_eq!(disks.next(&FILES), Some(chosen(12)));
    }
}
