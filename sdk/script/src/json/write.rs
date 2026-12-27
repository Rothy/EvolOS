//! What `JSON.stringify` writes, and texts and numbers in JSON.

use alloc::{string::String, vec::Vec};
use core::fmt::Write;

use super::DEPTH;
use crate::{
    Value, number,
    table::Table,
    value::{Callable, Function, Left, NUMBER, SEARCHED},
};

pub fn write_number(number: f64, into: &mut String) {
    if number.is_finite() {
        number::write(number, into);
    } else {
        into.push_str("null");
    }
}

pub fn write_text(text: &str, into: &mut String) {
    let mut left = Left {
        bytes: usize::MAX,
        steps: usize::MAX,
    };
    quote(text, into, &mut left);
}

/// Writes a text in quotes. False if that is more than what is left.
fn quote(text: &str, into: &mut String, left: &mut Left) -> bool {
    if !left.take(0, text.len() / SEARCHED) || !left.add(into, "\"") {
        return false;
    }
    let mut start = 0;
    for (place, byte) in text.bytes().enumerate() {
        let escaped = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0x08 => "\\b",
            0x0C => "\\f",
            ..b' ' => "\\u00",
            _ => continue,
        };
        if !left.add(into, &text[start..place]) || !left.take(4, 1) {
            return false;
        }
        into.push_str(escaped);
        if escaped.len() > 2 {
            let _ = write!(into, "{byte:02x}");
        }
        start = place + 1;
    }
    left.add(into, &text[start..]) && left.add(into, "\"")
}

/// Why `JSON.stringify` cannot write something.
pub enum Trouble {
    ContainsItself,
    TooDeep,
    /// More than what is left.
    TooMuch,
}

/// `JSON.stringify(value, names, indent)`. `None` for what JSON cannot hold.
pub fn stringify(
    value: &Value,
    names: Option<&Table>,
    indent: &str,
    left: &mut Left,
) -> Result<Option<String>, Trouble> {
    let mut writer = Writer {
        text: String::new(),
        names,
        indent,
        left,
        path: Vec::new(),
    };
    if !is_json(value) {
        return Ok(None);
    }
    writer.write(value)?;
    Ok(Some(writer.text))
}

fn is_json(value: &Value) -> bool {
    match value {
        Value::Undefined => false,
        Value::Function(Function(callable)) => {
            matches!(callable, Callable::Set(_) | Callable::Map(_))
        }
        _ => true,
    }
}

struct Writer<'a> {
    text: String,
    names: Option<&'a Table>,
    indent: &'a str,
    left: &'a mut Left,
    path: Vec<usize>,
}

impl Writer<'_> {
    fn add(&mut self, text: &str) -> Result<(), Trouble> {
        enough(self.left.add(&mut self.text, text))
    }

    fn quote(&mut self, text: &str) -> Result<(), Trouble> {
        enough(quote(text, &mut self.text, self.left))
    }

    fn write(&mut self, value: &Value) -> Result<(), Trouble> {
        enough(self.left.take(0, 1))?;
        match value {
            Value::Flag(true) => self.add("true"),
            Value::Flag(false) => self.add("false"),
            Value::Number(number) => {
                let before = self.text.len();
                write_number(*number, &mut self.text);
                enough(self.left.take(self.text.len() - before, NUMBER))
            }
            Value::Text(text) => self.quote(text.as_str()),
            Value::Undefined | Value::Null => self.add("null"),
            // A `Set` or a `Map` has no entries for JSON.
            Value::Function(function) => self.add(match function.0 {
                Callable::Set(_) | Callable::Map(_) => "{}",
                _ => "null",
            }),
            Value::List(list) => {
                self.enter(value)?;
                self.add("[")?;
                let mut index = 0;
                while let Some(item) = list.get(index) {
                    self.begin(index == 0)?;
                    self.write(&item)?;
                    index += 1;
                }
                self.leave(index == 0, "]")
            }
            Value::Object(object) => {
                self.enter(value)?;
                self.add("{")?;
                let steps = object.0.with_table(Table::work_to_list);
                enough(self.left.take(0, steps))?;
                let mut is_first = true;
                for (name, value) in object.0.with_table(Table::listed) {
                    if !self.is_wanted(&name)? || !is_json(&value) {
                        continue;
                    }
                    self.begin(is_first)?;
                    is_first = false;
                    self.quote(name.as_text().unwrap_or_default())?;
                    let is_plain = self.indent.is_empty();
                    self.add(if is_plain { ":" } else { ": " })?;
                    self.write(&value)?;
                }
                self.leave(is_first, "}")
            }
        }
    }

    fn is_wanted(&mut self, name: &Value) -> Result<bool, Trouble> {
        let (Some(names), Value::Text(text)) = (self.names, name) else {
            return Ok(true);
        };
        enough(self.left.take(0, 1 + text.work_as_key()))?;
        let is_wanted = names.get(name).is_some();
        enough(self.left.take(0, names.take_work()))?;
        Ok(is_wanted)
    }

    fn enter(&mut self, value: &Value) -> Result<(), Trouble> {
        if self.path.contains(&value.address()) {
            return Err(Trouble::ContainsItself);
        }
        if self.path.len() == DEPTH {
            return Err(Trouble::TooDeep);
        }
        self.path.push(value.address());
        enough(self.left.take(0, self.path.len() / 8))
    }

    fn begin(&mut self, is_first: bool) -> Result<(), Trouble> {
        if !is_first {
            self.add(",")?;
        }
        self.line()
    }

    fn leave(&mut self, is_empty: bool, end: &str) -> Result<(), Trouble> {
        self.path.pop();
        if !is_empty {
            self.line()?;
        }
        self.add(end)
    }

    fn line(&mut self) -> Result<(), Trouble> {
        if self.indent.is_empty() {
            return Ok(());
        }
        enough(self.left.take(0, self.path.len() / 4))?;
        self.add("\n")?;
        (0..self.path.len()).try_for_each(|_| self.add(self.indent))
    }
}

fn enough(fits: bool) -> Result<(), Trouble> {
    if fits { Ok(()) } else { Err(Trouble::TooMuch) }
}
