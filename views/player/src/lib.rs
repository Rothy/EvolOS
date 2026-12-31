//! The view of the music that a person has on a stick, with one bar for what
//! plays. A program shows it beside its own view and passes on what it asks
//! for.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod marks;
mod reach;
mod shown;
mod state;
#[cfg(test)]
mod tests;
mod view;
mod wish;

pub use state::{Action, Order, Player};
pub use wish::{Wish, wish};
