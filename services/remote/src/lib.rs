//! Decides what a manager of the unit gets to see of this screen, and when:
//! docs/adr/0073-operate-another-evolos.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod hands;
mod showing;

pub use showing::{Next, Showing};
