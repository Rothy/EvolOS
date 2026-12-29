//! What a device finds out for a person who has an unknown board on the table.
//!
//! Any device can be this helper, without a description. It only measures and
//! listens. Nothing here lets a pin drive something.

use heapless::Vec;
use serde::{Deserialize, Serialize};

/// The wire for measuring, on a board that serves as the helper.
pub const MEASURING_PIN: u8 = 3;
/// The wire for listening.
pub const LISTENING_PIN: u8 = 4;

/// The resistor between the contact and [`MEASURING_PIN`], in ohms.
pub const ABOVE: u32 = 100_000;
/// The resistor between [`MEASURING_PIN`] and the ground, in ohms.
pub const BELOW: u32 = 22_000;

/// A pin measures no more than this, in millivolts. From the data sheet of the
/// ESP32-C3, "ADC Calibration Results", for the widest range.
pub const MOST_MILLIVOLTS: u16 = 2500;

/// Characters of a serial port in one answer.
pub const HEARD_PART: usize = 512;

/// The usual speeds of serial ports, in bits per second.
pub const SPEEDS: [u32; 10] = [
    9600, 19_200, 38_400, 57_600, 74_880, 115_200, 230_400, 460_800, 921_600, 1_500_000,
];

/// Measured at the pin, many times within a moment, in millivolts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voltage {
    pub low: u16,
    pub mean: u16,
    pub high: u16,
}

impl Voltage {
    /// What is at the contact, in front of the two resistors.
    pub fn at_contact(self) -> Contact {
        let there = |here: u16| u32::from(here) * (ABOVE + BELOW) / BELOW;
        Contact {
            low: there(self.low),
            mean: there(self.mean),
            high: there(self.high),
            is_more: self.high >= MOST_MILLIVOLTS,
        }
    }
}

/// In millivolts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contact {
    pub low: u32,
    pub mean: u32,
    pub high: u32,
    /// The voltage can be higher than what was measured.
    pub is_more: bool,
}

/// Which pin listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ear {
    pub pin: u8,
    /// One of [`SPEEDS`]. `None` lets the device find it out.
    pub speed: Option<u32>,
}

/// What a serial port said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    /// `None` until the device found it out.
    pub speed: Option<u32>,
    /// The number of the first character here. It is higher than what was asked
    /// for if the device had no more room for the ones before.
    pub start: u32,
    pub text: Vec<u8, HEARD_PART>,
    /// How often something arrived that is no character at this speed.
    pub faults: u32,
}

/// Text from an unknown device. It can hold anything, so only letters, tabs and
/// new lines are left.
pub fn readable(text: &[u8]) -> impl Iterator<Item = char> {
    text.iter().filter_map(|&byte| match byte {
        b'\n' | b'\t' | b' '..=b'~' => Some(char::from(byte)),
        b'\r' => None,
        _ => Some('·'),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_contact(millivolts: u16) -> Contact {
        let (low, mean, high) = (millivolts, millivolts, millivolts);
        Voltage { low, mean, high }.at_contact()
    }

    #[test]
    fn the_resistors_count() {
        assert_eq!(at_contact(0).mean, 0);
        // 3.3 V and 12 V, as the resistors divide them.
        assert_eq!(at_contact(595).mean, 3299);
        assert_eq!(at_contact(2164).mean, 12_000);
        assert!(!at_contact(2164).is_more);
        assert!(at_contact(MOST_MILLIVOLTS).is_more);
    }

    #[test]
    fn a_supply_of_24_volts_hurts_no_pin() {
        // The pin takes 3.6 V. What is more flows through the large resistor,
        // and that is less than a fifth of a milliampere.
        let microamperes = (24_000 - 3600) * 1000 / ABOVE;
        assert!(microamperes < 250, "{microamperes}");
    }
}
