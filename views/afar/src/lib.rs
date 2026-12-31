//! Shows the screen of another computer of the unit, and trusts nothing that comes
//! from there: docs/adr/0073-operate-another-evolos.md
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod looking;
mod operating;
mod part;
mod pointer;
mod viewer;

pub use looking::Looking;
pub use viewer::Viewer;
