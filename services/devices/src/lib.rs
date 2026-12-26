//! Knows the paired devices and decides what may be done with them.
//!
//! This is the part without a connection, so no device can be reached yet. Why it is built this way:
//! docs/adr/0027-device-management.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod device;
mod devices;
mod plugged;
mod saved;
mod stick;
#[cfg(test)]
mod tests;

pub use devices::{Devices, Input, NotAdded, Output};
pub use plugged::{Ports, Told};
pub use saved::Unreadable;
pub use stick::OnStick;
