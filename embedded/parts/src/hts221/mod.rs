//! The HTS221 for temperature and humidity.

use embedded_hal::i2c::I2c;

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x5F;
pub const WHO_AM_I: u8 = 0x0F;
pub const IDENTITY: u8 = 0xBC;

const CONTROL: u8 = 0x20;
/// On, a value changes only when it was read whole, one measurement a second.
const ON: u8 = 0x80 | 0x04 | 0x01;
const STATUS: u8 = 0x27;
/// New values for both are there.
const READY: u8 = 0b11;
const VALUES: u8 = 0x28;
const CALIBRATION: u8 = 0x30;
/// Added to a register to read the following ones too.
const SEVERAL: u8 = 0x80;

/// In thousandths of a degree Celsius and of a percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub temperature: i32,
    pub humidity: i32,
}

impl Measured {
    pub fn values(&self) -> [Value; 2] {
        [
            Value {
                what: "temperature",
                unit: "°C",
                thousandths: self.temperature,
            },
            Value {
                what: "humidity",
                unit: "%",
                thousandths: self.humidity,
            },
        ]
    }
}

/// Two points that the manufacturer measured. The values are between or
/// beyond them on a straight line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    raw: [i32; 2],
    value: [i32; 2],
}

impl Line {
    fn at(&self, raw: i16) -> i32 {
        let [from, to] = self.raw;
        let [low, high] = self.value.map(i64::from);
        let part = i64::from(i32::from(raw) - from);
        (low + part * (high - low) / i64::from(to - from)) as i32
    }
}

pub struct Sensor {
    temperature: Line,
    humidity: Line,
}

impl Sensor {
    /// Fails also if the calibration makes no sense.
    pub fn start(bus: &mut impl I2c) -> Result<Self, Gone> {
        let mut data = [0; 16];
        bus.write_read(ADDRESS, &[CALIBRATION | SEVERAL], &mut data)?;
        let sensor = Self::calibrated(&data).ok_or(Gone)?;
        bus.write(ADDRESS, &[CONTROL, ON])?;
        Ok(sensor)
    }

    fn calibrated(data: &[u8; 16]) -> Option<Self> {
        let word = |at: usize| i32::from(i16::from_le_bytes([data[at], data[at + 1]]));
        // In eighths of a degree. The two highest bits are in another register.
        let degrees = |low: u8, high: u8| (i32::from(high & 0b11) << 8 | i32::from(low)) * 125;
        // In halves of a percent.
        let percent = |half: u8| i32::from(half) * 500;
        let temperature = Line {
            raw: [word(12), word(14)],
            value: [degrees(data[2], data[5]), degrees(data[3], data[5] >> 2)],
        };
        let humidity = Line {
            raw: [word(6), word(10)],
            value: [percent(data[0]), percent(data[1])],
        };
        let usable = |line: &Line| line.raw[0] != line.raw[1];
        (usable(&temperature) && usable(&humidity)).then_some(Self {
            temperature,
            humidity,
        })
    }

    /// `None` if the part has nothing new.
    pub fn read(&self, bus: &mut impl I2c) -> Result<Option<Measured>, Gone> {
        let mut status = [0];
        bus.write_read(ADDRESS, &[STATUS], &mut status)?;
        if status[0] & READY != READY {
            return Ok(None);
        }
        let mut data = [0; 4];
        bus.write_read(ADDRESS, &[VALUES | SEVERAL], &mut data)?;
        let [a, b, c, d] = data;
        Ok(Some(Measured {
            temperature: self.temperature.at(i16::from_le_bytes([c, d])),
            humidity: self
                .humidity
                .at(i16::from_le_bytes([a, b]))
                .clamp(0, 100_000),
        }))
    }
}
