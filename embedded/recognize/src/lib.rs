//! Says what is connected to a USB port: which adapter, which chip, how much
//! memory, whether it is locked and which firmware is on it.
//!
//! It only reads. Nothing here knows a real port: [`Look`] takes bytes and the
//! time, and says what to do next. So EvolOS and a tool on a PC can use it.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod chip;
mod firmware;
mod line;
mod look;
mod rom;
#[cfg(test)]
mod tests;
mod usb;

pub use chip::Chip;
pub use firmware::Firmware;
pub use line::Todo;
pub use look::{Answer, Details, Look, Progress, SPEED};
pub use usb::{Adapter, adapter};
