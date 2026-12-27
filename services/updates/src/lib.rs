//! Finds new versions of EvolOS and drivers on GitHub and loads them.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod updates;

pub use updates::{Input, Output, Updates};
