//! Driver for the older Wi-Fi cards of Intel: 3160, 3165, 3168, 7260 and 7265.
//! A program in the card does the work, and the driver talks with it.
//! `SOURCES.md` says where the facts are from. What other cards of Intel do as
//! well is in the library `evolos-intel-wifi`.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod about;
mod boot;
mod card;
mod chip;
mod commands;
mod frames;
mod image;
mod registers;
mod ring;
mod scan;
mod station;

pub use card::Card;
pub use chip::{Settings, settings};

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;
