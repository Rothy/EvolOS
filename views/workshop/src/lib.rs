//! The view of the workshop for drivers: what is there at each step, and what the
//! person can decide. A program shows it beside its own view and passes on what
//! it orders.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod jobs;
mod marks;
mod question;
mod reach;
mod state;
#[cfg(test)]
mod tests;
mod view;

pub use state::{Action, Order, Workshop};
