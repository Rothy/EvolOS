//! Passes on what a person wants to share, in the name of that person.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod answers;
mod client;
mod contribution;
mod sharing;

pub use client::CLIENT;
pub use contribution::Contribution;
pub use sharing::{Input, Output, Sharing};
