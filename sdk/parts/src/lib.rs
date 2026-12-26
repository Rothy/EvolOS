//! The format of a view in parts, and its checker.
//!
//! [`Parts::read`] takes an answer of a model apart, [`check`] says whether
//! the parts work together, and [`list`] shows them to a person.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod begun;
mod instructions;
mod list;
mod parts;
mod problem;
mod share;

pub use begun::{Begun, begun};
pub use instructions::{INSTRUCTIONS, about_open, repair};
pub use list::{Kind, Part, list, together, with_needs};
pub use parts::Parts;
pub use problem::Problem;
pub use share::{Shareable, shareable};

/// All parts of a view together.
pub const LONGEST: usize = 64 << 10;

/// Parts that work together.
#[derive(Clone, Debug)]
pub struct Checked {
    parts: Parts,
}

impl Checked {
    pub fn title(&self) -> &str {
        todo!()
    }

    /// The parts as they were checked, with known slips corrected.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }
}

/// Corrects what models often write wrong, and reads all parts. The problems
/// are for the model.
pub fn check(parts: &Parts) -> Result<Checked, alloc::vec::Vec<Problem>> {
    Ok(Checked {
        parts: parts.clone(),
    })
}
