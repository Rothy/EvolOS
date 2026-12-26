//! What is connected to the bus of a device, and what it measures.

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

pub const MAX_PARTS: usize = 16;
pub const MAX_VALUES: usize = 8;

pub type Found = Vec<Part, MAX_PARTS>;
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
