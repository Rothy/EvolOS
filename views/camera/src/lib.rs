//! Shows the live picture of a camera. It knows nothing about USB, and it keeps
//! only the picture that is on the screen.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod choice;
mod fit;
mod picture;
mod viewer;

pub use viewer::Viewer;
