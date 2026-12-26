//! What a file with a firmware says about itself. The formats are
//! `esp_image_header_t` and `esp_app_desc_t` in ESP-IDF.

use evolos_device::Firmware;
use sha2::{Digest, Sha256};

const IMAGE: u8 = 0xE9;
const DESCRIPTION: [u8; 4] = 0xABCD_5432_u32.to_le_bytes();
/// The numbers of the chips, and their names as a device says them.
const CHIPS: [(u16, &str); 2] = [(0, "ESP32"), (5, "ESP32-C3")];

/// The description for a file that `python tools/embedded.py CHIP --save FILE`
/// made.
pub fn firmware(file: &[u8]) -> Result<Firmware, String> {
    let wrong = || String::from("This file is no firmware for a device.");
    let description = file.get(32..32 + 80).ok_or_else(wrong)?;
    if file[0] != IMAGE || description[..4] != DESCRIPTION {
        return Err(wrong());
    }
    let chip = u16::from_le_bytes([file[12], file[13]]);
    let (_, chip) = CHIPS
        .iter()
        .find(|(number, _)| *number == chip)
        .ok_or("This firmware is for an unknown chip.")?;
    let version = description[16..48].split(|&byte| byte == 0).next();
    let version = version
        .and_then(|version| str::from_utf8(version).ok())
        .ok_or_else(wrong)?;
    Ok(Firmware {
        chip: (*chip).try_into().map_err(|_| wrong())?,
        version: version
            .try_into()
            .map_err(|_| "The version of this firmware is too long.")?,
        length: file.len().try_into().map_err(|_| wrong())?,
        hash: Sha256::digest(file).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Vec<u8> {
        let mut file = vec![0; 300];
        file[0] = IMAGE;
        file[12] = 5;
        file[32..36].copy_from_slice(&DESCRIPTION);
        file[48..53].copy_from_slice(b"0.2.0");
        file
    }

    #[test]
    fn a_file_says_what_it_is() {
        let firmware = firmware(&file()).unwrap();
        assert_eq!(firmware.chip, "ESP32-C3");
        assert_eq!(firmware.version, "0.2.0");
        assert_eq!(firmware.length, 300);
    }

    #[test]
    fn other_files_are_refused() {
        for (index, value) in [(0, 0), (12, 99), (32, 0), (48, 0xFF)] {
            let mut other = file();
            other[index] = value;
            assert!(firmware(&other).is_err(), "{index}");
        }
        for length in 0..112 {
            assert!(firmware(&file()[..length]).is_err(), "{length}");
        }
    }
}
