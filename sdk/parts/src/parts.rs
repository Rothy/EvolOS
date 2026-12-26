//! The parts of a view, and the texts that hold them.

use alloc::{string::String, vec::Vec};

use crate::Problem;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub view: String,
    /// Names and texts.
    pub elements: Vec<(String, String)>,
    /// Can be empty.
    pub processes: String,
    pub abilities: Vec<String>,
}

impl Parts {
    /// Takes the answer of a model apart.
    pub fn read(_answer: &str) -> Result<Parts, Problem> {
        todo!()
    }

    /// The text that [`Parts::read`] takes apart.
    pub fn write(&self) -> String {
        todo!()
    }

    /// Replaces the parts that the answer brings.
    pub fn changed_by(&self, _answer: &str) -> Result<Parts, Problem> {
        todo!()
    }

    /// Path and content of each file, as the catalog keeps them: `view.json`,
    /// `elements/NAME.json`, `processes.js` and `abilities.json`.
    pub fn files(&self) -> Vec<(String, String)> {
        todo!()
    }

    pub fn from_files<'a>(
        _files: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Parts, Problem> {
        todo!()
    }
}
