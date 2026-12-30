//! The parts of the display that need no screen.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod canvas;
pub mod compose;
pub mod input;
pub mod sign;
pub mod stage;
