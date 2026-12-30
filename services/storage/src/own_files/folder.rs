//! Reads what is in a folder, with the names that a person gave.
//! Sources: Microsoft FAT32 File System Specification, version 1.03, and
//! Microsoft exFAT file system specification, sections 6 and 7.

use alloc::{string::String, vec, vec::Vec};

use super::volume::{Kind, Part, Place, Reading, Volume};
use crate::fat::{
    Disk, ENTRY, IS_FOLDER, IS_LONG_NAME, IS_VOLUME, WAS_REMOVED, checksum, long, units_of, word,
    written_name_of,
};

/// Nobody has more in one folder, and FAT32 allows no more.
const MAX_FOLDER: u64 = 65_536 * ENTRY as u64;
/// Hidden, or a part of the system.
const IS_HIDDEN: u8 = 0x02 | 0x04;
/// The part of a long name in FAT32 that comes first is the last one.
const IS_LAST_PART: u8 = 0x40;
/// Letters in such a part, and parts of the longest name.
const PART: usize = 13;
const MOST_PARTS: usize = 20;
/// Letters in a part of a name in exFAT.
const EX_PART: usize = 15;
/// The kinds of entries in exFAT.
const EX_FILE: u8 = 0x85;
const EX_PLACE: u8 = 0xC0;
const EX_NAME: u8 = 0xC1;

#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub is_folder: bool,
    pub place: Place,
}

/// A folder on its way.
pub struct Folder {
    kind: Kind,
    reading: Reading,
    at: u64,
    name: LongName,
    file: ExFile,
}

/// What came before the entry in FAT32 that it belongs to.
#[derive(Default)]
struct LongName {
    units: Vec<u16>,
    checksum: u8,
    /// Parts that are missing.
    missing: usize,
}

/// What came before in exFAT, where a file has several entries.
#[derive(Default)]
struct ExFile {
    attributes: u8,
    /// Entries that are missing.
    missing: u8,
    units: Vec<u16>,
    letters: usize,
    place: Option<Place>,
}

pub enum Step {
    Items(Vec<Item>),
    End,
}

impl Folder {
    pub fn top(volume: Volume) -> Self {
        let place = Place {
            first: volume.top,
            bytes: MAX_FOLDER,
            is_in_row: false,
        };
        Folder::new(volume, place)
    }

    pub fn new(volume: Volume, mut place: Place) -> Self {
        // FAT32 does not say how long a folder is.
        if volume.kind == Kind::Fat32 {
            place.bytes = MAX_FOLDER;
        }
        place.bytes = place.bytes.min(MAX_FOLDER);
        Folder {
            kind: volume.kind,
            reading: Reading::new(volume, place),
            at: 0,
            name: LongName::default(),
            file: ExFile::default(),
        }
    }

    /// The next files and folders without hidden ones. `None` if the disk does
    /// not answer, and then the next call tries the same again.
    pub fn next(&mut self, disk: &mut impl Disk) -> Option<Step> {
        let data = match self.reading.read(disk, self.at)? {
            Part::Data(data) => data,
            Part::End => return Some(Step::End),
            Part::NotYet => return Some(Step::Items(Vec::new())),
        };
        self.at += data.len() as u64;
        let mut items = Vec::new();
        for entry in data.as_chunks::<ENTRY>().0 {
            if entry[0] == 0 {
                self.at = u64::MAX;
                break;
            }
            items.extend(match self.kind {
                Kind::Fat32 => self.name.take(entry),
                Kind::ExFat => self.file.take(entry),
            });
        }
        Some(Step::Items(items))
    }
}

impl LongName {
    fn take(&mut self, entry: &[u8; ENTRY]) -> Option<Item> {
        if entry[11] == IS_LONG_NAME && entry[0] != WAS_REMOVED {
            self.add(entry);
            return None;
        }
        let long = core::mem::take(self);
        let attributes = entry[11];
        // Each folder has an entry for itself and one for the folder around it.
        let is_way_back = entry[0] == b'.';
        if entry[0] == WAS_REMOVED || is_way_back || attributes & (IS_VOLUME | IS_HIDDEN) != 0 {
            return None;
        }
        let is_whole = long.missing == 0 && !long.units.is_empty();
        let name = if is_whole && long.checksum == checksum(entry) {
            let units = long.units.split(|unit| *unit == 0).next()?;
            String::from_utf16_lossy(units)
        } else {
            written_name_of(entry)
        };
        Some(Item {
            name,
            is_folder: attributes & IS_FOLDER != 0,
            place: Place {
                first: u32::from(word(entry, 20)?) << 16 | u32::from(word(entry, 26)?),
                bytes: long_of(entry, 28)?,
                is_in_row: false,
            },
        })
    }

    fn add(&mut self, entry: &[u8; ENTRY]) {
        let number = usize::from(entry[0] & !IS_LAST_PART);
        if entry[0] & IS_LAST_PART != 0 && (1..=MOST_PARTS).contains(&number) {
            *self = LongName {
                units: vec![0; number * PART],
                checksum: entry[13],
                missing: number,
            };
        } else if number == 0 || number != self.missing || entry[13] != self.checksum {
            *self = LongName::default();
            return;
        }
        let place = (number - 1) * PART;
        for (unit, new) in self.units[place..].iter_mut().zip(units_of(entry)) {
            *unit = new;
        }
        self.missing -= 1;
    }
}

fn long_of(entry: &[u8], place: usize) -> Option<u64> {
    long(entry, place).map(u64::from)
}

impl ExFile {
    fn take(&mut self, entry: &[u8; ENTRY]) -> Option<Item> {
        if entry[0] == EX_FILE {
            *self = ExFile {
                attributes: entry[4],
                missing: entry[1],
                ..ExFile::default()
            };
            return None;
        }
        if self.missing == 0 {
            return None;
        }
        self.missing -= 1;
        match entry[0] {
            EX_PLACE => {
                self.letters = entry[3].into();
                self.place = Some(Place {
                    first: long(entry, 20)?,
                    bytes: long_of(entry, 24)? | long_of(entry, 28)? << 32,
                    is_in_row: entry[1] & 2 != 0,
                });
            }
            EX_NAME => {
                let units = entry[2..].as_chunks::<2>().0.iter();
                let room = self.letters.saturating_sub(self.units.len()).min(EX_PART);
                let units = units.map(|unit| u16::from_le_bytes(*unit));
                self.units.extend(units.take(room));
            }
            // Something else is there, so the file was not written to its end.
            kind if kind & 0xC0 != 0xC0 => {
                *self = ExFile::default();
                return None;
            }
            _ => {}
        }
        if self.missing > 0 {
            return None;
        }
        let file = core::mem::take(self);
        let is_whole = !file.units.is_empty() && file.units.len() == file.letters;
        let place = file.place.filter(|_| is_whole)?;
        (file.attributes & IS_HIDDEN == 0).then(|| Item {
            name: String::from_utf16_lossy(&file.units),
            is_folder: file.attributes & IS_FOLDER != 0,
            place,
        })
    }
}
