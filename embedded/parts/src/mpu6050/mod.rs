//! The MPU6050 for movement.

use embedded_hal::i2c::I2c;

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x68;
pub const WHO_AM_I: u8 = 0x75;
pub const IDENTITY: u8 = 0x68;

const POWER: u8 = 0x6B;
const ROTATION_RANGE: u8 = 0x1B;
const ACCELERATION_RANGE: u8 = 0x1C;
/// Acceleration, then the temperature of the chip, then rotation.
const VALUES: u8 = 0x3B;

/// Awake, and with the smallest ranges: 2 g and 250 degrees a second.
pub fn start(bus: &mut impl I2c) -> Result<(), Gone> {
    for register in [POWER, ROTATION_RANGE, ACCELERATION_RANGE] {
        bus.write(ADDRESS, &[register, 0])?;
    }
    Ok(())
}

pub fn read(bus: &mut impl I2c) -> Result<[Value; 6], Gone> {
    let mut data = [0; 14];
    bus.write_read(ADDRESS, &[VALUES], &mut data)?;
    let word = |at: usize| i32::from(i16::from_be_bytes([data[at], data[at + 1]]));
    let acceleration = |what, at| Value {
        what,
        unit: "g",
        thousandths: word(at) * 1000 / 16_384,
    };
    let rotation = |what, at| Value {
        what,
        unit: "°/s",
        thousandths: word(at) * 1000 / 131,
    };
    Ok([
        acceleration("acceleration x", 0),
        acceleration("acceleration y", 2),
        acceleration("acceleration z", 4),
        rotation("rotation x", 8),
        rotation("rotation y", 10),
        rotation("rotation z", 12),
    ])
}
