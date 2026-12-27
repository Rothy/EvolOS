//! Reads and writes JSON. Keeps the order of names, and knows the lines.

use alloc::{
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use crate::{
    Problem, Value,
    heap::{Body, Heap, Shared},
    table::Table,
    value::{List, Object, Text},
};

mod write;

pub(crate) use write::{Trouble, stringify};
use write::{write_number, write_text};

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

/// How deep lists and objects can be nested. Reading and writing are
/// recursive, and the stack of a cell is small.
pub const DEPTH: usize = 100;
/// How many values one text can have.
const MOST: usize = 500_000;
/// Letters of a text that count as much as one value.
const LETTERS: usize = 16;
/// How many different names are remembered while values are made.
const NAMES: usize = 256;
/// The bytes for reading one value, one name, and the first entry of an object.
const VALUE: usize = 100;
const NAME: usize = 100;
const OBJECT: usize = 200;
/// Longer lists and objects are written in several lines.
const WIDTH: usize = 100;

impl Json {
    /// The entry of an object.
    pub fn get(&self, name: &str) -> Option<&Json> {
        let What::Object(entries) = &self.what else {
            return None;
        };
        // As in JavaScript, the last one counts.
        let mut entries = entries.iter().rev();
        entries
            .find(|(known, _)| known == name)
            .map(|(_, value)| value)
    }

    pub fn value(&self) -> Value {
        self.clone().into_value(None, &mut Table::default())
    }

    /// The same, counted in the memory of a machine. Names that come again
    /// are the same text.
    pub(crate) fn into_value(self, heap: Option<&Rc<Heap>>, names: &mut Table) -> Value {
        match self.what {
            What::Null => Value::Null,
            What::Flag(flag) => Value::Flag(flag),
            What::Number(number) => Value::Number(number),
            What::Text(text) => Value::Text(Text::new(heap, text)),
            What::List(items) => {
                let items = items.into_iter();
                let items = items.map(|item| item.into_value(heap, names)).collect();
                Value::List(List(Shared::new(heap, Body::List(items))))
            }
            What::Object(entries) => {
                let mut table = Table::default();
                for (name, value) in entries {
                    let name = known(Value::Text(Text::new(heap, name)), names);
                    table.set(name, value.into_value(heap, names));
                }
                Value::Object(Object(Shared::new(heap, Body::Table(table))))
            }
        }
    }

    /// Functions and undefined are left out, and what contains itself is null.
    /// So is a text for which nothing is left of 8 MiB.
    pub fn of(value: &Value) -> Json {
        let mut left = MOST;
        copy(value, &mut Vec::new(), &mut left).unwrap_or(Json {
            line: 0,
            what: What::Null,
        })
    }

    /// Without `indent` everything is in one line. With it, whatever fits into
    /// a line of 100 letters stays in one.
    pub fn write(&self, indent: bool) -> String {
        let mut text = String::new();
        if indent {
            self.write_lines(0, 0, &mut text);
        } else {
            self.write_line("", &mut text);
        }
        text
    }

    fn write_line(&self, space: &str, into: &mut String) {
        match &self.what {
            What::Null => into.push_str("null"),
            What::Flag(flag) => into.push_str(if *flag { "true" } else { "false" }),
            What::Number(number) => write_number(*number, into),
            What::Text(text) => write_text(text, into),
            What::List(items) => {
                into.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        into.push(',');
                        into.push_str(space);
                    }
                    item.write_line(space, into);
                }
                into.push(']');
            }
            What::Object(entries) => {
                into.push('{');
                for (index, (name, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        into.push(',');
                        into.push_str(space);
                    }
                    write_text(name, into);
                    into.push(':');
                    into.push_str(space);
                    value.write_line(space, into);
                }
                into.push('}');
            }
        }
    }

    /// `used` is how much of the line is already taken.
    fn write_lines(&self, depth: usize, used: usize, into: &mut String) {
        let start = into.len();
        self.write_line(" ", into);
        let is_nested = matches!(&self.what, What::List(items) if !items.is_empty())
            || matches!(&self.what, What::Object(entries) if !entries.is_empty());
        if !is_nested || used + into[start..].chars().count() < WIDTH {
            return;
        }
        into.truncate(start);
        let inner = depth + 1;
        let line = |into: &mut String, depth: usize| {
            into.push('\n');
            (0..depth).for_each(|_| into.push_str("  "));
        };
        match &self.what {
            What::List(items) => {
                into.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        into.push(',');
                    }
                    line(into, inner);
                    item.write_lines(inner, inner * 2, into);
                }
                line(into, depth);
                into.push(']');
            }
            What::Object(entries) => {
                into.push('{');
                for (index, (name, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        into.push(',');
                    }
                    line(into, inner);
                    let before = into.len();
                    write_text(name, into);
                    into.push_str(": ");
                    let used = inner * 2 + into[before..].chars().count();
                    value.write_lines(inner, used, into);
                }
                line(into, depth);
                into.push('}');
            }
            _ => {}
        }
    }
}

fn known(name: Value, names: &mut Table) -> Value {
    if let Some(known) = names.get(&name) {
        return known.clone();
    }
    if names.len() < NAMES {
        names.set(name.clone(), name.clone());
    }
    name
}

fn copy(value: &Value, path: &mut Vec<usize>, left: &mut usize) -> Option<Json> {
    let what = match value {
        Value::Undefined | Value::Function(_) => return None,
        Value::Null => What::Null,
        Value::Flag(flag) => What::Flag(*flag),
        Value::Number(number) if !number.is_finite() => What::Null,
        Value::Number(number) => What::Number(*number),
        Value::Text(text) => {
            *left = left.checked_sub(text.as_str().len() / LETTERS)?;
            What::Text(text.as_str().to_string())
        }
        Value::List(_) | Value::Object(_)
            if path.len() == DEPTH || path.contains(&value.address()) =>
        {
            What::Null
        }
        Value::List(list) => {
            path.push(value.address());
            let items = list.0.with_list(|items| {
                let items = items.iter().map_while(|item| {
                    *left = left.checked_sub(1)?;
                    Some(copy(item, path, left).unwrap_or(Json {
                        line: 0,
                        what: What::Null,
                    }))
                });
                items.collect()
            });
            path.pop();
            What::List(items)
        }
        Value::Object(object) => {
            path.push(value.address());
            let entries = object.0.with_table(Table::listed);
            let entries = entries.iter().map_while(|(name, value)| {
                let name = name.as_text().unwrap_or_default();
                *left = left.checked_sub(1 + name.len() / LETTERS)?;
                Some(copy(value, path, left).map(|value| (name.to_string(), value)))
            });
            let entries = entries.flatten().collect();
            path.pop();
            What::Object(entries)
        }
    };
    Some(Json { line: 0, what })
}

/// Reads JSON exactly.
pub fn read(text: &str) -> Result<Json, Problem> {
    Reader::new(text, false).all()
}

/// Also accepts what models get wrong: comments, commas at the end, names
/// without quotes, single quotes, and line breaks in texts.
pub fn read_kindly(text: &str) -> Result<Json, Problem> {
    Reader::new(text, true).all()
}

/// Reads JSON exactly and counts the values. Without a problem in the text if
/// it needs more than so many bytes.
pub(crate) fn read_within(text: &str, bytes: usize) -> Result<(Json, usize), Option<Problem>> {
    let mut reader = Reader::new(text, false);
    reader.bytes = bytes;
    match reader.all() {
        Ok(json) => Ok((json, MOST - reader.left)),
        Err(_) if reader.is_full => Err(None),
        Err(problem) => Err(Some(problem)),
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: u32,
    /// Where the line begins.
    start: usize,
    kindly: bool,
    left: usize,
    /// How much memory it may still take.
    bytes: usize,
    is_full: bool,
    depth: usize,
}

#[derive(Clone, Copy)]
struct Place {
    line: u32,
    start: usize,
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, kindly: bool) -> Self {
        Reader {
            text,
            at: 0,
            line: 1,
            start: 0,
            kindly,
            left: MOST,
            bytes: usize::MAX,
            is_full: false,
            depth: 0,
        }
    }

    fn all(&mut self) -> Result<Json, Problem> {
        let json = self.value()?;
        self.space()?;
        match self.peek() {
            None => Ok(json),
            Some(_) => Err(self.problem("Nothing can follow after the end of the JSON.")),
        }
    }

    fn take(&mut self, bytes: usize) -> Result<(), Problem> {
        self.is_full |= bytes > self.bytes;
        if self.is_full {
            return Err(self.problem("This JSON is too large."));
        }
        self.bytes -= bytes;
        Ok(())
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let letter = self.peek()?;
        self.at += letter.len_utf8();
        if letter == '\n' {
            self.line += 1;
            self.start = self.at;
        }
        Some(letter)
    }

    fn skip(&mut self, letter: char) -> bool {
        let is_next = self.peek() == Some(letter);
        if is_next {
            self.next();
        }
        is_next
    }

    fn problem(&self, text: &str) -> Problem {
        self.problem_at(self.place(), text)
    }

    fn place(&self) -> Place {
        Place {
            line: self.line,
            start: self.start,
            at: self.at,
        }
    }

    /// Counting the column takes time, so only do this if something is wrong.
    fn problem_at(&self, place: Place, text: &str) -> Problem {
        let before = &self.text[place.start..place.at];
        Problem {
            line: place.line,
            column: before.chars().count() as u32 + 1,
            text: text.to_string(),
        }
    }

    /// Spaces, and comments if this is allowed.
    fn space(&mut self) -> Result<(), Problem> {
        loop {
            match self.peek() {
                Some(' ' | '\t' | '\n' | '\r') => {
                    self.next();
                }
                Some('\u{feff}') if self.kindly => {
                    self.next();
                }
                Some('/') if self.kindly => {
                    let place = self.place();
                    self.next();
                    if self.skip('/') {
                        while self.next().is_some_and(|letter| letter != '\n') {}
                    } else if self.skip('*') {
                        while !self.text[self.at..].starts_with("*/") {
                            if self.next().is_none() {
                                return Err(
                                    self.problem("The comment has no end. Close it with */.")
                                );
                            }
                        }
                        self.at += 2;
                    } else {
                        return Err(self.problem_at(place, "Unexpected / in JSON."));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self) -> Result<Json, Problem> {
        self.space()?;
        if self.left == 0 {
            return Err(self.problem("This JSON has too many values."));
        }
        self.left -= 1;
        self.take(VALUE)?;
        let line = self.line;
        let what = match self.peek() {
            None => return Err(self.problem("The JSON ends too early.")),
            Some('{') => self.nested(Self::object)?,
            Some('[') => self.nested(Self::list)?,
            Some('"') => What::Text(self.quoted()?),
            Some('\'') if self.kindly => What::Text(self.quoted()?),
            Some('-' | '0'..='9') => What::Number(self.number()?),
            Some(_) => {
                let rest = &self.text[self.at..];
                let end = rest
                    .find(|letter: char| !letter.is_alphanumeric())
                    .unwrap_or(rest.len());
                let what = match &rest[..end] {
                    "true" => What::Flag(true),
                    "false" => What::Flag(false),
                    "null" => What::Null,
                    "" => {
                        let letter = self.peek().unwrap_or(' ');
                        return Err(self.problem(&format!("Unexpected {letter} in JSON.")));
                    }
                    word => {
                        let word: String = word.chars().take(30).collect();
                        return Err(self.problem(&format!(
                            "{word} is no JSON value. Put texts in double quotes."
                        )));
                    }
                };
                self.at += end;
                what
            }
        };
        Ok(Json { line, what })
    }

    fn nested(&mut self, read: fn(&mut Self) -> Result<What, Problem>) -> Result<What, Problem> {
        if self.depth == DEPTH {
            return Err(self.problem("This JSON is nested too deeply."));
        }
        self.depth += 1;
        self.next();
        let what = read(self)?;
        self.depth -= 1;
        Ok(what)
    }

    fn list(&mut self) -> Result<What, Problem> {
        let mut items = Vec::new();
        loop {
            self.space()?;
            if (items.is_empty() || self.kindly) && self.skip(']') {
                return Ok(What::List(items));
            }
            items.push(self.value()?);
            if !self.goes_on(']', "Expected a comma or ] in the list.")? {
                return Ok(What::List(items));
            }
        }
    }

    fn object(&mut self) -> Result<What, Problem> {
        let mut entries = Vec::new();
        self.take(OBJECT)?;
        loop {
            self.space()?;
            if (entries.is_empty() || self.kindly) && self.skip('}') {
                return Ok(What::Object(entries));
            }
            self.take(NAME)?;
            let name = self.name()?;
            self.space()?;
            if !self.skip(':') {
                return Err(self.problem("Expected a colon after the name."));
            }
            entries.push((name, self.value()?));
            if !self.goes_on('}', "Expected a comma or } in the object.")? {
                return Ok(What::Object(entries));
            }
        }
    }

    /// Whether a comma follows. Otherwise it is the end.
    fn goes_on(&mut self, end: char, otherwise: &str) -> Result<bool, Problem> {
        self.space()?;
        if self.skip(',') {
            return Ok(true);
        }
        if self.skip(end) {
            return Ok(false);
        }
        Err(self.problem(otherwise))
    }

    fn name(&mut self) -> Result<String, Problem> {
        match self.peek() {
            Some('"') => self.quoted(),
            Some('\'') if self.kindly => self.quoted(),
            Some(letter) if self.kindly && is_name(letter) => {
                let rest = &self.text[self.at..];
                let end = rest.find(|letter| !is_name(letter)).unwrap_or(rest.len());
                self.at += end;
                Ok(rest[..end].to_string())
            }
            None => Err(self.problem("The JSON ends too early.")),
            Some(_) => Err(self.problem("Expected a name in double quotes.")),
        }
    }

    fn quoted(&mut self) -> Result<String, Problem> {
        let open = self.place();
        let quote = self.next();
        let mut text = String::new();
        loop {
            let place = self.place();
            let Some(letter) = self.next() else {
                return Err(self.problem_at(open, "The text has no end. Close it with a quote."));
            };
            match letter {
                _ if Some(letter) == quote => {
                    self.take(text.capacity())?;
                    return Ok(text);
                }
                '\\' => self.escape(&mut text)?,
                '\r' if self.kindly && self.peek() == Some('\n') => {}
                ..' ' if !self.kindly => {
                    return Err(self.problem_at(place, "Write a line break in a text as \\n."));
                }
                _ => text.push(letter),
            }
        }
    }

    fn escape(&mut self, text: &mut String) -> Result<(), Problem> {
        let place = self.place();
        let unknown = "Unknown sign after \\ in the text.";
        let letter = match self.next() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some(letter @ ('"' | '\\' | '/')) => letter,
            Some('u') => {
                let Some(first) = self.code() else {
                    return Err(self.problem_at(place, unknown));
                };
                let is_front = (0xD800..0xDC00).contains(&first);
                let mut code = first;
                if is_front && self.text[self.at..].starts_with("\\u") {
                    let back = self.at;
                    self.at += 2;
                    match self.code() {
                        Some(second @ 0xDC00..0xE000) => {
                            code = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                        }
                        _ => self.at = back,
                    }
                }
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            Some('\n') if self.kindly => return Ok(()),
            Some(letter) if self.kindly => letter,
            _ => return Err(self.problem_at(place, unknown)),
        };
        text.push(letter);
        Ok(())
    }

    fn code(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        let code = digits
            .bytes()
            .all(|digit| digit.is_ascii_hexdigit())
            .then(|| u32::from_str_radix(digits, 16).ok())??;
        self.at += 4;
        Some(code)
    }

    fn number(&mut self) -> Result<f64, Problem> {
        let place = self.place();
        let rest = &self.text[self.at..];
        let end = rest
            .find(|letter: char| !letter.is_ascii_alphanumeric() && !"+-.".contains(letter))
            .unwrap_or(rest.len());
        let text = &rest[..end];
        let digits = text.strip_prefix('-').unwrap_or(text);
        let is_exact =
            !(digits.len() > 1 && digits.starts_with('0') && digits.as_bytes()[1].is_ascii_digit())
                && digits.starts_with(|digit: char| digit.is_ascii_digit())
                && !digits.ends_with('.')
                && !digits.contains(".e")
                && !digits.contains(".E");
        let number = text.parse().ok().filter(|_| is_exact);
        self.at += end;
        number.ok_or_else(|| self.problem_at(place, "This is no number in JSON."))
    }
}

fn is_name(letter: char) -> bool {
    letter.is_alphanumeric() || "_$-".contains(letter)
}
