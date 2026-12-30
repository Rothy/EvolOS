//! Mixes everything that plays, see `docs/adr/0074-sound.md`. This part needs no
//! hardware and no other cell.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod melody;
mod mixer;

pub use mixer::{AHEAD, Mixer, Source};

/// A frame has 16 bits for each of two sides, the left one in the lower half.
pub const FRAME: usize = 4;
