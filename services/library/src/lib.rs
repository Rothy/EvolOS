//! Knows which language models exist, loads them onto the stick and says which
//! one runs.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod list;

pub use list::{Model, Unusable, built_in, parse};
