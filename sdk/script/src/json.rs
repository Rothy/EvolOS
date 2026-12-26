//! Reads and writes JSON. Keeps the order of names, and knows the lines.

use alloc::{
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt::Write;

use crate::{
    Problem, Value,
    heap::{Body, Heap, Shared},
    number,
    table::Table,
    value::{Callable, Function, List, Object, Text},
};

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
        self.value_in(None)
    }

    /// The same, counted in the memory of a machine.
    pub(crate) fn value_in(&self, heap: Option<&Rc<Heap>>) -> Value {
        match &self.what {
            What::Null => Value::Null,
            What::Flag(flag) => Value::Flag(*flag),
            What::Number(number) => Value::Number(*number),
            What::Text(text) => Value::Text(Text::new(heap, text.as_str())),
            What::List(items) => {
                let items = items.iter().map(|item| item.value_in(heap)).collect();
                Value::List(List(Shared::new(heap, Body::List(items))))
            }
            What::Object(entries) => {
                let mut table = Table::default();
                for (name, value) in entries {
                    let name = Value::Text(Text::new(heap, name.as_str()));
                    table.set(name, value.value_in(heap));
                }
                Value::Object(Object(Shared::new(heap, Body::Table(table))))
            }
        }
    }

    /// Functions and undefined are left out, and what contains itself is null.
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

fn copy(value: &Value, path: &mut Vec<usize>, left: &mut usize) -> Option<Json> {
    let what = match value {
        Value::Undefined | Value::Function(_) => return None,
        Value::Null => What::Null,
        Value::Flag(flag) => What::Flag(*flag),
        Value::Number(number) if !number.is_finite() => What::Null,
        Value::Number(number) => What::Number(*number),
        Value::Text(text) => What::Text(text.as_str().to_string()),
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
                *left = left.checked_sub(1)?;
                Some(copy(value, path, left).map(|value| (name.text(), value)))
            });
            let entries = entries.flatten().collect();
            path.pop();
            What::Object(entries)
        }
    };
    Some(Json { line: 0, what })
}

fn write_number(number: f64, into: &mut String) {
    if number.is_finite() {
        number::write(number, into);
    } else {
        into.push_str("null");
    }
}

pub fn write_text(text: &str, into: &mut String) {
    into.push('"');
    for letter in text.chars() {
        match letter {
            '"' => into.push_str("\\\""),
            '\\' => into.push_str("\\\\"),
            '\n' => into.push_str("\\n"),
            '\r' => into.push_str("\\r"),
            '\t' => into.push_str("\\t"),
            '\u{8}' => into.push_str("\\b"),
            '\u{c}' => into.push_str("\\f"),
            ..' ' => {
                let _ = write!(into, "\\u{:04x}", letter as u32);
            }
            _ => into.push(letter),
        }
    }
    into.push('"');
}

/// Why `JSON.stringify` cannot write something.
pub enum Trouble {
    ContainsItself,
    TooDeep,
    TooLong,
}

/// `JSON.stringify(value, names, indent)`. `None` for what JSON cannot hold.
pub fn stringify(
    value: &Value,
    names: Option<&[Value]>,
    indent: &str,
    most: usize,
) -> Result<Option<String>, Trouble> {
    let mut writer = Writer {
        text: String::new(),
        names,
        indent,
        most,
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
    names: Option<&'a [Value]>,
    indent: &'a str,
    most: usize,
    path: Vec<usize>,
}

impl Writer<'_> {
    fn write(&mut self, value: &Value) -> Result<(), Trouble> {
        match value {
            Value::Flag(true) => self.text.push_str("true"),
            Value::Flag(false) => self.text.push_str("false"),
            Value::Number(number) => write_number(*number, &mut self.text),
            Value::Text(text) => write_text(text.as_str(), &mut self.text),
            Value::Undefined | Value::Null => self.text.push_str("null"),
            // A `Set` or a `Map` has no entries for JSON.
            Value::Function(function) => self.text.push_str(match function.0 {
                Callable::Set(_) | Callable::Map(_) => "{}",
                _ => "null",
            }),
            Value::List(list) => {
                self.enter(value)?;
                self.text.push('[');
                let mut index = 0;
                while let Some(item) = list.get(index) {
                    self.begin(index == 0);
                    self.write(&item)?;
                    index += 1;
                }
                self.leave(index == 0, ']');
            }
            Value::Object(object) => {
                self.enter(value)?;
                self.text.push('{');
                let mut is_first = true;
                for (name, value) in object.0.with_table(Table::listed) {
                    let is_wanted = self.names.is_none_or(|names| {
                        names.iter().any(|wanted| wanted.text() == name.text())
                    });
                    if !is_wanted || !is_json(&value) {
                        continue;
                    }
                    self.begin(is_first);
                    is_first = false;
                    write_text(&name.text(), &mut self.text);
                    self.text.push(':');
                    if !self.indent.is_empty() {
                        self.text.push(' ');
                    }
                    self.write(&value)?;
                }
                self.leave(is_first, '}');
            }
        }
        if self.text.len() > self.most {
            return Err(Trouble::TooLong);
        }
        Ok(())
    }

    fn enter(&mut self, value: &Value) -> Result<(), Trouble> {
        if self.path.contains(&value.address()) {
            return Err(Trouble::ContainsItself);
        }
        if self.path.len() == DEPTH {
            return Err(Trouble::TooDeep);
        }
        self.path.push(value.address());
        Ok(())
    }

    fn begin(&mut self, is_first: bool) {
        if !is_first {
            self.text.push(',');
        }
        self.line();
    }

    fn leave(&mut self, is_empty: bool, end: char) {
        self.path.pop();
        if !is_empty {
            self.line();
        }
        self.text.push(end);
    }

    fn line(&mut self) {
        if !self.indent.is_empty() {
            self.text.push('\n');
            for _ in 0..self.path.len() {
                self.text.push_str(self.indent);
            }
        }
    }
}

/// Reads JSON exactly.
pub fn read(text: &str) -> Result<Json, Problem> {
    Reader::new(text, false, MOST).all()
}

/// Also accepts what models get wrong: comments, commas at the end, names
/// without quotes, single quotes, and line breaks in texts.
pub fn read_kindly(text: &str) -> Result<Json, Problem> {
    Reader::new(text, true, MOST).all()
}

/// Reads JSON exactly, but not more than so many values.
pub fn read_some(text: &str, most: usize) -> Result<Json, Problem> {
    Reader::new(text, false, most.min(MOST)).all()
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: u32,
    /// Where the line begins.
    start: usize,
    kindly: bool,
    left: usize,
    depth: usize,
}

#[derive(Clone, Copy)]
struct Place {
    line: u32,
    start: usize,
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, kindly: bool, most: usize) -> Self {
        Reader {
            text,
            at: 0,
            line: 1,
            start: 0,
            kindly,
            left: most,
            depth: 0,
        }
    }

    fn all(mut self) -> Result<Json, Problem> {
        let json = self.value()?;
        self.space()?;
        match self.peek() {
            None => Ok(json),
            Some(_) => Err(self.problem("Nothing can follow after the end of the JSON.")),
        }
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
        loop {
            self.space()?;
            if (entries.is_empty() || self.kindly) && self.skip('}') {
                return Ok(What::Object(entries));
            }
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
                _ if Some(letter) == quote => return Ok(text),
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
