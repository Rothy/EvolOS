//! What a program calculates with.

use alloc::{boxed::Box, collections::BTreeSet, rc::Rc, string::String, vec::Vec};
use core::{cell::Cell, fmt, mem};

use crate::{
    built_in::{BuiltIn, Space},
    heap::{Body, Heap, Shared},
    json::Json,
    number,
    table::Table,
};

/// Lists, objects and functions are shared, as in JavaScript: a clone is the
/// same list.
#[derive(Clone)]
pub enum Value {
    Undefined,
    Null,
    Flag(bool),
    Number(f64),
    Text(Text),
    List(List),
    Object(Object),
    /// Also `Set`, `Map` and the names of the language, which no JSON can hold.
    Function(Function),
}

#[derive(Clone)]
pub struct Text(Rc<Letters>);

#[derive(Clone, Debug)]
pub struct List(pub(crate) Rc<Shared>);

#[derive(Clone, Debug)]
pub struct Object(pub(crate) Rc<Shared>);

#[derive(Clone, Debug)]
pub struct Function(pub(crate) Callable);

#[derive(Clone, Debug)]
pub enum Callable {
    Closure(Rc<Shared>),
    BuiltIn(BuiltIn),
    /// Such as `Math`.
    Space(Space),
    /// The place in the list of the host.
    Ability(u32),
    Set(Rc<Shared>),
    Map(Rc<Shared>),
    /// Never seen by a program. Holds a variable that a closure uses.
    Variable(Rc<Shared>),
}

/// The deepest text that is made of a nested list.
const DEPTH: u32 = 30;
/// The longest text that is made of a value outside of a program.
const LONGEST: usize = 1 << 20;

/// Bytes that are copied or compared in the time of one step.
pub const COPIED: usize = 64;
/// The same for looking at each one, for a hash, and for reading a number.
pub const SEARCHED: usize = 16;
pub const HASHED: usize = 8;
pub const PARSED: usize = 4;
/// The steps for writing a number.
pub const NUMBER: usize = 5;
/// Texts from this length on are not compared twice.
const LONG: usize = 256;

/// How much a text that is being made may still grow, and how much work that
/// may be.
pub struct Left {
    pub bytes: usize,
    pub steps: usize,
}

impl Left {
    pub fn take(&mut self, bytes: usize, steps: usize) -> bool {
        let fits = bytes <= self.bytes && steps <= self.steps;
        self.bytes = self.bytes.saturating_sub(bytes);
        self.steps = self.steps.saturating_sub(steps);
        fits
    }

    pub fn add(&mut self, into: &mut String, text: &str) -> bool {
        // Never more than what may come, so that growing needs little.
        if into.capacity() - into.len() < text.len() && text.len() <= self.bytes {
            into.reserve_exact(into.len().max(64).min(self.bytes).max(text.len()));
        }
        let fits = self.take(text.len(), text.len() / COPIED);
        if fits {
            into.push_str(text);
        }
        fits
    }
}

struct Letters {
    heap: Option<Rc<Heap>>,
    /// 0 until somebody asks.
    hash: Cell<u32>,
    count: u32,
    text: Box<str>,
}

impl Text {
    pub(crate) fn new(heap: Option<&Rc<Heap>>, text: impl Into<Box<str>>) -> Self {
        let text = text.into();
        if let Some(heap) = heap {
            heap.take(mem::size_of::<Letters>() + text.len());
        }
        Text(Rc::new(Letters {
            heap: heap.cloned(),
            hash: Cell::new(0),
            count: text.chars().count() as u32,
            text,
        }))
    }

    pub fn as_str(&self) -> &str {
        &self.0.text
    }

    pub(crate) fn is_of(&self, heap: &Rc<Heap>) -> bool {
        self.0
            .heap
            .as_ref()
            .is_some_and(|own| Rc::ptr_eq(own, heap))
    }

    /// How many characters it has.
    pub(crate) fn count(&self) -> usize {
        self.0.count as usize
    }

    /// Where a character begins, or the end.
    pub(crate) fn place(&self, character: usize) -> usize {
        let text = self.as_str();
        if self.count() == text.len() {
            return character.min(text.len());
        }
        let mut places = text.char_indices().map(|(place, _)| place);
        places.nth(character).unwrap_or(text.len())
    }

    /// The characters from one place up to another.
    pub(crate) fn part(&self, from: usize, to: usize) -> &str {
        if from >= to {
            return "";
        }
        let start = self.place(from);
        let rest = &self.as_str()[start..];
        if self.count() == self.as_str().len() {
            return &rest[..(to - from).min(rest.len())];
        }
        let end = rest.char_indices().nth(to - from);
        end.map_or(rest, |(end, _)| &rest[..end])
    }

    /// The steps for reading so much of both that it is known whether they are
    /// equal.
    pub(crate) fn work_to_compare(&self, other: &Text) -> usize {
        let len = self.as_str().len();
        if len != other.as_str().len() || Rc::ptr_eq(&self.0, &other.0) {
            return 0;
        }
        len / COPIED
    }

    /// The steps for looking for this name in a table.
    pub(crate) fn work_as_key(&self) -> usize {
        let is_known = self.0.hash.get() != 0;
        self.as_str().len() / if is_known { COPIED } else { HASHED }
    }

    pub(crate) fn hash(&self) -> u32 {
        if self.0.hash.get() == 0 {
            let hash = self.as_str().bytes().fold(0x811C_9DC5_u32, |hash, byte| {
                (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
            });
            self.0.hash.set((hash ^ (hash >> 15)).max(1));
        }
        self.0.hash.get()
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        let (left, right) = (self.0.hash.get(), other.0.hash.get());
        let differs = left != right && left != 0 && right != 0;
        Rc::ptr_eq(&self.0, &other.0) || !differs && self.as_str() == other.as_str()
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::List(_) | Value::Object(_) => f.write_str(&Json::of(self).write(false)),
            Value::Text(text) => text.fmt(f),
            Value::Function(_) => f.write_str(self.kind()),
            _ => f.write_str(&self.text()),
        }
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl Drop for Letters {
    fn drop(&mut self) {
        if let Some(heap) = &self.heap {
            heap.give(mem::size_of::<Letters>() + self.text.len());
        }
    }
}

impl List {
    pub fn len(&self) -> usize {
        self.0.with_list(<[Value]>::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<Value> {
        self.0.with_list(|items| items.get(index).cloned())
    }

    pub fn items(&self) -> Vec<Value> {
        self.0.with_list(<[Value]>::to_vec)
    }
}

impl Object {
    pub fn get(&self, name: &str) -> Option<Value> {
        self.0.with_table(|table| table.get_name(name).cloned())
    }

    pub fn entries(&self) -> Vec<(String, Value)> {
        let entries = self.0.with_table(Table::listed);
        entries
            .into_iter()
            .map(|(name, value)| (name.text(), value))
            .collect()
    }
}

impl Value {
    pub fn new_text(text: &str) -> Self {
        Value::Text(Text::new(None, text))
    }

    pub fn new_list(items: Vec<Value>) -> Self {
        Value::List(List(Shared::new(None, Body::List(items))))
    }

    pub fn new_object(entries: Vec<(String, Value)>) -> Self {
        let mut table = Table::default();
        for (name, value) in entries {
            table.set(Value::new_text(&name), value);
        }
        Value::Object(Object(Shared::new(None, Body::Table(table))))
    }

    pub fn as_flag(&self) -> Option<bool> {
        match self {
            Value::Flag(flag) => Some(*flag),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text.as_str()),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&List> {
        match self {
            Value::List(list) => Some(list),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(object) => Some(object),
            _ => None,
        }
    }

    /// Undefined or null.
    pub fn is_nothing(&self) -> bool {
        matches!(self, Value::Undefined | Value::Null)
    }

    /// Whether it counts as true in a condition.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Undefined | Value::Null => false,
            Value::Flag(flag) => *flag,
            Value::Number(number) => *number != 0.0 && !number.is_nan(),
            Value::Text(text) => !text.as_str().is_empty(),
            Value::List(_) | Value::Object(_) | Value::Function(_) => true,
        }
    }

    /// `String(value)`
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut left = Left {
            bytes: LONGEST,
            steps: LONGEST,
        };
        self.write(&mut text, &mut left);
        text
    }

    /// Adds the value as text. False if that is more than what is left.
    pub(crate) fn write(&self, into: &mut String, left: &mut Left) -> bool {
        self.write_nested(into, left, DEPTH)
    }

    fn write_nested(&self, into: &mut String, left: &mut Left, depth: u32) -> bool {
        match self {
            Value::Undefined => left.add(into, "undefined"),
            Value::Null => left.add(into, "null"),
            Value::Flag(true) => left.add(into, "true"),
            Value::Flag(false) => left.add(into, "false"),
            Value::Number(number) => {
                let before = into.len();
                number::write(*number, into);
                left.take(into.len() - before, NUMBER)
            }
            Value::Text(text) => left.add(into, text.as_str()),
            Value::Object(object) => {
                if !left.take(0, 4) {
                    return false;
                }
                // A thrown error says what happened.
                let message = object
                    .0
                    .with_table(|table| match table.get_name("message") {
                        Some(Value::Text(text)) => Some(text.clone()),
                        _ => None,
                    });
                match (message, object.get("name")) {
                    (Some(message), Some(Value::Text(name))) => {
                        left.add(into, name.as_str())
                            && left.add(into, ": ")
                            && left.add(into, message.as_str())
                    }
                    _ => left.add(into, "[object Object]"),
                }
            }
            Value::Function(Function(Callable::Set(_))) => left.add(into, "[object Set]"),
            Value::Function(Function(Callable::Map(_))) => left.add(into, "[object Map]"),
            Value::Function(_) => left.add(into, "function"),
            Value::List(_) if depth == 0 => true,
            Value::List(list) => list.0.with_list(|items| {
                items.iter().enumerate().all(|(index, item)| {
                    // An empty list costs something as well.
                    left.take(0, 1)
                        && (index == 0 || left.add(into, ","))
                        && (item.is_nothing() || item.write_nested(into, left, depth - 1))
                })
            }),
        }
    }

    /// `Number(value)`
    pub fn number(&self) -> f64 {
        match self {
            Value::Undefined | Value::Object(_) | Value::Function(_) => f64::NAN,
            Value::Null => 0.0,
            Value::Flag(flag) => f64::from(u8::from(*flag)),
            Value::Number(number) => *number,
            Value::Text(text) => number::read(text.as_str()),
            Value::List(list) => match list.len() {
                0 => 0.0,
                1 => list.get(0).map_or(0.0, |only| match only {
                    Value::List(_) => f64::NAN,
                    only if only.is_nothing() => 0.0,
                    only => only.number(),
                }),
                _ => f64::NAN,
            },
        }
    }

    /// `===`
    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Flag(a), Value::Flag(b)) => a == b,
            (
                Value::Function(Function(Callable::BuiltIn(a))),
                Value::Function(Function(Callable::BuiltIn(b))),
            ) => a == b,
            (
                Value::Function(Function(Callable::Space(a))),
                Value::Function(Function(Callable::Space(b))),
            ) => a == b,
            (
                Value::Function(Function(Callable::Ability(a))),
                Value::Function(Function(Callable::Ability(b))),
            ) => a == b,
            _ => self.address() != 0 && self.address() == other.address(),
        }
    }

    /// Whether both are the same key of a `Map` or are found by `includes`.
    pub(crate) fn is_key(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
            _ => self.same(other),
        }
    }

    /// Where something shared is. 0 for everything else.
    pub(crate) fn address(&self) -> usize {
        self.shared().map_or(0, |shared| Rc::as_ptr(shared).addr())
    }

    /// Whether everything inside is equal, also in different lists.
    pub fn equal(&self, other: &Value) -> bool {
        let mut waiting = alloc::vec![(self.clone(), other.clone())];
        let mut known = BTreeSet::new();
        while let Some((a, b)) = waiting.pop() {
            let content = matches!(
                (&a, &b),
                (Value::List(_), Value::List(_))
                    | (Value::Object(_), Value::Object(_))
                    | (
                        Value::Function(Function(Callable::Set(_))),
                        Value::Function(Function(Callable::Set(_)))
                    )
                    | (
                        Value::Function(Function(Callable::Map(_))),
                        Value::Function(Function(Callable::Map(_)))
                    )
            );
            let (Some(left), Some(right)) = (a.shared(), b.shared()) else {
                if a.is_key(&b) {
                    continue;
                }
                return false;
            };
            if Rc::ptr_eq(left, right) {
                continue;
            }
            if !content {
                return false;
            }
            if !known.insert((a.address(), b.address())) {
                continue;
            }
            let equal = match (&*left.body.borrow(), &*right.body.borrow()) {
                (Body::List(left), Body::List(right)) => {
                    left.len() == right.len()
                        && left
                            .iter()
                            .zip(right)
                            .all(|(a, b)| later(a, b, &mut waiting, &mut known))
                }
                (Body::Table(left), Body::Table(right)) => {
                    left.len() == right.len()
                        && left.entries().zip(right.entries()).all(|(a, b)| {
                            later(a.0, b.0, &mut waiting, &mut known)
                                && later(a.1, b.1, &mut waiting, &mut known)
                        })
                }
                _ => false,
            };
            if !equal {
                return false;
            }
        }
        true
    }

    /// What it is, for messages.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Value::Undefined => "undefined",
            Value::Null => "null",
            Value::Flag(_) => "true or false",
            Value::Number(_) => "a number",
            Value::Text(_) => "a text",
            Value::List(_) => "a list",
            Value::Object(_) => "an object",
            Value::Function(Function(Callable::Set(_))) => "a Set",
            Value::Function(Function(Callable::Map(_))) => "a Map",
            Value::Function(Function(Callable::Ability(_))) => "an ability",
            Value::Function(_) => "a function",
        }
    }
}

/// Compares what is simple at once and keeps the rest for later.
fn later(
    a: &Value,
    b: &Value,
    waiting: &mut Vec<(Value, Value)>,
    known: &mut BTreeSet<(usize, usize)>,
) -> bool {
    if let (Value::Text(a), Value::Text(b)) = (a, b)
        && a.as_str().len() >= LONG
        && a.work_to_compare(b) > 0
    {
        let places = (Rc::as_ptr(&a.0).addr(), Rc::as_ptr(&b.0).addr());
        return !known.insert(places) || a == b;
    }
    if a.shared().is_some() && b.shared().is_some() {
        waiting.push((a.clone(), b.clone()));
        return true;
    }
    a.is_key(b)
}
