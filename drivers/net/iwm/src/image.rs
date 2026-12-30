//! Reads the file with the programs for the card. There are two: the first
//! measures the radio, and the second does the work.

use alloc::vec::Vec;
use evolos_intel_wifi::bytes::u32_at;
use evolos_intel_wifi::image::{
    CALIBRATION, DAMAGED, NEXT_PROCESSOR, PIECE, RADIO, UNKNOWN_VERSION, VERSION, program,
};

/// The messages of the card are only known for these versions.
const KNOWN_VERSIONS: [u32; 2] = [17, 29];

const FIRST_PIECE: u32 = 20;
const ABILITIES: u32 = 30;

/// Numbers of abilities.
const KNOWS_COUNTRY: u32 = 1;
const NAMES_QUEUES: u32 = 12;
const WATCHES_HEAT: u32 = 74;

#[derive(Default)]
pub struct Program<'a> {
    /// Each with its address in the card.
    pub pieces: Vec<(u32, &'a [u8])>,
    pub calibration: [u8; 8],
    is_complete: bool,
}

impl<'a> Program<'a> {
    fn add(&mut self, piece: &'a [u8]) -> Result<(), &'static str> {
        let address = u32_at(piece, 0).ok_or(DAMAGED)?;
        self.is_complete |= address == NEXT_PROCESSOR;
        if !self.is_complete && piece.len() > 4 {
            self.pieces.push((address, &piece[4..]));
        }
        Ok(())
    }
}

pub struct Image<'a> {
    pub first: Program<'a>,
    pub second: Program<'a>,
    /// The kind of radio, and its paths for sending and receiving.
    pub radio: u32,
    pub knows_country: bool,
    pub watches_heat: bool,
}

impl<'a> Image<'a> {
    pub fn read(file: &'a [u8]) -> Result<Image<'a>, &'static str> {
        let (mut first, mut second) = (Program::default(), Program::default());
        let (mut radio, mut version) = (0, 0);
        let mut abilities = Vec::new();
        for (kind, part) in program(file)? {
            let number = |offset| u32_at(part, offset).unwrap_or_default();
            match kind {
                PIECE => second.add(part)?,
                FIRST_PIECE => first.add(part)?,
                CALIBRATION => {
                    if let Some(values) = part.get(4..).and_then(|part| part.first_chunk()) {
                        match number(0) {
                            0 => second.calibration = *values,
                            1 => first.calibration = *values,
                            _ => {}
                        }
                    }
                }
                RADIO => radio = number(0),
                VERSION => version = number(0),
                ABILITIES => abilities.push((number(0), number(4))),
                _ => {}
            }
        }
        let can = |ability: u32| {
            let mut all = abilities.iter();
            all.any(|(index, bits)| *index == ability / 32 && bits >> (ability % 32) & 1 != 0)
        };
        if !KNOWN_VERSIONS.contains(&version) || !can(NAMES_QUEUES) {
            return Err(UNKNOWN_VERSION);
        }
        if first.pieces.is_empty() || second.pieces.is_empty() || radio == 0 {
            return Err(DAMAGED);
        }
        let (knows_country, watches_heat) = (can(KNOWS_COUNTRY), can(WATCHES_HEAT));
        Ok(Image {
            first,
            second,
            radio,
            knows_country,
            watches_heat,
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_intel_wifi::bytes::Bytes;
    use evolos_intel_wifi::fake::{file, part};

    /// Above this address, the card needs a hint to find the place.
    pub const FAR: u32 = 0x4_0000;
    /// Longer than what the card copies at once.
    pub const LONG: usize = 0x2_0000 + 5000;

    /// A made-up file with the parts the driver looks at.
    pub fn programs(version: u32) -> Vec<u8> {
        let piece = |kind, address: u32, data: &[u8]| {
            part(kind, &Bytes::default().u32(address).put(data).0)
        };
        let calibration = |program: u32, value| {
            part(
                CALIBRATION,
                &Bytes::default().u32(program).put(&[value; 8]).0,
            )
        };
        let ability =
            |index: u32, bits: u32| part(ABILITIES, &Bytes::default().all(&[index, bits]).0);
        let is_new = version == 29;
        file(&[
            piece(PIECE, 0x100, &[2; LONG]),
            piece(PIECE, FAR, &[3; 9]),
            piece(PIECE, NEXT_PROCESSOR, &[0; 4]),
            piece(PIECE, 0x100, &[9; 4]),
            piece(FIRST_PIECE, 0x100, &[1; 10]),
            piece(FIRST_PIECE, NEXT_PROCESSOR, &[0; 4]),
            calibration(0, 5),
            calibration(1, 6),
            part(RADIO, &0x0033_0024u32.to_le_bytes()),
            ability(0, 1 << 12 | u32::from(is_new) << 1),
            ability(2, u32::from(is_new) << 10),
            part(VERSION, &Bytes::default().all(&[version, 1, 0]).0),
        ])
    }

    #[test]
    fn both_programs_are_read() {
        let file = programs(29);
        let image = Image::read(&file).ok().unwrap();
        assert_eq!(image.first.pieces, [(0x100, &[1; 10][..])]);
        assert_eq!(
            image.second.pieces,
            [(0x100, &[2; LONG][..]), (FAR, &[3; 9])]
        );
        assert_eq!(
            (image.first.calibration, image.second.calibration),
            ([6; 8], [5; 8])
        );
        assert!(image.knows_country && image.watches_heat);
        let old = programs(17);
        let image = Image::read(&old).ok().unwrap();
        assert!(!image.knows_country && !image.watches_heat);
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let file = programs(17);
        assert_eq!(Image::read(&[]).err(), Some(DAMAGED));
        assert!(Image::read(&file[1..]).is_err());
        for length in (0..file.len()).rev().take(300) {
            assert!(Image::read(&file[..length]).is_err());
        }
        assert_eq!(Image::read(&programs(18)).err(), Some(UNKNOWN_VERSION));
    }
}
