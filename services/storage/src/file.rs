//! Reads and writes a file with two copies of its content, so that a power cut at any
//! moment leaves one complete copy.

use alloc::vec::Vec;
use evolos_saved::{BLOCK, FOLDER, Id, Layout, Record, blocks};

use crate::fat::{self, Disk, MANY, Place};

pub struct SavedFile {
    layout: Layout,
    place: Place,
    /// Which half holds the newest copy.
    half: usize,
    newest: Record,
}

impl SavedFile {
    /// `None` if this is not the stick with this number.
    pub fn open(disk: &mut impl Disk, start: u64, id: &Id, layout: Layout) -> Option<Self> {
        let place = fat::find(disk, start, &["EVOLOS", FOLDER], layout.name)?;
        if place.bytes as usize != layout.bytes() {
            return None;
        }
        let copies =
            [0, 1].map(|half| read(disk, &place, layout, half).filter(|copy| copy.id == *id));
        let copies = copies.into_iter().enumerate();
        let (half, newest) = copies
            .filter_map(|(half, copy)| Some((half, copy?)))
            .max_by_key(|(_, copy)| copy.counter)?;
        Some(SavedFile {
            layout,
            place,
            half,
            newest,
        })
    }

    pub fn content(&self) -> &[u8] {
        &self.newest.content
    }

    /// Writes over the older copy and checks the result.
    pub fn save(&mut self, disk: &mut impl Disk, content: Vec<u8>) -> Option<()> {
        let half = 1 - self.half;
        let record = Record {
            id: self.newest.id,
            counter: self.newest.counter.checked_add(1)?,
            content,
        };
        let (data, first) = (
            record.write(self.layout.most)?,
            first_block(self.layout, half),
        );
        for (index, count) in pieces(&self.place, first, data.len() / BLOCK) {
            let part = &data[index * BLOCK..(index + count) * BLOCK];
            disk.write_many(self.place.block(first + index)?, part)?;
        }
        disk.flush()?;
        if read(disk, &self.place, self.layout, half)? != record {
            return None;
        }
        self.half = half;
        self.newest = record;
        Some(())
    }
}

fn first_block(layout: Layout, half: usize) -> usize {
    half * layout.half / BLOCK
}

/// Splits blocks of a file into pieces that lie in a row on the disk. Each is
/// a place behind `first` and a count.
fn pieces(place: &Place, first: usize, count: usize) -> Vec<(usize, usize)> {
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

fn read(disk: &mut impl Disk, place: &Place, layout: Layout, half: usize) -> Option<Record> {
    let first = first_block(layout, half);
    let mut data = disk.read(place.block(first)?)?;
    let count = blocks(&data, layout.most)?;
    data.reserve_exact((count - 1) * BLOCK);
    for (index, count) in pieces(place, first + 1, count - 1) {
        data.extend(disk.read_many(place.block(first + 1 + index)?, count)?);
    }
    Record::read(&data, layout.most)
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
