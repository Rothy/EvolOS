//! Driver for the Wi-Fi cards AX200, AX201, AX210 and AX211 of Intel. A program
//! in the card does the work, and the driver talks with it. `SOURCES.md` says
//! where the facts are from.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod boot;
mod bytes;
mod card;
mod chip;
mod commands;
mod frames;
mod hardware;
mod image;
mod radio;
mod registers;
mod ring;
mod scan;
mod station;

pub use boot::is_switched_off;
pub use chip::{Settings, settings};
pub use hardware::Host;
pub use radio::Radio;

#[cfg(test)]
mod fake;
