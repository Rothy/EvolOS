//! The format in which a language model describes a view.
//!
//! [`check`] reads a complete description. [`Guide`] looks at every piece of
//! text while a model writes, so that nothing else can come out. [`Form`] does
//! the same for a [`Choice`] among views that are [`Ready`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod begun;
mod check;
mod code;
pub mod description;
mod form;
pub mod format;
mod guide;
mod instructions;
mod json;
pub mod offers;
mod ready;
mod schema;
mod share;
mod tidy;

pub use begun::{Begun, begun};
pub use check::{Refused, check};
pub use description::Description;
pub use form::Form;
pub use guide::Guide;
pub use instructions::{INSTRUCTIONS, about_open_view};
pub use offers::{Choice, NOTHING, Offers};
pub use ready::{Filled, Ready, begin_with, check_about};
pub use schema::schema;
pub use share::{Shareable, looks_personal, shareable, visible};
pub use tidy::tidy;

/// What a model has to follow while it writes.
pub trait Rules {
    /// Whether a model may go on with these bytes.
    fn allows(&mut self, bytes: &[u8]) -> bool;

    /// Goes on with these bytes. If they are not allowed, nothing changes.
    fn add(&mut self, bytes: &[u8]) -> bool;

    fn is_complete(&self) -> bool;

    /// Makes the text complete and returns what was missing.
    fn close(&mut self) -> alloc::vec::Vec<u8>;
}

#[cfg(test)]
mod tests;
