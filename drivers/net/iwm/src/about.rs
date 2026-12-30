//! What the card says about itself: its address and its channels.

use alloc::{string::String, vec::Vec};
use evolos_intel_wifi::bytes::{Bytes, u16_at};
use evolos_intel_wifi::station::LAST_OF_LOW_BAND;

/// The sections, and the places in them in units of 2 bytes.
const HARDWARE: u16 = 0;
const SOFTWARE: u16 = 1;
const CHANNELS: u16 = 8;
const ADDRESS: usize = 0x15;
const ABILITIES: usize = 2;
const CHANNELS_IN_SOFTWARE: usize = 0x20;

/// More than any section has.
const LENGTH: u16 = 2048;

const HAS_LOW_BAND: u16 = 1 << 0;
const HAS_HIGH_BAND: u16 = 1 << 1;
const IS_USABLE: u16 = 1 << 0;

pub struct About {
    pub address: [u8; 6],
    pub channels: Vec<u8>,
}

/// All channels, in the order in which the card lists them.
fn all_channels() -> impl Iterator<Item = u8> {
    (1..=14)
        .chain((36..=64).step_by(4))
        .chain((100..=144).step_by(4))
        .chain((149..=165).step_by(4))
}

fn ask(section: u16) -> Vec<u8> {
    let command = Bytes::default().u16(0).u16(section);
    command.u16(0).u16(LENGTH).0
}

/// The content of a section, from the answer of the card.
fn content(answer: &[u8]) -> Option<&[u8]> {
    let (start, length) = (u16_at(answer, 0)?, u16_at(answer, 2)?);
    let is_fine = start == 0 && u16_at(answer, 6)? == 0;
    answer.get(8..)?.get(..length.into()).filter(|_| is_fine)
}

fn address(hardware: &[u8]) -> Option<[u8; 6]> {
    let [b, a, d, c, f, e] = *hardware.get(2 * ADDRESS..)?.first_chunk()?;
    let address = [a, b, c, d, e, f];
    (address[0] & 1 == 0 && address != [0; 6]).then_some(address)
}

fn usable(list: &[u8], abilities: u16) -> Vec<u8> {
    let flags = list.as_chunks::<2>().0.iter().copied();
    all_channels()
        .zip(flags.map(u16::from_le_bytes))
        .filter(|(channel, flags)| {
            let band = match *channel <= LAST_OF_LOW_BAND {
                true => HAS_LOW_BAND,
                false => HAS_HIGH_BAND,
            };
            flags & IS_USABLE != 0 && abilities & band != 0
        })
        .map(|(channel, _)| channel)
        .collect()
}

impl About {
    /// `command` gives a command and returns the answer.
    pub fn read(
        has_channel_section: bool,
        mut command: impl FnMut(&[u8]) -> Result<Vec<u8>, String>,
    ) -> Result<About, String> {
        let mut section = |section| {
            let answer = command(&ask(section))?;
            let content = content(&answer).ok_or("says nothing about itself")?;
            Ok::<Vec<u8>, String>(content.into())
        };
        let address = address(&section(HARDWARE)?).ok_or("has no address")?;
        let software = section(SOFTWARE)?;
        let abilities = u16_at(&software, 2 * ABILITIES).unwrap_or(0);
        let channels = match has_channel_section {
            true => usable(&section(CHANNELS)?, abilities),
            false => {
                let list = software.get(2 * CHANNELS_IN_SOFTWARE..);
                usable(list.unwrap_or_default(), abilities)
            }
        };
        match channels.is_empty() {
            true => Err("has no channel".into()),
            false => Ok(About { address, channels }),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_intel_wifi::fake::OWN;

    /// What a made-up card answers.
    pub fn answer(question: &[u8], has_channel_section: bool) -> Vec<u8> {
        assert_eq!((question.len(), question[0], question[1]), (8, 0, 0));
        let section = u16_at(question, 2).unwrap();
        let channels = [1u16; 39].map(u16::to_le_bytes).concat();
        let content = match section {
            HARDWARE => {
                let [a, b, c, d, e, f] = OWN;
                Bytes::default()
                    .until(42)
                    .put(&[b, a, d, c, f, e])
                    .until(100)
            }
            SOFTWARE => {
                let software = Bytes::default().until(4).u16(3).until(64);
                match has_channel_section {
                    true => software,
                    false => software.put(&channels),
                }
            }
            CHANNELS if has_channel_section => Bytes::default().put(&channels),
            _ => return Bytes::default().u16(0).u16(0).u16(section).u16(1).0,
        };
        let head = Bytes::default().u16(0).u16(content.0.len() as u16);
        head.u16(section).u16(0).put(&content.0).0
    }

    #[test]
    fn a_card_says_what_it_is() {
        for has_section in [false, true] {
            let about = About::read(has_section, |question| Ok(answer(question, has_section)));
            let about = about.ok().unwrap();
            assert_eq!(about.address, OWN);
            assert_eq!(about.channels, all_channels().collect::<Vec<_>>());
        }
        let wrong = About::read(true, |question| Ok(answer(question, false)));
        assert_eq!(wrong.err().unwrap(), "says nothing about itself");
        for length in 0..60 {
            let short = About::read(false, |question| {
                let mut answer = answer(question, false);
                answer.truncate(length);
                Ok(answer)
            });
            assert!(short.is_err());
        }
    }

    #[test]
    fn channels_have_their_places_in_the_list() {
        let all: Vec<u8> = all_channels().collect();
        assert_eq!(all.len(), 39);
        assert_eq!((all[13], all[14], all[21], all[22]), (14, 36, 64, 100));
        assert_eq!((all[33], all[34], all[38]), (144, 149, 165));
        let mut flags = [0u16; 39];
        (flags[0], flags[1], flags[14]) = (0x0f01, 0x0f00, 1);
        let list = flags.map(u16::to_le_bytes).concat();
        assert_eq!(usable(&list, HAS_LOW_BAND | HAS_HIGH_BAND), [1, 36]);
        assert_eq!(usable(&list, HAS_LOW_BAND), [1]);
        assert_eq!(usable(&list, HAS_HIGH_BAND), [36]);
        assert!(usable(&list, 0).is_empty());
    }

    #[test]
    fn an_address_has_its_bytes_in_pairs() {
        let mut section = [0; 60];
        assert_eq!(address(&section), None);
        section[42..48].copy_from_slice(&[0x11, 0x3c, 0x33, 0x22, 0x55, 0x44]);
        assert_eq!(
            address(&section),
            Some([0x3c, 0x11, 0x22, 0x33, 0x44, 0x55])
        );
        assert_eq!(address(&section[..47]), None);
        section[43] = 0x01;
        assert_eq!(address(&section), None, "it is for groups");
    }
}
