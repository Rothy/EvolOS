//! What a running program has left, and how it makes new values.

use alloc::{boxed::Box, rc::Rc, string::String, vec::Vec};

use crate::{
    heap::{Body, Heap, Shared},
    table::Table,
    value::{List, Object, Text, Value},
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

pub fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Stop::Fail(text.into()))
}

pub struct Limits {
    pub heap: Rc<Heap>,
    pub steps: u32,
    pub random: u64,
}

impl Limits {
    /// Pays for work that takes longer than one step.
    pub fn charge(&mut self, steps: usize) -> Result<()> {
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
        let looked_at = self.heap.search();
        if !self.heap.has_room(bytes) {
            return Err(TOO_LARGE);
        }
        self.charge(looked_at / 8)
    }

    /// Pays for so many values, and makes sure that they fit.
    pub fn items(&mut self, count: usize) -> Result<()> {
        self.charge(count / 4)?;
        self.room(count.saturating_mul(size_of::<Value>()))
    }

    /// The same for the letters of a text.
    pub fn letters(&mut self, count: usize) -> Result<()> {
        self.charge(count / 16)?;
        self.room(count)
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
        let before = into.len();
        let most = self.heap.room().saturating_sub(before);
        if !value.write(into, most) {
            return Err(TOO_LARGE);
        }
        self.charge((into.len() - before) / 16)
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
