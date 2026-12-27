//! The format of a view in parts, and its checker.
//!
//! [`Parts::read`] takes an answer of a model apart, [`check`] says whether
//! the parts work together, and [`list`] shows them to a person.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod begun;
mod brackets;
mod check;
mod color;
pub mod description;
mod instructions;
mod json;
mod list;
mod parts;
mod problem;
mod reader;
mod share;
mod things;
mod tidy;
mod view;

pub use begun::{Begun, begun};
pub use check::{Checked, check};
pub use color::color;
use description::Text;
pub use instructions::{INSTRUCTIONS, about_open, repair};
pub use list::{Kind, Part, list, together, with_needs};
pub use parts::Parts;
pub use problem::Problem;
pub use reader::ABILITIES;
pub use share::{Shareable, shareable};

/// All parts of a view together.
pub const LONGEST: usize = 64 << 10;
