//! The FBM320 for air pressure.

use embedded_hal::i2c::I2c;

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x6D;
pub const WHO_AM_I: u8 = 0x6B;
pub const IDENTITY: u8 = 0x42;

const RESET: [u8; 2] = [0xE0, 0xB6];
const MEASURE: u8 = 0xF4;
const TEMPERATURE: u8 = 0x2E;
/// The most exact one. Takes 11 ms.
const PRESSURE: u8 = 0xF4;
const RESULT: u8 = 0xF6;
const CALIBRATION: [(u8, usize); 3] = [(0xAA, 18), (0xD0, 1), (0xF1, 1)];

/// The part measures only one thing at a time, and nobody waits for it. So
/// each call takes a result and asks for the other one.
pub enum Sensor {
    /// It needs 15 ms.
    Starting,
    Temperature(Calibration),
    Pressure(Calibration, i64),
}

impl Sensor {
    pub fn start(bus: &mut impl I2c) -> Self {
        // It starts again at once and does not acknowledge that.
        let _ = bus.write(ADDRESS, &RESET);
        Self::Starting
    }

    /// Something new comes with every second call.
    pub fn read(&mut self, bus: &mut impl I2c) -> Result<Option<[Value; 2]>, Gone> {
        let (next, measure, values) = match self {
            Self::Starting => (Self::Temperature(calibration(bus)?), TEMPERATURE, None),
            Self::Temperature(own) => (Self::Pressure(*own, result(bus)?), PRESSURE, None),
            Self::Pressure(own, temperature) => {
                let values = own.values(*temperature, result(bus)?).ok_or(Gone)?;
                (Self::Temperature(*own), TEMPERATURE, Some(values))
            }
        };
        bus.write(ADDRESS, &[MEASURE, measure])?;
        *self = next;
        Ok(values)
    }
}

fn result(bus: &mut impl I2c) -> Result<i64, Gone> {
    let mut data = [0; 3];
    bus.write_read(ADDRESS, &[RESULT], &mut data)?;
    let [a, b, c] = data;
    Ok(i64::from(u32::from_be_bytes([0, a, b, c])))
}

/// The numbers C0 to C12 of the manufacturer.
#[derive(Clone, Copy)]
pub struct Calibration([i64; 13]);

/// Only right after the reset.
fn calibration(bus: &mut impl I2c) -> Result<Calibration, Gone> {
    let mut version = [0];
    bus.write_read(ADDRESS, &[MEASURE], &mut version)?;
    // The first version starts with another value and calculates in another way.
    if version[0] >> 6 == 0 {
        return Err(Gone);
    }
    let mut data = [0; 20];
    let mut rest = &mut data[..];
    for (register, length) in CALIBRATION {
        let (part, after) = rest.split_at_mut(length);
        bus.write_read(ADDRESS, &[register], part)?;
        rest = after;
    }
    Ok(Calibration::new(&data))
}

impl Calibration {
    fn new(data: &[u8; 20]) -> Self {
        let r = |at: usize| i64::from(u16::from_be_bytes([data[2 * at], data[2 * at + 1]]));
        Self([
            r(0) >> 4,
            (r(1) >> 8) << 3 | r(2) & 7,
            (r(1) & 0xFF) << 1 | r(4) & 1,
            r(2) >> 3,
            r(3) << 2 | r(0) & 3,
            r(4) >> 1,
            r(5) >> 3,
            r(6) << 3 | r(5) & 7,
            r(7) >> 3,
            r(8) >> 2,
            (r(9) >> 8) << 2 | r(8) & 3,
            r(9) & 0xFF,
            (r(0) & 0x0C) << 1 | r(7) & 7,
        ])
    }

    /// The formula of the manufacturer, in steps with the same rounding. `None`
    /// if the temperature makes no sense. That also keeps the numbers small.
    fn values(&self, temperature: i64, pressure: i64) -> Option<[Value; 2]> {
        const MIDDLE: i64 = 1 << 23;
        let c = &self.0;
        let warm = ((temperature - MIDDLE) >> 4) + (c[0] << 4);
        let change = (((c[1] + 4459) * warm) >> 1)
            + (((((c[2] - 256) * warm) >> 14) * warm) >> 4)
            + (((((c[3] * warm) >> 18) * warm) >> 18) * warm);
        // In hundredths of a degree.
        let degrees = ((2500 << 15) - change) >> 15;
        if !(-10_000..20_000).contains(&degrees) {
            return None;
        }

        let warm = change >> 12;
        let zero = (((c[5] - 4443) * warm + ((((c[6] * warm) >> 16) * warm) >> 2)) >> 10)
            + ((c[4] + 120_586) << 4);
        let bend = ((((c[9] * warm) >> 17) * warm) >> 12) - (((c[8] + 7180) * warm) >> 10);
        let slope = c[7] + 166_426;
        let size = bend.abs();
        let part = (size >> 11) * slope + (((size & 0x7FF) * slope) >> 11);
        let slope = slope + ((if bend > 0 { part } else { -part }) >> 11);

        let raw = (pressure - MIDDLE - zero) >> 3;
        let raw = ((slope >> 11) * raw + (((slope & 0x7FF) * raw) >> 11)) >> 10;
        let factor = ((1 << 21) + c[12] * warm) >> 3;
        let curve = ((((factor * c[10]) >> 17) * raw) >> 2)
            + (((((factor * c[11]) >> 15) * raw) >> 18) * raw);
        let pascal = (curve >> 15) + raw + 100_000;

        let short = |value: i64| value.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        Some([
            Value {
                what: "pressure",
                unit: "hPa",
                thousandths: short(pascal * 10),
            },
            Value {
                what: "temperature",
                unit: "°C",
                thousandths: short(degrees * 10),
            },
        ])
    }
}
