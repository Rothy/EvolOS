//! Says what is connected to a USB port: which adapter, which chip, how much
//! memory, whether it is locked and which firmware is on it.
//!
//! A [`Look`] only reads. A [`Visit`] saves and replaces what is in the memory.
//! Nothing here knows a real port: both take bytes and the time, and say what to
//! do next. So EvolOS and a tool on a PC can use them.
#![cfg_attr(not(any(test, feature = "fake")), no_std)]

extern crate alloc;

mod chip;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod firmware;
mod fresh;
mod line;
mod look;
mod rom;
#[cfg(test)]
mod tests;
mod usb;
mod visit;
#[cfg(test)]
mod visit_tests;

pub use chip::Chip;
pub use firmware::Firmware;
pub use fresh::{MEMORY, fresh};
pub use line::Todo;
pub use look::{Answer, Details, Look, Progress, SPEED};
pub use usb::{Adapter, adapter};
pub use visit::{Event, Order, PIECE, Step, Visit};
