//! What a model gets to read.

use alloc::string::String;

use crate::{Parts, Problem};

/// Explains the format. Goes before the wish.
pub const INSTRUCTIONS: &str = "";

/// Goes before a wish that changes an open view, after [`INSTRUCTIONS`]. The
/// answer may hold only the parts that change. [`Parts::changed_by`] puts them
/// in place.
pub fn about_open(_parts: &Parts) -> String {
    todo!()
}

/// Asks the model to correct its answer. Again only the changed parts.
pub fn repair(_problems: &[Problem]) -> String {
    todo!()
}
