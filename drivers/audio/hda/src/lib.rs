//! Sound that is built into the PC: controllers and codecs that follow High
//! Definition Audio. `SOURCES.md` says where each number comes from.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod codec;
pub mod controller;
#[cfg(test)]
mod fake;
pub mod output;
pub mod registers;
pub mod routes;
