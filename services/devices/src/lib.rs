//! Knows the paired devices and decides what may be done with them.
//!
//! This is the part without a connection. It is no cell yet: nothing starts it,
//! and no device can be reached. Why it is built this way:
//! docs/adr/0027-device-management.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod device;
mod devices;
mod saved;
#[cfg(test)]
mod tests;

pub use devices::{Devices, Input, NotAdded, Output};
pub use saved::Unreadable;
