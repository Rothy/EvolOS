//! For which devices without a driver a person can build one: for all of them
//! except the few that could take the data, the picture or the PC itself along.

use super::Device;
use crate::hardware::needs_driver;

const INTEL: u16 = 0x8086;
const AMD: u16 = 0x1022;

/// `screen` is the address of the graphics that shows the picture. Without one,
/// every graphics could be it.
pub fn is_offered(device: &Device, screen: Option<u32>) -> bool {
    let slot = device.address >> 11;
    let is_part_of_intel = |place| device.vendor == INTEL && slot == place;
    let is_kept = match (device.class >> 16, device.class >> 8 & 0xFF) {
        // Disks. A card reader can hold the one inside a small PC.
        (0x01, _) | (0x08, 0x05) | (0x0C, 0x02 | 0x04) => true,
        (0x03, _) => screen.is_none_or(|screen| screen == device.address),
        // They reach the memory modules, the voltages and the fans.
        (0x0C, 0x05 | 0x07) => true,
        // The chip with the firmware.
        (0x0C, 0x80) => is_part_of_intel(0x1F),
        // The management engine.
        (0x07, 0x80) => is_part_of_intel(0x16),
        // The limits for power and temperature.
        (0x11, 0x80) => is_part_of_intel(0x04),
        // The security processor.
        (0x10, _) => device.vendor == AMD,
        _ => false,
    };
    needs_driver(device.class) && !is_kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(vendor: u16, slot: u32, class: u32) -> Device {
        Device {
            address: slot << 11,
            vendor,
            device: 1,
            class,
            revision: 0,
            subsystem: None,
        }
    }

    #[test]
    fn every_kind_is_offered_unless_a_mistake_reaches_too_far() {
        for class in [
            0x00_0000, 0x00_FF00, 0x02_0000, 0x02_8000, 0x04_0300, 0x04_8000, 0x07_0002, 0x07_8000,
            0x09_0000, 0x0C_0010, 0x0C_0320, 0x0C_0340, 0x0C_8000, 0x0D_1100, 0x10_8000, 0x11_8000,
            0x12_0000, 0xFF_0000,
        ] {
            assert!(is_offered(&device(INTEL, 5, class), None), "{class:06x}");
        }
        for class in [
            0x01_0601, 0x01_0802, 0x03_0000, 0x05_8000, 0x06_0400, 0x08_0501, 0x08_8000, 0x0B_4000,
            0x0C_0400, 0x0C_0500, 0x0C_0701,
        ] {
            assert!(!is_offered(&device(INTEL, 5, class), None), "{class:06x}");
        }
    }

    #[test]
    fn parts_that_keep_the_pc_running_are_not_offered() {
        for (vendor, slot, class) in [
            (INTEL, 0x1F, 0x0C_8000),
            (INTEL, 0x16, 0x07_8000),
            (INTEL, 0x04, 0x11_8000),
            (AMD, 0x42, 0x10_8000),
        ] {
            assert!(!is_offered(&device(vendor, slot, class), None));
            let other = device(0x10EC, slot, class);
            assert!(is_offered(&other, None), "of another maker");
        }
    }

    #[test]
    fn only_graphics_without_the_picture_are_offered() {
        let screen = device(INTEL, 2, 0x03_0000);
        let second = device(0x10DE, 0x20, 0x03_0200);
        for (known, offers) in [(None, false), (Some(screen.address), true)] {
            assert!(!is_offered(&screen, known));
            assert_eq!(is_offered(&second, known), offers);
        }
    }
}
