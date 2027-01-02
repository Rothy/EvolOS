//! The view for old devices. It shows what the model found out and the one thing
//! that a person can do now. A program shows it beside its own view and passes
//! on what it orders.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod helper;
mod jobs;
mod marks;
mod pictures;
mod question;
mod reach;
mod state;
#[cfg(test)]
mod tests;
mod usb;
mod view;

pub use helper::Spare;
pub use state::{Action, Analysis, Order};
