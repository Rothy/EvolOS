//! Knows the paired devices and decides what may be done with them.
//!
//! It turns requests of the chat into messages for the network. Why it is built this way:
//! docs/adr/0027-device-management.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod center;
#[cfg(test)]
mod center_tests;
#[cfg(test)]
mod changing_tests;
mod device;
mod devices;
#[cfg(test)]
mod leading_tests;
mod lines;
mod list_file;
mod managers;
#[cfg(test)]
mod managers_tests;
mod pairing;
#[cfg(test)]
mod pairing_tests;
mod plugged;
mod saved;
mod stick;
mod talk;
#[cfg(test)]
mod tests;
mod unit;
#[cfg(test)]
mod unit_tests;
mod updating;
#[cfg(test)]
mod updating_tests;

pub use center::{Center, Effect};
pub use devices::{Devices, Input, NotAdded, Output};
pub use list_file::{Change, ListFile};
pub use pairing::{Paired, Pairing, Progress, Wanted};
pub use plugged::{Ports, Told};
pub use saved::Unreadable;
pub use stick::OnStick;
