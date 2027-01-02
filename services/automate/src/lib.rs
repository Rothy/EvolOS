//! Keeps one list of things, wherever they come from, with what is desired and
//! what is reported. Why it is built this way:
//! docs/adr/0056-automation-beside-devices.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod answers;
mod around;
mod automation;
mod chores;
mod contact;
mod devices;
mod groups;
mod kept;
mod lasting;
mod memory;
mod nets;
mod note;
mod placing;
mod planned;
mod proof;
mod purpose;
mod running;
#[cfg(test)]
mod tests;
mod times;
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
