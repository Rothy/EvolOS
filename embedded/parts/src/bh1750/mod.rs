//! The BH1750 for light.

use embedded_hal::i2c::I2c;

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x23;

const ON: u8 = 0x01;
/// Again and again, in steps of about one lux.
const MEASURE: u8 = 0x10;

pub fn start(bus: &mut impl I2c) -> Result<(), Gone> {
    bus.write(ADDRESS, &[ON])?;
    bus.write(ADDRESS, &[MEASURE])?;
    Ok(())
}

pub fn read(bus: &mut impl I2c) -> Result<[Value; 1], Gone> {
    let mut data = [0; 2];
    bus.read(ADDRESS, &mut data)?;
    Ok([Value {
        what: "light",
        unit: "lx",
        // 1.2 counts are one lux.
        thousandths: i32::from(u16::from_be_bytes(data)) * 2500 / 3,
    }])
}
