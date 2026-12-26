//! What can be said about an answer that is still being written.

use alloc::string::String;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Begun {
    pub title: Option<String>,
    pub has_view: bool,
    pub elements: usize,
    /// Functions.
    pub processes: usize,
}

pub fn begun(_text: &str) -> Begun {
    todo!()
}
