//! Finds a new version of EvolOS on GitHub and loads it.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod updates;

pub use updates::{Input, Output, Updates};
