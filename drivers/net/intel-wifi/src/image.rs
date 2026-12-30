//! The files with the programs for the cards. They are lists of parts, each
//! with a type and a length.

use crate::bytes::u32_at;

pub(crate) const MAGIC: u32 = 0x0a4c_5749;
pub(crate) const HEADER: usize = 88;

/// A piece of the program with its address in the card.
pub const PIECE: u32 = 19;
pub const CALIBRATION: u32 = 22;
/// The kind of radio, and its paths for sending and receiving.
pub const RADIO: u32 = 23;
pub const VERSION: u32 = 36;

/// Marks the place between the programs of two processors.
pub const NEXT_PROCESSOR: u32 = 0xffff_cccc;

pub const DAMAGED: &str = "has a program that is damaged";
pub const UNKNOWN_VERSION: &str = "has a program of a version that EvolOS does not know";

/// The parts of a list. It ends early if a part is longer than the rest.
pub fn parts(mut data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    core::iter::from_fn(move || {
        let (kind, length) = (u32_at(data, 0)?, u32_at(data, 4)? as usize);
        let part = data[8..].get(..length)?;
        let next = 8 + length.next_multiple_of(4);
        data = data.get(next..).unwrap_or_default();
        Some((kind, part))
    })
}

/// The parts of a file with a program.
pub fn program(file: &[u8]) -> Result<impl Iterator<Item = (u32, &[u8])>, &'static str> {
    if u32_at(file, 0) != Some(0) || u32_at(file, 4) != Some(MAGIC) {
        return Err(DAMAGED);
    }
    Ok(parts(file.get(HEADER..).unwrap_or_default()))
}

/// The paths to the antennas for sending, one bit for each.
pub fn sending_paths(radio: u32) -> u8 {
    (radio >> 16 & 0xf) as u8
}

pub fn receiving_paths(radio: u32) -> u8 {
    (radio >> 20 & 0xf) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{file, part};

    #[test]
    fn a_file_has_its_parts() {
        let whole = file(&[part(1, b"one"), part(2, b""), part(3, b"four")]);
        let read = |file: &[u8]| program(file).map(|parts| parts.count());
        assert_eq!(read(&whole), Ok(3));
        let last = program(&whole).ok().and_then(Iterator::last);
        assert_eq!(last, Some((3, &b"four"[..])));
        assert_eq!(read(&whole[..whole.len() - 1]), Ok(2));
        assert_eq!(read(&whole[..8]), Ok(0));
        assert_eq!(read(&whole[1..]), Err(DAMAGED));
        assert_eq!(read(&[]), Err(DAMAGED));
        let huge = [&3u32.to_le_bytes()[..], &[0xff; 4]].concat();
        assert_eq!(parts(&huge).count(), 0);
        assert_eq!(
            (sending_paths(0x0021_0000), receiving_paths(0x0021_0000)),
            (1, 2)
        );
    }
}
