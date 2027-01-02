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
mod asked;
mod board;
mod called;
mod computer;
#[cfg(test)]
mod computer_tests;
mod desk;
#[cfg(test)]
mod desk_tests;
mod firmware;
#[cfg(test)]
mod firmware_tests;
mod folders;
mod jobs;
mod joining;
mod leading;
mod marks;
mod plugged;
mod proposed;
mod question;
mod reach;
mod second;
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
mod view;
mod visits;
#[cfg(test)]
mod visits_tests;
mod wifi;
#[cfg(test)]
mod wifi_tests;
mod words;

pub use called::{Called, DeviceWish};
pub use plugged::{READY_WITHOUT_LIST, not_paired};
pub use second::keep_named_devices;
pub use setup::{Choose, Sort, access};
pub use state::{Action, Devices, Field, Known, Show};
pub use unit::manager_name;
pub use view::keeps_wifi;
pub use wifi::{Act as WifiAct, KeysWish, Networks};
pub use words::explain;
