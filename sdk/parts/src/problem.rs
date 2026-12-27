//! What is wrong with a part.

use alloc::string::String;
use core::fmt;

/// For the model that wrote the part, and for people who know the format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Such as `view`, `element card` or `processes`. Empty for all of them.
    pub part: String,
    /// From 1, if it is known.
    pub line: Option<u32>,
    pub text: String,
}

impl Problem {
    pub fn new(part: impl Into<String>, line: Option<u32>, text: impl Into<String>) -> Self {
        Problem {
            part: part.into(),
            line,
            text: text.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.part.is_empty() {
            write!(f, "{}", self.part)?;
            if let Some(line) = self.line {
                write!(f, ", line {line}")?;
            }
            write!(f, ": ")?;
        }
        write!(f, "{}", self.text)
    }
}
