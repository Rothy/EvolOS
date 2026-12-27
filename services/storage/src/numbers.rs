//! Several drivers lend disks, and each counts its own.

use alloc::{collections::BTreeMap, vec::Vec};
use evolos_protocol::BlockEvent;

use crate::MAX_DISKS;

/// Gives each disk of each driver a number that is never used again.
#[derive(Default)]
pub struct Numbers {
    /// The driver and its number for the disk, by the own number.
    disks: BTreeMap<u32, (usize, u32)>,
    last: u32,
}

impl Numbers {
    /// The same event with the own number. `None` if it makes no sense.
    pub fn translate(&mut self, driver: usize, event: BlockEvent) -> Option<BlockEvent> {
        match event {
            BlockEvent::Disk {
                disk,
                blocks,
                name,
                read_only,
                inside,
            } => {
                if self.disks.len() == MAX_DISKS || self.own(driver, disk).is_some() {
                    return None;
                }
                self.last += 1;
                self.disks.insert(self.last, (driver, disk));
                let disk = self.last;
                Some(BlockEvent::Disk {
                    disk,
                    blocks,
                    name,
                    read_only,
                    inside,
                })
            }
            BlockEvent::Gone { disk } => {
                let disk = self.own(driver, disk)?;
                self.disks.remove(&disk);
                Some(BlockEvent::Gone { disk })
            }
            _ => None,
        }
    }

    fn own(&self, driver: usize, disk: u32) -> Option<u32> {
        let mut disks = self.disks.iter();
        let (own, _) = disks.find(|(_, known)| **known == (driver, disk))?;
        Some(*own)
    }

    /// The driver and its number for the disk.
    pub fn find(&self, own: u32) -> Option<(usize, u32)> {
        self.disks.get(&own).copied()
    }

    /// Returns what the end of a driver means.
    pub fn lose(&mut self, driver: usize) -> Vec<BlockEvent> {
        let lost = self.disks.extract_if(.., |_, disk| disk.0 == driver);
        lost.map(|(disk, _)| BlockEvent::Gone { disk }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(disk: u32) -> BlockEvent {
        BlockEvent::Disk {
            disk,
            blocks: 5,
            name: "a".into(),
            read_only: true,
            inside: None,
        }
    }

    #[test]
    fn two_drivers_can_use_the_same_number() {
        let mut numbers = Numbers::default();
        assert_eq!(numbers.translate(1, disk(1)), Some(disk(1)));
        assert_eq!(numbers.translate(2, disk(1)), Some(disk(2)));
        assert_eq!(numbers.translate(2, disk(7)), Some(disk(3)));
        assert_eq!(numbers.translate(2, disk(7)), None, "known already");
        assert_eq!(numbers.find(2), Some((2, 1)));

        let gone = |disk| BlockEvent::Gone { disk };
        assert_eq!(numbers.translate(1, gone(7)), None);
        assert_eq!(numbers.translate(2, gone(1)), Some(gone(2)));
        assert_eq!(numbers.translate(2, disk(1)), Some(disk(4)), "a new one");
        assert_eq!(numbers.lose(2), [gone(3), gone(4)]);
        assert_eq!((numbers.find(3), numbers.find(1)), (None, Some((1, 1))));
        assert_eq!(numbers.translate(1, BlockEvent::Done), None);
    }

    #[test]
    fn a_driver_cannot_fill_the_memory() {
        let mut numbers = Numbers::default();
        for number in 0..10_000 {
            numbers.translate(1, disk(number));
        }
        assert_eq!(numbers.disks.len(), MAX_DISKS);
    }
}
