//! A signed firmware as a file, for EvolOS to send it to devices.
//!
//! The file has [`MARK`], the length of the [`Offer`] in two bytes, the lower one
//! first, the offer and then the firmware.

use heapless::{String, Vec};

use crate::Offer;

pub const MARK: [u8; 8] = *b"EVOLOSF1";
/// Everything before the firmware is in the first bytes of the file.
pub const MAX_HEAD: usize = 512;
/// More than any chip that we know has room for.
pub const MAX_FIRMWARE: u32 = 4 << 20;

const LENGTH: usize = MARK.len() + 2;

/// What the beginning of a file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub offer: Offer,
    /// Where the firmware begins in the file.
    pub start: u32,
}

/// What comes before the firmware. `None` if the offer is longer than any can be.
pub fn head(offer: &Offer) -> Option<Vec<u8, MAX_HEAD>> {
    let mut content = [0; MAX_HEAD - LENGTH];
    let content = postcard::to_slice(offer, &mut content).ok()?;
    let mut head = Vec::new();
    head.extend_from_slice(&MARK).ok()?;
    let length = u16::try_from(content.len()).ok()?;
    head.extend_from_slice(&length.to_le_bytes()).ok()?;
    head.extend_from_slice(content).ok()?;
    Some(head)
}

/// Reads the beginning of a file that has so many bytes. It does not look at the
/// signature. `None` if the file is something else or not complete.
pub fn read_head(data: &[u8], file: u32) -> Option<Package> {
    let (length, rest) = data.strip_prefix(&MARK)?.split_first_chunk()?;
    let length = usize::from(u16::from_le_bytes(*length));
    if length > MAX_HEAD - LENGTH {
        return None;
    }
    let (offer, []) = postcard::take_from_bytes::<Offer>(rest.get(..length)?).ok()? else {
        return None;
    };
    let start = (LENGTH + length) as u32;
    let is_whole = start.checked_add(offer.firmware.length) == Some(file);
    let can_fit = (1..=MAX_FIRMWARE).contains(&offer.firmware.length);
    (is_whole && can_fit).then_some(Package { offer, start })
}

/// What the file for a chip is called on the stick of EvolOS, for example
/// `ESP32C3.EFW`. `None` if that is no name for a file.
pub fn file_name(chip: &str) -> Option<String<12>> {
    let mut name = String::new();
    for letter in chip.chars().filter(char::is_ascii_alphanumeric) {
        name.push(letter.to_ascii_uppercase()).ok()?;
    }
    if !(1..=8).contains(&name.len()) {
        return None;
    }
    name.push_str(".EFW").ok()?;
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Firmware, PublicKey};

    fn offer(length: u32) -> Offer {
        Offer {
            firmware: Firmware {
                chip: "ESP32-C3".try_into().unwrap(),
                version: "0.8.0".try_into().unwrap(),
                length,
                hash: [7; 32],
            },
            publisher: PublicKey([8; 32]),
            signature: [[9; 32]; 2],
        }
    }

    #[test]
    fn a_file_says_what_is_in_it() {
        let offer = offer(1000);
        let head = head(&offer).unwrap();
        let start = head.len() as u32;
        let package = Package { offer, start };
        assert_eq!(read_head(&head, start + 1000), Some(package.clone()));
        let mut more = head.clone();
        more.extend_from_slice(&[1; 100]).unwrap();
        assert_eq!(read_head(&more, start + 1000), Some(package));
        for file in [0, start, start + 999, start + 1001, u32::MAX] {
            assert_eq!(read_head(&head, file), None, "{file}");
        }
    }

    #[test]
    fn everything_else_is_no_package() {
        let head = head(&offer(1000)).unwrap();
        let file = head.len() as u32 + 1000;
        for end in 0..head.len() {
            assert_eq!(read_head(&head[..end], file), None, "{end}");
        }
        let mut other = head.clone();
        other[0] = b'X';
        assert_eq!(read_head(&other, file), None);
        let mut long = head.clone();
        (long[8], long[9]) = (0xFF, 0xFF);
        assert_eq!(read_head(&long, file), None);
        for length in [0, MAX_FIRMWARE + 1, u32::MAX] {
            let head = super::head(&offer(length)).unwrap();
            let file = length.saturating_add(head.len() as u32);
            assert_eq!(read_head(&head, file), None, "{length}");
        }
    }

    #[test]
    fn a_chip_has_one_file() {
        let name = |chip| file_name(chip).map(|name| name.as_str().to_owned());
        assert_eq!(name("ESP32-C3").as_deref(), Some("ESP32C3.EFW"));
        assert_eq!(name("ESP32").as_deref(), Some("ESP32.EFW"));
        assert_eq!(name("../a/b").as_deref(), Some("AB.EFW"));
        for chip in ["", "--", "a chip with a long name"] {
            assert_eq!(name(chip), None, "{chip}");
        }
    }
}
