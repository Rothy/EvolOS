//! How several EvolOS work together as a unit. For each part, such as the
//! management of devices, one of them is active. The others keep a copy of its
//! state and can take its place: docs/adr/0051-units.md
//!
//! A part only says what its state is, see [`Part`]. Who belongs to the unit,
//! who is active, and how the copies travel is the same for all parts and
//! written only here.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod managers;
mod seat;
mod talk;
#[cfg(test)]
mod tests;
mod unit;

pub use managers::{Act, Managers, News, Order};
pub use seat::{Part, Seat, Seen, Unreadable};
pub use talk::{PART, WINDOW};
pub use unit::{FirstUnit, Member, Members, Role, Unit, Version};
