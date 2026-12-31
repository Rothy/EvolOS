//! The view of all tasks: what is open first, and what is finished below. A program
//! shows it beside its own view and passes on what a person wants.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod marks;
mod reach;
mod state;
#[cfg(test)]
mod tests;
mod view;
mod words;

pub use state::{Action, Tasks};
