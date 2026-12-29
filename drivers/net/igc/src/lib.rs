//! Driver logic for the network cards I225 and I226 of Intel, without the
//! hardware. `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod card;
#[cfg(test)]
mod fake;
pub mod phy;
pub mod registers;

pub use evolos_e1000e::ring;
