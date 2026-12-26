//! Programs, calculations and statements that were read and can run.

use alloc::{string::String, vec::Vec};

use crate::Problem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Constant,
}

/// One function or constant of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    pub parameters: Vec<String>,
    /// The comment right before it, without the slashes.
    pub comment: String,
    pub line: u32,
    /// Exactly as it was written, without the comment.
    pub text: String,
    /// What it uses from outside: other parts, values and abilities.
    pub names: Vec<String>,
}

/// The processes of a view.
#[derive(Clone, Debug)]
pub struct Program {}

impl Program {
    pub fn read(_source: &str) -> Result<Self, Problem> {
        todo!()
    }

    /// The functions and constants in their order.
    pub fn parts(&self) -> &[Part] {
        todo!()
    }

    /// What the program uses and does not define: values and abilities.
    pub fn names(&self) -> &[String] {
        todo!()
    }
}

/// A calculation.
#[derive(Clone, Debug)]
pub struct Expression {}

impl Expression {
    /// `locals` are the names for the values that come with each run, such as
    /// the row of a repetition. The last one wins if a name is there twice.
    pub fn read(_text: &str, _locals: &[&str]) -> Result<Self, Problem> {
        todo!()
    }

    /// What it uses from outside, without the locals.
    pub fn names(&self) -> &[String] {
        todo!()
    }

    /// Whether [`crate::Machine::set`] can write to it, as to `task.done`.
    pub fn is_place(&self) -> bool {
        todo!()
    }
}

/// Code that changes something.
#[derive(Clone, Debug)]
pub struct Statements {}

impl Statements {
    /// `locals` as in [`Expression::read`].
    pub fn read(_text: &str, _locals: &[&str]) -> Result<Self, Problem> {
        todo!()
    }

    /// What they use from outside, without the locals.
    pub fn names(&self) -> &[String] {
        todo!()
    }
}

/// Whether the name belongs to the language, such as `Math`.
pub fn is_built_in(_name: &str) -> bool {
    todo!()
}

/// What to use instead of something that browsers have and EvolOS has not,
/// such as `setTimeout`.
pub fn instead_of(_name: &str) -> Option<&'static str> {
    todo!()
}
