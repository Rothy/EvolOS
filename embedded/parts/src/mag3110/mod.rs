//! The MAG3110 for magnetic fields.

use embedded_hal::i2c::I2c;

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x0E;
pub const WHO_AM_I: u8 = 0x07;
pub const IDENTITY: u8 = 0xC4;

const VALUES: u8 = 0x01;
const CONTROL_1: u8 = 0x10;
const CONTROL_2: u8 = 0x11;
const STANDBY: u8 = 0;
/// Ten times a second, each from 128 measurements.
const MEASURE: u8 = 0x18 | 0x01;
/// Recovers by itself after a strong magnet.
const RECOVER: u8 = 0x80;

pub fn start(bus: &mut impl I2c) -> Result<(), Gone> {
    for setting in [
        [CONTROL_1, STANDBY],
        [CONTROL_2, RECOVER],
        [CONTROL_1, MEASURE],
    ] {
        bus.write(ADDRESS, &setting)?;
    }
    Ok(())
}

pub fn read(bus: &mut impl I2c) -> Result<[Value; 3], Gone> {
    let mut data = [0; 6];
    bus.write_read(ADDRESS, &[VALUES], &mut data)?;
    let value = |what, at: usize| Value {
        what,
        unit: "µT",
        // Ten counts are one microtesla.
        thousandths: i32::from(i16::from_be_bytes([data[at], data[at + 1]])) * 100,
    };
    Ok([
        value("magnetism x", 0),
        value("magnetism y", 2),
        value("magnetism z", 4),
    ])
}
