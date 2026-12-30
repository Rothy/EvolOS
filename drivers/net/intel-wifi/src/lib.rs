//! What the drivers for the Wi-Fi cards of Intel have in common. A program in
//! each card does the work, and most of the talk with it is the same in all of
//! them. `SOURCES.md` says where the facts are from.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod bytes;
#[cfg(target_env = "musl")]
mod cell;
pub mod commands;
pub mod exchange;
#[cfg(not(target_env = "musl"))]
pub mod fake;
pub mod frames;
pub mod hardware;
pub mod image;
#[cfg(any(test, target_env = "musl"))]
mod packed;
pub mod radio;
pub mod registers;
pub mod ring;
pub mod station;
pub mod wake;

#[cfg(target_env = "musl")]
pub use cell::run;
