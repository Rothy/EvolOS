//! The view of all devices that belong to this EvolOS: a list to search and
//! filter, also with hundreds of them, folders made of tags, and a page for each.
//! A program shows it beside its own view and passes on what it asks for.
//!
//! What a device measures and what a person said about it look different,
//! because a device cannot know what is connected to it.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod access;
#[cfg(test)]
mod access_tests;
mod apart;
#[cfg(test)]
mod apart_tests;
mod board;
mod computer;
#[cfg(test)]
mod computer_tests;
mod drivers;
mod firmware;
#[cfg(test)]
mod firmware_tests;
mod folders;
mod joining;
mod leading;
mod listed;
mod plugged;
mod setup;
mod state;
#[cfg(test)]
mod tests;
mod together;
#[cfg(test)]
mod together_tests;
mod unit;
#[cfg(test)]
mod unit_tests;
mod unused;
mod view;
mod words;

pub use drivers::{DriverState, KeptDriver, Origin};
pub use listed::Search;
pub use setup::{Choose, Sort};
pub use state::{Action, Devices, Field, Known, Show};
pub use unit::manager_name;
pub use words::explain;
