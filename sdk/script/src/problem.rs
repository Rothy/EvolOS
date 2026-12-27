//! What can go wrong, in words for the author of a program.

use alloc::string::String;

/// Why a program cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Begins at 1.
    pub line: u32,
    pub column: u32,
    pub text: String,
}

/// Why a program stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Empty outside of a function.
    pub function: String,
    /// The line in the text that was read: the processes for a function, the
    /// calculation or the statements themselves otherwise.
    pub line: u32,
    pub text: String,
    /// Whether steps, memory or depth ran out.
    pub limit: bool,
}
