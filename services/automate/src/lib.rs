//! Keeps one list of things, wherever they come from, with what is desired and
//! what is reported. Why it is built this way:
//! docs/adr/0056-automation-beside-devices.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod answers;
mod automation;
mod chores;
mod contact;
mod groups;
mod kept;
mod memory;
mod note;
mod proof;
mod purpose;
#[cfg(test)]
mod tests;
mod watch;
mod watching;
mod windows;
mod wishes;

pub use automation::Automation;
pub use note::Note;
pub use proof::Trial;
pub use purpose::{Fault, Purpose};
pub use watch::Watch;
pub use watching::{MOST_PURPOSES, Watching};
pub use wishes::MOST_WISHES;
