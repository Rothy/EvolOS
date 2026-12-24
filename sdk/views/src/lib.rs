//! The format in which a language model describes a view.
//!
//! [`check`] reads a complete description. [`Guide`] looks at every piece of
//! text while a model writes, so that nothing else can come out.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod check;
mod code;
pub mod description;
pub mod format;
mod guide;
mod json;

pub use check::{Refused, check};
pub use description::Description;
pub use guide::Guide;

#[cfg(test)]
mod tests;
