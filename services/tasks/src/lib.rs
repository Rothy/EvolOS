//! Keeps what remains until it is done, for every part of EvolOS. A part changes
//! and closes only its own tasks and sees no others. Why it is built this way:
//! docs/adr/0059-monitoring-and-tasks.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod allowance;
mod kept;
mod moment;
mod note;
mod saved;
mod stick;
mod tasks;
#[cfg(test)]
mod tests;

pub use note::Note;
pub use tasks::Tasks;
