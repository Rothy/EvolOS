//! The view of all things that can be automated, sorted by room. A program shows
//! it beside its own view and passes on what it asks for.
//!
//! It never makes up a state: what was not measured is not known, and a wish is
//! no state.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod alerts;
mod apart;
mod cards;
mod fresh;
mod groups;
mod marks;
pub mod net;
mod nets;
mod plans;
mod question;
mod reach;
mod rooms;
mod sensors;
mod state;
#[cfg(test)]
mod tests;
mod things;
mod view;
mod words;

pub use alerts::Alert;
pub use apart::{Return, Runs};
pub use fresh::First;
pub use groups::{GroupStep, Pick};
pub use net::NoSight;
pub use plans::{Meant, NoPlan};
pub use state::{Action, Automation, Paired};
