//! Reads and writes JSON. Keeps the order of names, and knows the lines.

use alloc::{string::String, vec::Vec};

use crate::{Problem, Value};

/// Something in a JSON text.
#[derive(Clone, Debug, PartialEq)]
pub struct Json {
    /// Where it begins. 0 if it was not read from a text.
    pub line: u32,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Null,
    Flag(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The entry of an object.
    pub fn get(&self, _name: &str) -> Option<&Json> {
        todo!()
    }

    pub fn value(&self) -> Value {
        todo!()
    }

    /// Functions and undefined are left out, and what contains itself is null.
    pub fn of(_value: &Value) -> Json {
        todo!()
    }

    /// Without `indent` everything is in one line. With it, whatever fits into
    /// a line of 100 letters stays in one.
    pub fn write(&self, _indent: bool) -> String {
        todo!()
    }
}

/// Reads JSON exactly.
pub fn read(_text: &str) -> Result<Json, Problem> {
    todo!()
}

/// Also accepts what models get wrong: comments, commas at the end, names
/// without quotes, single quotes, and line breaks in texts.
pub fn read_kindly(_text: &str) -> Result<Json, Problem> {
    todo!()
}
