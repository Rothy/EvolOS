//! Finds the parts on a bus and reads them.
//!
//! A driver knows neither the chip nor the board. Values are thousandths of
//! the usual unit, because small chips count in whole numbers.
#![cfg_attr(not(test), no_std)]

pub mod bh1750;
pub mod fbm320;
pub mod hts221;
pub mod mag3110;
pub mod mpu6050;
pub mod ssd1306;

use core::fmt;

use embedded_hal::i2c::{Error, ErrorKind, I2c};
use heapless::Vec;

/// What is known about a part before anybody talks to it.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    pub name: &'static str,
    pub address: u8,
    /// A register that only says what the part is, and what it says there.
    pub identity: Option<(u8, u8)>,
}

/// The sources are in the `SOURCES.md` next to each driver. The screen shows
/// the first values in this order.
pub const KNOWN: [Known; 6] = [
    Known {
        name: "HTS221",
        address: hts221::ADDRESS,
        identity: Some((hts221::WHO_AM_I, hts221::IDENTITY)),
    },
    Known {
        name: "BH1750",
        address: bh1750::ADDRESS,
        identity: None,
    },
    Known {
        name: "FBM320",
        address: fbm320::ADDRESS,
        identity: Some((fbm320::WHO_AM_I, fbm320::IDENTITY)),
    },
    Known {
        name: "MPU6050",
        address: mpu6050::ADDRESS,
        identity: Some((mpu6050::WHO_AM_I, mpu6050::IDENTITY)),
    },
    Known {
        name: "MAG3110",
        address: mag3110::ADDRESS,
        identity: Some((mag3110::WHO_AM_I, mag3110::IDENTITY)),
    },
    Known {
        name: "SSD1306",
        address: ssd1306::ADDRESS,
        identity: None,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    /// The part said its own number.
    Certain,
    /// Something answers at the address, but the part has no number.
    Likely,
}

/// Looks for known parts only, and only by reading. Asking every address could
/// disturb a part that nobody knows. If the bus itself does not work, it stops
/// at once, because each try can take long.
pub fn search(bus: &mut impl I2c) -> impl Iterator<Item = (&'static Known, Sure)> {
    let tries = KNOWN.iter().map_while(|known| {
        let mut answer = [0];
        let result = match known.identity {
            Some((register, _)) => bus.write_read(known.address, &[register], &mut answer),
            None => bus.read(known.address, &mut answer),
        };
        let sure = match (result, known.identity) {
            (Ok(()), None) => Some(Sure::Likely),
            (Ok(()), Some((_, own))) => (answer[0] == own).then_some(Sure::Certain),
            (Err(error), _) => match error.kind() {
                ErrorKind::NoAcknowledge(_) => None,
                _ => return None,
            },
        };
        Some(sure.map(|sure| (known, sure)))
    });
    tries.flatten()
}

/// Something that a part measured, in thousandths of the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub what: &'static str,
    pub unit: &'static str,
    pub thousandths: i32,
}

/// With one digit after the point.
impl fmt::Display for Value {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rounded = (self.thousandths.unsigned_abs() + 50) / 100;
        let minus = if self.thousandths < 0 && rounded > 0 {
            "-"
        } else {
            ""
        };
        let (whole, tenth) = (rounded / 10, rounded % 10);
        write!(to, "{minus}{whole}.{tenth} {}", self.unit)
    }
}

/// The most values of one part.
pub const MAX_VALUES: usize = 8;
pub type Values = Vec<Value, MAX_VALUES>;

/// A part no longer answers, or not in a way that the driver understands.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone;

impl<E: Error> From<E> for Gone {
    fn from(_: E) -> Self {
        Self
    }
}

enum Driver {
    Hts221(hts221::Sensor),
    Bh1750,
    Fbm320(fbm320::Sensor),
    Mpu6050,
    Mag3110,
    Ssd1306,
}

impl Driver {
    fn start(address: u8, bus: &mut impl I2c) -> Result<Self, Gone> {
        Ok(match address {
            hts221::ADDRESS => Self::Hts221(hts221::Sensor::start(bus)?),
            bh1750::ADDRESS => {
                bh1750::start(bus)?;
                Self::Bh1750
            }
            fbm320::ADDRESS => Self::Fbm320(fbm320::Sensor::start(bus)),
            mpu6050::ADDRESS => {
                mpu6050::start(bus)?;
                Self::Mpu6050
            }
            mag3110::ADDRESS => {
                mag3110::start(bus)?;
                Self::Mag3110
            }
            ssd1306::ADDRESS => {
                ssd1306::start(bus)?;
                Self::Ssd1306
            }
            _ => return Err(Gone),
        })
    }

    /// `None` if there is nothing new.
    fn read(&mut self, bus: &mut impl I2c) -> Result<Option<Values>, Gone> {
        Ok(match self {
            Self::Hts221(sensor) => sensor.read(bus)?.map(|new| all(new.values())),
            Self::Bh1750 => Some(all(bh1750::read(bus)?)),
            Self::Fbm320(sensor) => sensor.read(bus)?.map(all),
            Self::Mpu6050 => Some(all(mpu6050::read(bus)?)),
            Self::Mag3110 => Some(all(mag3110::read(bus)?)),
            Self::Ssd1306 => None,
        })
    }
}

fn all<const N: usize>(values: [Value; N]) -> Values {
    const { assert!(N <= MAX_VALUES) };
    values.into_iter().collect()
}

struct Running {
    address: u8,
    driver: Driver,
    values: Values,
    /// So many times in a row, it had nothing new.
    silent: u8,
}

/// A part that has nothing new for so long does not measure any more, and its
/// last values say nothing about now.
const MAX_SILENT: u8 = 10;

impl Running {
    /// Whether the part still answers.
    fn read(&mut self, bus: &mut impl I2c) -> bool {
        match self.driver.read(bus) {
            Ok(Some(values)) => {
                self.values = values;
                self.silent = 0;
            }
            Ok(None) if !matches!(self.driver, Driver::Ssd1306) => self.silent += 1,
            Ok(None) => {}
            Err(Gone) => return false,
        }
        self.silent < MAX_SILENT
    }

    /// Whether it had new values the last time.
    fn has_news(&self) -> bool {
        self.silent == 0 && !self.values.is_empty()
    }
}

/// How a part has been doing, also if it is gone now. All times are those that
/// [`Parts::work`] got.
#[derive(Debug)]
pub struct Health {
    pub known: &'static Known,
    pub works: bool,
    /// When it had a new value the last time.
    pub measured: Option<u32>,
    /// When it came or went the last time.
    pub since: u32,
    /// How often it went away.
    pub losses: u16,
}

/// The parts on one bus that have a driver.
#[derive(Default)]
pub struct Parts {
    running: Vec<Running, { KNOWN.len() }>,
    health: Vec<Health, { KNOWN.len() }>,
    turn: u32,
    shown: Option<ssd1306::Picture>,
    /// Counts the pictures.
    pictures: u8,
}

/// So many calls of [`Parts::work`] are between two searches.
pub const SEARCH: u32 = 10;

impl Parts {
    /// Starts new parts, reads all of them and brings the screen up to date.
    /// Call it once a second. `now` is in seconds.
    pub fn work(&mut self, bus: &mut impl I2c, title: &str, now: u32) {
        // First, so that a new part has a second for its first values.
        self.running.retain_mut(|part| part.read(bus));
        if self.turn.is_multiple_of(SEARCH) {
            self.start(bus);
        }
        self.turn = self.turn.wrapping_add(1);
        self.show(bus, title);
        self.note(now);
    }

    /// A sensor that starts but has no values does not work yet. Without this
    /// rule, a stuck one would come back again and again.
    fn note(&mut self, now: u32) {
        for known in &KNOWN {
            let part = self
                .running
                .iter()
                .find(|part| part.address == known.address);
            let part = part
                .filter(|part| matches!(part.driver, Driver::Ssd1306) || !part.values.is_empty());
            let mut all = self.health.iter_mut();
            let Some(health) = all.find(|one| one.known.address == known.address) else {
                if let Some(part) = part {
                    // There is room for every known part.
                    let _ = self.health.push(Health {
                        known,
                        works: true,
                        measured: part.has_news().then_some(now),
                        since: now,
                        losses: 0,
                    });
                }
                continue;
            };
            if part.is_some_and(Running::has_news) {
                health.measured = Some(now);
            }
            if health.works != part.is_some() {
                health.works = part.is_some();
                health.since = now;
                health.losses = health.losses.saturating_add(u16::from(part.is_none()));
            }
        }
    }

    /// Every part that has worked since the start.
    pub fn health(&self) -> &[Health] {
        &self.health
    }

    fn start(&mut self, bus: &mut impl I2c) {
        for (known, _) in search(bus).collect::<Vec<_, { KNOWN.len() }>>() {
            if !self.works(known.address)
                && let Ok(driver) = Driver::start(known.address, bus)
            {
                // There is room for every known part.
                let _ = self.running.push(Running {
                    address: known.address,
                    driver,
                    values: Values::new(),
                    silent: 0,
                });
            }
        }
    }

    fn show(&mut self, bus: &mut impl I2c, title: &str) {
        if !self.works(ssd1306::ADDRESS) {
            self.shown = None;
            return;
        }
        let known = KNOWN.iter().filter_map(|known| self.values(known.address));
        let values = known.flatten();
        let picture = ssd1306::Picture::new(title, values);
        if self.shown.as_ref() == Some(&picture) {
            return;
        }
        if ssd1306::show(bus, &picture) {
            self.shown = Some(picture);
            self.pictures = self.pictures.wrapping_add(1);
        } else {
            // The next search starts it again.
            self.running.retain(|part| part.address != ssd1306::ADDRESS);
            self.shown = None;
        }
    }

    /// What the screen shows, and a number that changes with it.
    pub fn picture(&self) -> Option<(&ssd1306::Picture, u8)> {
        Some((self.shown.as_ref()?, self.pictures))
    }

    /// Whether the part at this address has a driver that runs.
    pub fn works(&self, address: u8) -> bool {
        self.values(address).is_some()
    }

    /// Empty for a part that has not measured yet, or never does.
    pub fn values(&self, address: u8) -> Option<&Values> {
        let part = self.running.iter().find(|part| part.address == address)?;
        Some(&part.values)
    }
}

#[cfg(test)]
mod tests;
