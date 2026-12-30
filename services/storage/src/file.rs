//! Reads and writes what is kept twice, so that a power cut at any moment
//! leaves one complete copy.

use alloc::vec::Vec;
use evolos_saved::{BLOCK, FOLDER, Id, Layout, Record, blocks};

use crate::fat::{self, Disk, MANY, Place};

/// Where two copies of the same are in a file.
#[derive(Clone, Copy)]
pub struct Copies {
    /// First block of each.
    pub first: [usize; 2],
    /// Most bytes that one can hold.
    pub most: usize,
}

impl From<Layout> for Copies {
    fn from(layout: Layout) -> Self {
        Copies {
            first: [0, layout.half / BLOCK],
            most: layout.most,
        }
    }
}

impl Copies {
    /// Also returns which one it is.
    pub fn newest(
        self,
        disk: &mut impl Disk,
        place: &Place,
        is_good: impl Fn(&Record) -> bool,
    ) -> Option<(usize, Record)> {
        let copies = [0, 1].map(|half| self.read(disk, place, half));
        let copies = copies.into_iter().enumerate();
        copies
            .filter_map(|(half, copy)| Some((half, copy.filter(&is_good)?)))
            .max_by_key(|(_, copy)| copy.counter)
    }

    fn read(self, disk: &mut impl Disk, place: &Place, half: usize) -> Option<Record> {
        let first = self.first[half];
        let mut data = disk.read(place.block(first)?)?;
        let count = blocks(&data, self.most)?;
        data.reserve_exact((count - 1) * BLOCK);
        for (index, count) in pieces(place, first + 1, count - 1) {
            data.extend(disk.read_many(place.block(first + 1 + index)?, count)?);
        }
        Record::read(&data, self.most)
    }

    /// Checks the result.
    pub fn write(
        self,
        disk: &mut impl Disk,
        place: &Place,
        half: usize,
        record: &Record,
    ) -> Option<()> {
        let (data, first) = (record.write(self.most)?, self.first[half]);
        for (index, count) in pieces(place, first, data.len() / BLOCK) {
            let part = &data[index * BLOCK..(index + count) * BLOCK];
            disk.write_many(place.block(first + index)?, part)?;
        }
        disk.flush()?;
        (self.read(disk, place, half)? == *record).then_some(())
    }
}

/// Splits blocks of a file into pieces that lie in a row on the disk. Each is
/// a place behind `first` and a count.
pub fn pieces(place: &Place, first: usize, count: usize) -> Vec<(usize, usize)> {
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for index in 0..count {
        let block = |index: usize| place.block(first + index);
        let follows = index > 0 && block(index) == block(index - 1).map(|before| before + 1);
        match pieces.last_mut() {
            Some((_, count)) if follows && *count < MANY => *count += 1,
            _ => pieces.push((index, 1)),
        }
    }
    pieces
}

pub struct SavedFile {
    copies: Copies,
    place: Place,
    /// Which half holds the newest copy.
    half: usize,
    newest: Record,
    /// A write failed, and nobody knows how much of it is in the other half. The next
    /// start may take that for the newest one.
    is_unsure: bool,
}

impl SavedFile {
    /// `None` if this is not the stick with this number.
    pub fn open(disk: &mut impl Disk, start: u64, id: &Id, layout: Layout) -> Option<Self> {
        let place = fat::find(disk, start, &["EVOLOS", FOLDER], layout.name)?;
        if place.bytes as usize != layout.bytes() {
            return None;
        }
        let copies = Copies::from(layout);
        let (half, newest) = copies.newest(disk, &place, |copy| copy.id == *id)?;
        Some(SavedFile {
            copies,
            place,
            half,
            newest,
            is_unsure: false,
        })
    }

    pub fn content(&self) -> &[u8] {
        &self.newest.content
    }

    /// Whether this is what the next start finds.
    pub fn has(&self, content: &[u8]) -> bool {
        !self.is_unsure && self.newest.content == content
    }

    /// Writes over the older copy and checks the result.
    pub fn save(&mut self, disk: &mut impl Disk, content: Vec<u8>) -> Option<()> {
        let half = 1 - self.half;
        let record = Record {
            id: self.newest.id,
            counter: self.newest.counter.checked_add(1)?,
            content,
        };
        self.is_unsure = true;
        self.copies.write(disk, &self.place, half, &record)?;
        self.is_unsure = false;
        self.half = half;
        self.newest = record;
        Some(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fat::tests::{START, Stick, find_settings, stick};
    use alloc::vec;
    use evolos_saved::SETTINGS;

    pub const ID: Id = *b"0123456789abcdef";

    /// As the boot part leaves it.
    pub fn new_stick() -> Stick {
        let mut stick = stick(SETTINGS.bytes() as u32);
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        let block = find_settings(&mut stick).unwrap().block(0).unwrap();
        stick
            .write(block, &record.write(SETTINGS.most).unwrap())
            .unwrap();
        stick.writes = 0;
        stick
    }

    fn open(stick: &mut Stick) -> Option<SavedFile> {
        SavedFile::open(stick, START, &ID, SETTINGS)
    }

    #[test]
    fn the_newest_copy_counts() {
        let mut stick = new_stick();
        for length in [0, 5, 2000, 100, 100] {
            let mut file = open(&mut stick).unwrap();
            let content = vec![length as u8; length];
            file.save(&mut stick, content.clone()).unwrap();
            assert_eq!(file.content(), content);
            assert_eq!(open(&mut stick).unwrap().content(), content);
        }
        assert_eq!(stick.flushes, 5);
    }

    #[test]
    fn a_power_cut_at_any_moment_leaves_the_last_settings() {
        let mut stick = new_stick();
        let mut file = open(&mut stick).unwrap();
        file.save(&mut stick, vec![1; 3000]).unwrap();
        file.save(&mut stick, vec![2; 3000]).unwrap();
        for writes in 0..6 {
            let mut cut = stick.clone();
            cut.writes_left = Some(writes);
            assert!(
                open(&mut cut)
                    .unwrap()
                    .save(&mut cut, vec![3; 3000])
                    .is_none()
            );
            cut.writes_left = None;
            let mut file = open(&mut cut).unwrap();
            assert_eq!(file.content(), [2; 3000], "after {writes}");
            file.save(&mut cut, vec![4; 10]).unwrap();
            assert_eq!(open(&mut cut).unwrap().content(), [4; 10]);
        }
    }

    #[test]
    fn other_files_stay_as_they_are() {
        let mut stick = new_stick();
        let place = find_settings(&mut stick).unwrap();
        let before = stick.blocks.clone();
        let mut file = open(&mut stick).unwrap();
        for _ in 0..3 {
            file.save(&mut stick, vec![7; 16 << 10]).unwrap();
        }
        let own: Vec<u64> = (0..2048).map(|index| place.block(index).unwrap()).collect();
        for (block, data) in &stick.blocks {
            assert!(own.contains(block) || before.get(block) == Some(data));
        }
    }

    #[test]
    fn another_stick_is_never_written() {
        let mut stick = new_stick();
        assert!(SavedFile::open(&mut stick, START, b"another stick...", SETTINGS).is_none());
        assert!(open(&mut crate::fat::tests::stick(SETTINGS.bytes() as u32)).is_none());
        assert!(open(&mut crate::fat::tests::stick(3000)).is_none());
        assert_eq!(stick.writes, 0);
    }

    #[test]
    fn a_stick_that_loses_data_is_noticed() {
        struct Liar(Stick);
        impl Disk for Liar {
            fn read(&mut self, block: u64) -> Option<Vec<u8>> {
                self.0.read(block)
            }
            fn write(&mut self, _: u64, _: &[u8]) -> Option<()> {
                Some(())
            }
            fn flush(&mut self) -> Option<()> {
                Some(())
            }
        }
        let mut liar = Liar(new_stick());
        let mut file = SavedFile::open(&mut liar, START, &ID, SETTINGS).unwrap();
        assert!(file.save(&mut liar, vec![1]).is_none());
        assert_eq!(file.content(), []);
    }
}
