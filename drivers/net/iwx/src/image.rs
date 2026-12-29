//! Reads the files with the program for the card and its extra settings. Both
//! are lists of parts, each with a type and a length.

use crate::bytes::{u16_at, u32_at};
use alloc::vec::Vec;

const MAGIC: u32 = 0x0a4c_5749;
const HEADER: usize = 88;
/// The messages of the card are only known for this version.
const KNOWN_VERSION: u32 = 77;

const PIECE: u32 = 19;
const CALIBRATION: u32 = 22;
const RADIO: u32 = 23;
const VERSION: u32 = 36;
const LOADER: u32 = 52;
const HARDWARE: u32 = 58;
const EXTRA_FOR: u32 = 64;

/// Marks between the pieces, in the place of an address.
const NEXT_PROCESSOR: u32 = 0xffff_cccc;
const NEXT_IS_SWAPPED: u32 = 0xaaaa_bbbb;
const OLD_MARK: u32 = 0xdddd_eeee;

/// The table in the memory of the card has room for so many pieces.
pub const MAX_PIECES: usize = 64;

const DAMAGED: &str = "has a program that is damaged";

/// The program for the card.
#[derive(Default)]
pub struct Image<'a> {
    pub radio_processor: Vec<&'a [u8]>,
    pub main_processor: Vec<&'a [u8]>,
    pub swapped: Vec<&'a [u8]>,
    /// Starts the program on the new cards. Empty for the others.
    pub loader: &'a [u8],
    /// The kind of radio, and its paths for sending and receiving.
    pub radio: u32,
    pub calibration: [u8; 8],
}

/// The parts of a file. It ends early if a part is longer than the file.
fn parts(mut data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    core::iter::from_fn(move || {
        let (kind, length) = (u32_at(data, 0)?, u32_at(data, 4)? as usize);
        let part = data[8..].get(..length)?;
        let next = 8 + length.next_multiple_of(4);
        data = data.get(next..).unwrap_or_default();
        Some((kind, part))
    })
}

impl<'a> Image<'a> {
    pub fn read(file: &'a [u8]) -> Result<Image<'a>, &'static str> {
        if u32_at(file, 0) != Some(0) || u32_at(file, 4) != Some(MAGIC) {
            return Err(DAMAGED);
        }
        let mut image = Image::default();
        let (mut marks, mut version) = (0, 0);
        for (kind, part) in parts(file.get(HEADER..).unwrap_or_default()) {
            match kind {
                PIECE => match u32_at(part, 0).ok_or(DAMAGED)? {
                    NEXT_PROCESSOR | NEXT_IS_SWAPPED => marks += 1,
                    _ => match marks {
                        0 => image.radio_processor.push(&part[4..]),
                        1 => image.main_processor.push(&part[4..]),
                        _ => image.swapped.push(&part[4..]),
                    },
                },
                CALIBRATION => {
                    if let Some(values) = part.get(4..).and_then(|part| part.first_chunk()) {
                        image.calibration = *values;
                    }
                }
                RADIO => image.radio = u32_at(part, 0).unwrap_or_default(),
                VERSION => version = u32_at(part, 0).unwrap_or_default(),
                LOADER => image.loader = part,
                _ => {}
            }
        }
        if version != KNOWN_VERSION {
            return Err("has a program of a version that EvolOS does not know");
        }
        let groups = [
            &image.radio_processor,
            &image.main_processor,
            &image.swapped,
        ];
        let is_whole = groups[..2].iter().all(|group| !group.is_empty())
            && groups.iter().all(|group| group.len() <= MAX_PIECES)
            && image.radio != 0;
        match is_whole {
            true => Ok(image),
            false => Err(DAMAGED),
        }
    }

    pub fn pieces(&self) -> impl Iterator<Item = &'a [u8]> {
        let first = self.radio_processor.iter().chain(&self.main_processor);
        first.chain(&self.swapped).copied()
    }

    pub fn sending_paths(&self) -> u8 {
        (self.radio >> 16 & 0xf) as u8
    }

    pub fn receiving_paths(&self) -> u8 {
        (self.radio >> 20 & 0xf) as u8
    }
}

/// The extra settings for one card, in pieces that belong together.
pub fn extra(file: &[u8], card: [u32; 3], kind: u16, radio: u16) -> Option<Vec<&[u8]>> {
    let mut found = Vec::new();
    let (mut is_card, mut is_kind) = (false, false);
    for (part_kind, part) in parts(file) {
        match part_kind {
            EXTRA_FOR => {
                if is_kind && !found.is_empty() {
                    break;
                }
                found.clear();
                is_kind = false;
                is_card = [0, 4, 8].map(|offset| u32_at(part, offset)) == card.map(Some);
            }
            HARDWARE if is_card => {
                is_kind |= u16_at(part, 0) == Some(kind) && u16_at(part, 2) == Some(radio);
            }
            PIECE if is_card && u32_at(part, 0).is_some_and(|mark| mark != OLD_MARK) => {
                found.push(&part[4..]);
            }
            _ => {}
        }
    }
    (is_kind && !found.is_empty()).then_some(found)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::bytes::Bytes;

    pub fn part(kind: u32, data: &[u8]) -> Vec<u8> {
        let bytes = Bytes::default().u32(kind).u32(data.len() as u32).put(data);
        let length = bytes.0.len().next_multiple_of(4);
        bytes.until(length).0
    }

    fn piece(address: u32, data: &[u8]) -> Vec<u8> {
        part(PIECE, &Bytes::default().u32(address).put(data).0)
    }

    /// A made-up program with the parts the driver looks at.
    pub fn program(is_new: bool) -> Vec<u8> {
        let header = Bytes::default().u32(0).u32(MAGIC);
        let mut parts = vec![
            header.until(HEADER).0,
            piece(0x100, &[1; 10]),
            piece(NEXT_PROCESSOR, &[]),
            piece(0x200, &[2; 5000]),
            piece(0x300, &[3; 8]),
            piece(NEXT_IS_SWAPPED, &[]),
            piece(0x400, &[4; 100]),
            part(CALIBRATION, &[0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]),
            part(RADIO, &0x0033_0018u32.to_le_bytes()),
            part(0x0100_0008, &[9; 7]),
            part(VERSION, &Bytes::default().all(&[77, 1, 0]).0),
        ];
        if is_new {
            parts.push(part(LOADER, &[5; 20]));
        }
        parts.concat()
    }

    pub const CARD: [u32; 3] = [7, 8, 9];

    /// Made-up extra settings for [`CARD`], among those for other cards.
    pub fn settings(kind: u16, radio: u16) -> Vec<u8> {
        let card = |card: [u32; 3]| part(EXTRA_FOR, &Bytes::default().all(&card).0);
        let hardware = |kind| part(HARDWARE, &Bytes::default().u16(kind).u16(radio).0);
        let parts = [
            card([1, 1, 1]),
            hardware(kind),
            piece(0, &[1; 4]),
            card(CARD),
            hardware(kind + 1),
            piece(0, &[2; 4]),
            card(CARD),
            hardware(kind + 1),
            hardware(kind),
            piece(OLD_MARK, &[]),
            piece(0, &[3; 4]),
            piece(0, &[4; 6]),
            card([2, 2, 2]),
            hardware(kind),
            piece(0, &[5; 4]),
        ];
        parts.concat()
    }

    #[test]
    fn a_program_is_read() {
        let file = program(true);
        let image = Image::read(&file).ok().unwrap();
        assert_eq!(image.radio_processor, [[1; 10]]);
        assert_eq!(image.main_processor, [&[2; 5000][..], &[3; 8]]);
        assert_eq!(image.swapped, [[4; 100]]);
        assert_eq!(image.loader, [5; 20]);
        assert_eq!(image.calibration, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!((image.sending_paths(), image.receiving_paths()), (3, 3));
        assert_eq!(image.pieces().count(), 4);
    }

    #[test]
    fn a_damaged_program_is_refused() {
        let file = program(false);
        assert!(Image::read(&[]).is_err());
        assert!(Image::read(&file[1..]).is_err());
        for length in 0..file.len() {
            assert!(Image::read(&file[..length]).is_err());
        }
        let mut other = file.clone();
        let version = other.len() - 12;
        other[version] = 78;
        assert!(Image::read(&other).is_err());
    }

    #[test]
    fn extra_settings_are_found() {
        let file = settings(0x42, 0x10d);
        let found = extra(&file, CARD, 0x42, 0x10d).unwrap();
        assert_eq!(found, [&[3; 4][..], &[4; 6]]);
        assert_eq!(extra(&file, [1, 1, 1], 0x42, 0x10d).unwrap(), [[1; 4]]);
        assert_eq!(extra(&file, [2, 2, 2], 0x42, 0x10d).unwrap(), [[5; 4]]);
        assert!(extra(&file, [3, 3, 3], 0x42, 0x10d).is_none());
        assert!(extra(&file, CARD, 0x42, 0x10c).is_none());
        for length in 0..file.len() {
            let _ = extra(&file[..length], CARD, 0x42, 0x10d);
        }
    }
}
