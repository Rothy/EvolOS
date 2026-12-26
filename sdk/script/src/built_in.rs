//! What the language brings along: `Math`, `JSON`, the methods of a list and
//! so on.

use alloc::boxed::Box;
use core::{fmt, ptr};

use crate::{
    limits::{Limits, Result},
    prelude,
    value::{Callable, Function, Value},
};

mod lists;
mod math;
mod numbers;
mod objects;
mod order;
mod sets;
mod texts;

pub use lists::{listed, new_length};
pub use math::raise;
pub use objects::{contains, entries, error_of, is_error, key, message, put_all};

/// The value before the point and the arguments.
type Native = fn(&mut Limits, &Value, &[Value]) -> Result;

#[derive(Clone, Copy)]
pub enum Run {
    Native(Native),
    /// The place of a function of the [`prelude`]. It gets the value before
    /// the point as its first argument.
    Written(usize),
    /// The same for one that calls the function it gets.
    Calling(usize),
    /// The first one without a function, the other one with it.
    Either(Native, usize),
}

pub struct Entry {
    pub name: &'static str,
    pub run: Run,
}

/// Equal if it is the same entry of the same table.
#[derive(Clone, Copy)]
pub struct BuiltIn(pub &'static Entry);

/// A name such as `Math`.
pub struct Names {
    pub name: &'static str,
    /// What `Number(…)` does.
    call: Option<Entry>,
    functions: &'static [Entry],
    numbers: &'static [(&'static str, f64)],
}

impl Names {
    pub fn is_callable(&self) -> bool {
        self.call.is_some()
    }
}

#[derive(Clone, Copy)]
pub struct Space(pub &'static Names);

impl PartialEq for BuiltIn {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.0, other.0)
    }
}

impl fmt::Debug for BuiltIn {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0.name)
    }
}

impl PartialEq for Space {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.0, other.0)
    }
}

impl fmt::Debug for Space {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0.name)
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name)
    }
}

const fn native(name: &'static str, run: Native) -> Entry {
    let run = Run::Native(run);
    Entry { name, run }
}

const fn written(name: &'static str, function: &str) -> Entry {
    let run = Run::Written(prelude::place(function));
    Entry { name, run }
}

const fn calling(name: &'static str, function: &str) -> Entry {
    let run = Run::Calling(prelude::place(function));
    Entry { name, run }
}

const fn either(name: &'static str, run: Native, function: &str) -> Entry {
    let run = Run::Either(run, prelude::place(function));
    Entry { name, run }
}

const fn names(
    name: &'static str,
    functions: &'static [Entry],
    numbers: &'static [(&'static str, f64)],
) -> Names {
    Names {
        name,
        call: None,
        functions,
        numbers,
    }
}

const fn callable(
    name: &'static str,
    call: Native,
    functions: &'static [Entry],
    numbers: &'static [(&'static str, f64)],
) -> Names {
    Names {
        name,
        call: Some(native(name, call)),
        functions,
        numbers,
    }
}

static SPACES: &[Names] = &[
    names("Math", math::FUNCTIONS, math::NUMBERS),
    names("JSON", objects::JSON, &[]),
    names("console", objects::CONSOLE, &[]),
    callable("Object", objects::object, objects::FUNCTIONS, &[]),
    callable("Array", lists::array, lists::FUNCTIONS, &[]),
    callable("String", texts::string, texts::FUNCTIONS, &[]),
    callable(
        "Number",
        numbers::number,
        numbers::FUNCTIONS,
        numbers::NUMBERS,
    ),
    callable("Boolean", numbers::flag, &[], &[]),
    callable("Set", sets::set, &[], &[]),
    callable("Map", sets::map, sets::FUNCTIONS, &[]),
    callable("Error", objects::error, &[], &[]),
    callable("TypeError", objects::type_error, &[], &[]),
    callable("RangeError", objects::range_error, &[], &[]),
];

static GLOBALS: &[Entry] = &[
    native("parseInt", numbers::parse_int),
    native("parseFloat", numbers::parse_float),
    native("isNaN", numbers::is_nan),
    native("isFinite", numbers::is_finite),
    native("structuredClone", objects::structured_clone),
];

/// The methods with one name, for each kind of value before the point.
#[derive(Clone, Copy, Debug, Default)]
pub struct Methods {
    text: Option<&'static Entry>,
    list: Option<&'static Entry>,
    object: Option<&'static Entry>,
    number: Option<&'static Entry>,
    set: Option<&'static Entry>,
    map: Option<&'static Entry>,
}

impl Methods {
    pub fn of(&self, value: &Value) -> Option<&'static Entry> {
        match value {
            Value::Text(_) => self.text,
            Value::List(_) => self.list,
            Value::Object(_) => self.object,
            Value::Number(_) | Value::Flag(_) => self.number,
            Value::Function(Function(Callable::Set(_))) => self.set,
            Value::Function(Function(Callable::Map(_))) => self.map,
            _ => None,
        }
    }
}

fn find(entries: &'static [Entry], name: &str) -> Option<&'static Entry> {
    entries.iter().find(|entry| entry.name == name)
}

pub fn methods(name: &str) -> Option<Box<Methods>> {
    let methods = Methods {
        text: find(texts::METHODS, name),
        list: find(lists::METHODS, name),
        object: find(objects::METHODS, name),
        number: find(numbers::METHODS, name),
        set: find(sets::SETS, name),
        map: find(sets::MAPS, name),
    };
    let is_known = methods.text.is_some()
        || methods.list.is_some()
        || methods.object.is_some()
        || methods.number.is_some()
        || methods.set.is_some()
        || methods.map.is_some();
    is_known.then(|| Box::new(methods))
}

/// What a name of the language stands for.
pub fn global(name: &str) -> Option<Value> {
    if let Some(space) = SPACES.iter().find(|space| space.name == name) {
        return Some(Value::Function(Function(Callable::Space(Space(space)))));
    }
    find(GLOBALS, name).map(function)
}

fn function(entry: &'static Entry) -> Value {
    Value::Function(Function(Callable::BuiltIn(BuiltIn(entry))))
}

/// What `Math.floor` or `Math.PI` stands for.
pub fn member(space: &Value, name: &str) -> Option<Value> {
    let Value::Function(Function(Callable::Space(Space(names)))) = space else {
        return None;
    };
    let number = names.numbers.iter().find(|(known, _)| *known == name);
    if let Some((_, number)) = number {
        return Some(Value::Number(*number));
    }
    find(names.functions, name).map(function)
}

/// What runs if a value of the language is called.
pub fn called(value: &Value) -> Option<BuiltIn> {
    match value {
        Value::Function(Function(Callable::BuiltIn(entry))) => Some(*entry),
        Value::Function(Function(Callable::Space(Space(names)))) => {
            names.call.as_ref().map(BuiltIn)
        }
        _ => None,
    }
}

/// The argument at this place. Undefined if it is missing.
fn at(arguments: &[Value], place: usize) -> &Value {
    arguments.get(place).unwrap_or(&Value::Undefined)
}

/// A whole number, as methods read a place or a count.
fn whole(limits: &mut Limits, value: &Value) -> Result<f64> {
    let number = limits.number(value)?;
    Ok(if number.is_nan() {
        0.0
    } else {
        libm::trunc(number)
    })
}

/// A place in something of this length. Negative ones count from the end.
fn place(limits: &mut Limits, value: &Value, len: usize, missing: usize) -> Result<usize> {
    if matches!(value, Value::Undefined) {
        return Ok(missing);
    }
    let place = whole(limits, value)?;
    Ok(if place < 0.0 {
        (len as f64 + place).max(0.0) as usize
    } else {
        (place as usize).min(len)
    })
}

fn count(number: usize) -> Value {
    Value::Number(number as f64)
}

/// `indexOf` and its relatives.
fn found(place: Option<usize>) -> Value {
    place.map_or(Value::Number(-1.0), count)
}
