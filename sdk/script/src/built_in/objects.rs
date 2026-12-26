//! `Object`, `JSON`, errors and copies.

use alloc::{format, rc::Rc, string::String, vec::Vec};

use super::{Entry, Value, at, calling, count, lists, native, whole};
use crate::{
    copy::Copier,
    heap::{Heap, Shared},
    json,
    limits::{Limits, Result, Stop, TOO_LARGE, fail},
    table::Table,
    value::{Callable, Function},
};

pub static CONSOLE: &[Entry] = &[
    native("log", nothing),
    native("info", nothing),
    native("warn", nothing),
    native("error", nothing),
    native("debug", nothing),
];

pub static JSON: &[Entry] = &[
    native("stringify", |limits, _, arguments| {
        let names = match at(arguments, 1) {
            Value::List(names) => Some(names.items()),
            other if other.is_nothing() => None,
            _ => return fail("JSON.stringify only takes a list of names as its second argument."),
        };
        let indent = match at(arguments, 2) {
            Value::Text(indent) => indent.part(0, 10).into(),
            Value::Number(count) => " ".repeat(count.clamp(0.0, 10.0) as usize),
            _ => String::new(),
        };
        // It is counted at the end, so it may only fill half of the rest.
        let most = limits.heap.room() / 2;
        let text = json::stringify(at(arguments, 0), names.as_deref(), &indent, most);
        match text {
            Ok(Some(text)) => {
                limits.charge(text.len() / 2)?;
                Ok(limits.text(text))
            }
            Ok(None) => Ok(Value::Undefined),
            Err(json::Trouble::ContainsItself) => {
                fail("JSON cannot hold something that contains itself.")
            }
            Err(json::Trouble::TooDeep) => fail("This is nested too deep for JSON."),
            Err(json::Trouble::TooLong) => Err(TOO_LARGE),
        }
    }),
    native("parse", |limits, _, arguments| {
        if !at(arguments, 1).is_nothing() {
            return fail("JSON.parse only takes a text.");
        }
        let text = limits.string(at(arguments, 0))?;
        limits.charge(text.as_str().len())?;
        let most = limits.heap.room() / JSON_BYTES;
        let read = json::read_some(text.as_str(), most);
        match read {
            Ok(json) => {
                let value = json.value_in(Some(&limits.heap));
                limits.room(0)?;
                Ok(value)
            }
            Err(problem) => fail(format!(
                "This is no JSON: {} (line {}, column {})",
                problem.text, problem.line, problem.column
            )),
        }
    }),
];

/// What a small value of a JSON text needs while it is read.
const JSON_BYTES: usize = 64;

pub static FUNCTIONS: &[Entry] = &[
    native("keys", |limits, _, arguments| {
        let keys = entries(limits, at(arguments, 0), "keys")?;
        let keys = keys.into_iter().map(|(key, _)| key).collect();
        Ok(limits.list(keys))
    }),
    native("values", |limits, _, arguments| {
        let values = entries(limits, at(arguments, 0), "values")?;
        let values = values.into_iter().map(|(_, value)| value).collect();
        Ok(limits.list(values))
    }),
    native("entries", |limits, _, arguments| {
        let mut listed = Vec::new();
        for (key, value) in entries(limits, at(arguments, 0), "entries")? {
            limits.items(4)?;
            listed.push(limits.list(alloc::vec![key, value]));
        }
        Ok(limits.list(listed))
    }),
    native("fromEntries", |limits, _, arguments| {
        let list = lists::listed(limits, at(arguments, 0), None)?;
        let Value::List(list) = list else {
            return Ok(Value::Undefined);
        };
        limits.items(list.len().saturating_mul(4))?;
        let mut table = Table::default();
        for entry in list.items() {
            let Value::List(entry) = entry else {
                return fail("Object.fromEntries needs a list of [name, value].");
            };
            let name = key(limits, &entry.get(0).unwrap_or(Value::Undefined))?;
            table.set(name, entry.get(1).unwrap_or(Value::Undefined));
        }
        Ok(limits.object(table))
    }),
    native("assign", |limits, _, arguments| {
        let target = at(arguments, 0);
        for source in arguments.iter().skip(1) {
            put_all(limits, target, source)?;
        }
        Ok(target.clone())
    }),
    native("freeze", |_, _, arguments| {
        if let Some(shared) = at(arguments, 0).shared() {
            shared.frozen.set(true);
        }
        Ok(at(arguments, 0).clone())
    }),
    native("isFrozen", |_, _, arguments| {
        let shared = at(arguments, 0).shared();
        Ok(Value::Flag(shared.is_none_or(|shared| shared.frozen.get())))
    }),
    native("is", |_, _, arguments| {
        let (one, other) = (at(arguments, 0), at(arguments, 1));
        Ok(Value::Flag(match (one, other) {
            (Value::Number(one), Value::Number(other)) => {
                one.to_bits() == other.to_bits() || one.is_nan() && other.is_nan()
            }
            _ => one.same(other),
        }))
    }),
    native("hasOwn", |limits, _, arguments| {
        has(limits, at(arguments, 0), at(arguments, 1))
    }),
    calling("groupBy", "groupBy"),
];

pub static METHODS: &[Entry] = &[
    native("hasOwnProperty", |limits, value, arguments| {
        has(limits, value, at(arguments, 0))
    }),
    native("toString", |limits, value, _| {
        Ok(Value::Text(limits.string(value)?))
    }),
];

fn nothing(_: &mut Limits, _: &Value, _: &[Value]) -> Result {
    Ok(Value::Undefined)
}

pub fn object(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    match at(arguments, 0) {
        value if value.is_nothing() => Ok(limits.object(Table::default())),
        value => Ok(value.clone()),
    }
}

fn make_error(limits: &mut Limits, name: &str, arguments: &[Value]) -> Result {
    let message = match at(arguments, 0) {
        Value::Undefined => limits.text(""),
        message => Value::Text(limits.string(message)?),
    };
    Ok(error_of(limits, name, message))
}

/// The value that `catch` gets.
pub fn error_of(limits: &Limits, name: &str, message: Value) -> Value {
    let mut table = Table::default();
    table.set(limits.text("name"), limits.text(name));
    table.set(limits.text("message"), message);
    limits.object(table)
}

pub fn error(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    make_error(limits, "Error", arguments)
}

pub fn type_error(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    make_error(limits, "TypeError", arguments)
}

pub fn range_error(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    make_error(limits, "RangeError", arguments)
}

pub fn structured_clone(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    copied(limits, at(arguments, 0), Copier::thawing)
}

fn copied(limits: &mut Limits, value: &Value, copier: fn(&Rc<Heap>) -> Copier) -> Result {
    let before = limits.heap.room();
    let copied = copier(&limits.heap).copy(value);
    limits.charge(before.saturating_sub(limits.heap.room()) / 64)?;
    copied.ok_or(TOO_LARGE)
}

/// A value as the name of an entry.
pub fn key(limits: &mut Limits, value: &Value) -> Result {
    Ok(Value::Text(limits.string(value)?))
}

/// The names and values in anything, in the order of JavaScript.
pub fn entries(limits: &mut Limits, value: &Value, name: &str) -> Result<Vec<(Value, Value)>> {
    match value {
        Value::Object(object) => {
            limits.items(object.0.with_table(Table::len).saturating_mul(2))?;
            Ok(object.0.with_table(Table::listed))
        }
        Value::List(list) => {
            limits.items(list.len().saturating_mul(6))?;
            let items = list.items().into_iter().enumerate();
            let entry = |(index, item)| (limits.text(count(index).text()), item);
            Ok(items.map(entry).collect())
        }
        Value::Text(_) => {
            let letters = lists::listed(limits, value, None)?;
            entries(limits, &letters, name)
        }
        Value::Undefined | Value::Null => {
            let kind = value.kind();
            fail(format!(
                "Object.{name} needs an object, but this is {kind}."
            ))
        }
        _ => Ok(Vec::new()),
    }
}

fn has(limits: &mut Limits, value: &Value, name: &Value) -> Result {
    if value.is_nothing() {
        return fail(format!(
            "This is {}, but an object is needed.",
            value.kind()
        ));
    }
    contains(limits, value, name)
}

/// `name in value`
pub fn contains(limits: &mut Limits, value: &Value, name: &Value) -> Result {
    let is_there = match value {
        Value::Object(object) => {
            let name = key(limits, name)?;
            object.0.with_table(|table| table.get(&name).is_some())
        }
        Value::List(list) => {
            let index = name.number();
            let is_place = index >= 0.0 && index < list.len() as f64 && whole(name) == index;
            is_place || name.as_text() == Some("length")
        }
        _ => false,
    };
    Ok(Value::Flag(is_there))
}

/// Adds all entries of one object to another, for `...` and `Object.assign`.
pub fn put_all(limits: &mut Limits, target: &Value, source: &Value) -> Result<()> {
    if source.is_nothing() {
        return Ok(());
    }
    let new = entries(limits, source, "assign")?;
    if let Value::List(list) = target {
        for (index, (_, item)) in new.into_iter().enumerate() {
            limits.items(1)?;
            list.0.change_list(|items| match items.get_mut(index) {
                Some(place) => *place = item,
                None => items.push(item),
            });
        }
        return Ok(());
    }
    let Value::Object(target) = target else {
        return fail(format!(
            "This is {}, but an object is needed.",
            target.kind()
        ));
    };
    if target.0.frozen.get() {
        return fail("This object is frozen, so nothing can be added.");
    }
    limits.items(new.len().saturating_mul(4))?;
    target.0.change_table(|table| {
        for (name, value) in new {
            table.set(name, value);
        }
    });
    Ok(())
}

/// The message in something that was thrown.
pub fn message(stop: &Stop) -> String {
    let value = match stop {
        Stop::Throw(value) => value,
        Stop::Fail(text) | Stop::End(text) => return text.clone(),
        Stop::Limit(text) => return (*text).into(),
    };
    if let Value::Object(object) = value
        && let Some(Value::Text(message)) = object.get("message")
    {
        return message.as_str().into();
    }
    value.text()
}

/// Whether this is something that `Error` made.
pub fn is_error(value: &Value) -> bool {
    let Value::Object(object) = value else {
        return false;
    };
    object.get("message").is_some() && object.get("name").is_some()
}

/// The content of a `Set` or a `Map`.
pub fn as_table(value: &Value) -> Option<&Rc<Shared>> {
    match value {
        Value::Function(Function(Callable::Set(shared) | Callable::Map(shared))) => Some(shared),
        _ => None,
    }
}
