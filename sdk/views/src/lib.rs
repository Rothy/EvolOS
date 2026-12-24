//! The format in which a language model describes a view.
//!
//! [`check`] reads a complete description.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod check;
mod code;
pub mod description;
pub mod format;
mod json;

pub use check::{Refused, check};
pub use description::Description;

#[cfg(test)]
mod tests;
