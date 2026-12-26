//! The parts one by one, for people who look at them, share them or use them
//! again.

use alloc::{string::String, vec::Vec};

use crate::Parts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    View,
    Element,
    Process,
    Ability,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    /// What it does, in the words of its author. Can be empty.
    pub about: String,
    pub text: String,
    /// The places in the list of the parts that it uses itself.
    pub needs: Vec<usize>,
}

/// The view first, then elements, processes and abilities. Each function is a
/// process of its own.
pub fn list(_parts: &Parts) -> Vec<Part> {
    todo!()
}

/// The chosen parts and all that they need, directly or not, in order.
pub fn with_needs(_list: &[Part], _chosen: &[usize]) -> Vec<usize> {
    todo!()
}

/// Puts parts together again. Without the view it is empty.
pub fn together<'a>(_list: impl IntoIterator<Item = &'a Part>) -> Parts {
    todo!()
}
