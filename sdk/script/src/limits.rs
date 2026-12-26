//! What a running program has left, and how it makes new values.

use alloc::{boxed::Box, rc::Rc, string::String, vec::Vec};

use crate::{
    heap::{Body, Heap, Shared},
    table::Table,
    value::{COPIED, Left, List, Object, PARSED, Text, Value},
};

/// Why a program does not go on at this place.
#[derive(Debug)]
pub enum Stop {
    /// Something that the program threw.
    Throw(Value),
    /// A mistake, which a program can catch as well.
    Fail(String),
    /// Nothing can catch this.
    Limit(&'static str),
    /// A mistake that nothing can catch, see `Host::is_strict`.
    End(String),
}

pub type Result<T = Value, E = Stop> = core::result::Result<T, E>;

pub const TOO_LONG: Stop = Stop::Limit("This takes too long, so it was stopped.");
pub const TOO_LARGE: Stop = Stop::Limit("This needs too much memory, so it was stopped.");
pub const TOO_DEEP: Stop =
    Stop::Limit("Too many functions wait for each other, so this was stopped.");

/// The steps for a place of its own in the memory.
pub const ALLOCATED: usize = 4;
/// The bytes of a list with two values.
const PAIR: usize = 160;

pub fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Stop::Fail(text.into()))
}

/// The beginning of a text that a program made, for a message.
pub fn short(text: &str) -> &str {
    let end = text.char_indices().nth(100);
    end.map_or(text, |(end, _)| &text[..end])
}

pub struct Limits {
    pub heap: Rc<Heap>,
    pub steps: u32,
    pub random: u64,
}

impl Limits {
    /// Pays for work that takes longer than one step.
    pub fn charge(&mut self, steps: usize) -> Result<()> {
        let steps = steps.saturating_add(self.heap.take_work());
        let left = usize::try_from(self.steps).unwrap_or(usize::MAX);
        if steps > left {
            self.steps = 0;
            return Err(TOO_LONG);
        }
        self.steps -= steps as u32;
        Ok(())
    }

    /// Frees what is lost and pays for the search. Nothing may be borrowed
    /// here.
    pub fn collect(&mut self) -> Result<()> {
        self.room_after_search(0)
    }

    /// Makes sure that something large fits. Nothing may be borrowed here.
    pub fn room(&mut self, bytes: usize) -> Result<()> {
        if self.heap.has_room(bytes) {
            return Ok(());
        }
        self.room_after_search(bytes)
    }

    fn room_after_search(&mut self, bytes: usize) -> Result<()> {
        let steps = self.heap.search();
        if !self.heap.has_room(bytes) {
            return Err(TOO_LARGE);
        }
        self.charge(steps)
    }

    /// Makes sure that one more value fits into something. Nothing may be
    /// borrowed here.
    #[inline]
    pub fn grow(&mut self, shared: &Shared) -> Result<()> {
        match shared.growth() {
            0 => Ok(()),
            bytes => self.room(bytes),
        }
    }

    /// Pays for so many values, and makes sure that they fit. What can never
    /// fit is refused for its size, not for its steps.
    pub fn items(&mut self, count: usize) -> Result<()> {
        self.room(count.saturating_mul(size_of::<Value>()))?;
        self.charge(count / 4)
    }

    /// Pays for more values in a list, and makes sure that they fit. Nothing
    /// may be borrowed here.
    pub fn extend(&mut self, list: &Shared, more: usize) -> Result<()> {
        self.charge(more / 4)?;
        let (len, places) = list.places();
        if len + more <= places {
            return Ok(());
        }
        // Growing copies what is there.
        self.charge(len / 16)?;
        self.room(more.max(len) * size_of::<Value>())
    }

    /// The same for so many new lists with a key and a value.
    pub fn pairs(&mut self, count: usize) -> Result<()> {
        self.room(count.saturating_mul(PAIR))?;
        self.charge(count.saturating_mul(ALLOCATED))
    }

    /// The same for the letters of a text.
    pub fn letters(&mut self, count: usize) -> Result<()> {
        self.room(count)?;
        self.charge(count / COPIED)
    }

    pub fn text(&self, text: impl Into<Box<str>>) -> Value {
        Value::Text(Text::new(Some(&self.heap), text))
    }

    pub fn list(&self, items: Vec<Value>) -> Value {
        Value::List(List(Shared::new(Some(&self.heap), Body::List(items))))
    }

    pub fn object(&self, table: Table) -> Value {
        Value::Object(Object(Shared::new(Some(&self.heap), Body::Table(table))))
    }

    /// `String(value)`
    pub fn string(&mut self, value: &Value) -> Result<Text> {
        if let Value::Text(text) = value {
            return Ok(text.clone());
        }
        let mut text = String::new();
        self.write(value, &mut text)?;
        Ok(Text::new(Some(&self.heap), text))
    }

    /// Adds a value to a text that is not counted yet.
    pub fn write(&mut self, value: &Value, into: &mut String) -> Result<()> {
        self.within(into.len(), |left| value.write(into, left))
    }

    /// Makes a text that ends in time if it gets too long. So many bytes of it
    /// are there already.
    pub fn within(&mut self, bytes: usize, make: impl FnOnce(&mut Left) -> bool) -> Result<()> {
        let mut left = Left {
            bytes: self.heap.room().saturating_sub(bytes),
            steps: self.steps as usize,
        };
        let is_done = make(&mut left);
        self.steps = left.steps as u32;
        match is_done {
            true => Ok(()),
            false if left.steps == 0 => Err(TOO_LONG),
            false => Err(TOO_LARGE),
        }
    }

    /// `Number(value)`
    #[inline]
    pub fn number(&mut self, value: &Value) -> Result<f64> {
        if let Value::Number(number) = value {
            return Ok(*number);
        }
        self.read_number(value)
    }

    fn read_number(&mut self, value: &Value) -> Result<f64> {
        let work = |value: &Value| value.as_text().map_or(0, str::len) / PARSED;
        let steps = match value {
            Value::List(list) if list.len() == 1 => list.get(0).as_ref().map_or(0, work),
            value => work(value),
        };
        self.charge(steps)?;
        Ok(value.number())
    }

    /// Pays for comparing two values.
    #[inline]
    pub fn compare(&mut self, a: &Value, b: &Value) -> Result<()> {
        match (a, b) {
            (Value::Text(a), Value::Text(b)) => match a.work_to_compare(b) {
                0 => Ok(()),
                steps => self.charge(steps),
            },
            _ => Ok(()),
        }
    }

    /// `===`
    #[inline]
    pub fn same(&mut self, a: &Value, b: &Value) -> Result<bool> {
        self.compare(a, b)?;
        Ok(a.same(b))
    }

    /// `==`
    pub fn loosely_same(&mut self, a: &Value, b: &Value) -> Result<bool> {
        let (left, right) = (a.shared().is_some(), b.shared().is_some());
        match (a, b) {
            _ if a.is_nothing() || b.is_nothing() => Ok(a.is_nothing() && b.is_nothing()),
            (Value::Text(_), Value::Text(_)) => self.same(a, b),
            _ if left && right => Ok(a.same(b)),
            (Value::Text(text), other) | (other, Value::Text(text)) if left || right => {
                let other = self.string(other)?;
                self.charge(text.work_to_compare(&other))?;
                Ok(*text == other)
            }
            _ => Ok(self.number(a)? == self.number(b)?),
        }
    }

    /// Pays for looking for a key in a table.
    #[inline]
    pub fn key(&mut self, key: &Value) -> Result<()> {
        match key {
            Value::Text(text) => self.charge(text.work_as_key()),
            _ => self.charge(0),
        }
    }

    /// The next random number from 0 up to 1.
    pub fn random(&mut self) -> f64 {
        self.random = self.random.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.random;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        bits ^= bits >> 31;
        (bits >> 11) as f64 / (1_u64 << 53) as f64
    }
}
