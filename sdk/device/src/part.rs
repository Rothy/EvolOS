//! What is connected to the bus of a device, and what it measures.

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

pub const MAX_PARTS: usize = 16;
pub const MAX_VALUES: usize = 8;

pub type Found = Vec<Part, MAX_PARTS>;
pub type AllHealth = Vec<Health, MAX_PARTS>;
pub type Values = Vec<Value, MAX_VALUES>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// Its number on the bus.
    pub address: u8,
    /// The name of its manufacturer for it, for example "HTS221".
    pub name: String<16>,
    /// The part said what it is. Otherwise, only the address fits.
    pub certain: bool,
    /// The device has a driver for it, and it runs.
    pub works: bool,
}

/// How a part has been doing since the device started, also if it is gone now.
/// All times are in seconds, by the clock of the device, and begin again with
/// each start. A value is new when it was measured, also if it is the same
/// number as before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub address: u8,
    pub name: String<16>,
    /// It answers, and a sensor has new values.
    pub works: bool,
    /// How old its last new value is. `None` if it never measures, such as a
    /// screen.
    pub age: Option<u32>,
    /// For how long it has worked, or been gone.
    pub since: u32,
    /// How often it went away. It shows a loss between two questions too.
    pub losses: u16,
}

/// Bytes of a picture in one answer.
pub const PICTURE_PART: usize = 512;

/// What the device drew on its screen last. One bit for each dot, row by row,
/// the highest bit on the left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    /// Which part is the screen.
    pub address: u8,
    pub width: u16,
    pub height: u16,
    /// Changes with every new picture. If it is not the same in all answers,
    /// ask again from the start.
    pub turn: u8,
    /// From the byte that was asked for. Empty after the end.
    pub dots: Vec<u8, PICTURE_PART>,
}

/// The device names what it measures, so EvolOS can show parts that it does not
/// know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Value {
    pub what: String<16>,
    pub unit: String<8>,
    /// Thousandths of the unit, because small chips count in whole numbers.
    pub thousandths: i32,
}
