//! Turns a file with music into sound. Files come from strangers and attack
//! decoders, so this runs in a cell that can do nothing else: it reads the one
//! file that a person opened, and hands on what it heard in it.

mod deck;
mod file;
mod resample;
mod song;
#[cfg(test)]
mod tests;

pub use deck::Deck;
pub use file::{File, Gone, Parts};

/// The left and the right side, from -1 to 1.
pub type Frame = [f32; 2];
