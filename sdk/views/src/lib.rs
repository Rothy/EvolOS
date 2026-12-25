//! The format in which a language model describes a view.
//!
//! [`check`] reads a complete description. [`Guide`] looks at every piece of
//! text while a model writes, so that nothing else can come out.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod begun;
mod check;
mod code;
pub mod description;
pub mod format;
mod guide;
mod instructions;
mod json;
mod schema;
mod tidy;

pub use begun::{Begun, begun, looks_like_view};
pub use check::{Refused, check};
pub use description::Description;
pub use guide::Guide;
pub use instructions::{INSTRUCTIONS, about_open_view};
pub use schema::schema;
pub use tidy::tidy;

#[cfg(test)]
mod tests;
