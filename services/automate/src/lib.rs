//! Keeps one list of things, wherever they come from, with what is desired and
//! what is reported. Why it is built this way:
//! docs/adr/0056-automation-beside-devices.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod automation;
mod kept;
mod memory;
mod note;
#[cfg(test)]
mod tests;
mod wishes;

pub use automation::Automation;
pub use note::Note;
pub use wishes::MOST_WISHES;
