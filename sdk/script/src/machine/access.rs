//! Reads and writes what is inside of a value.

use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::mem;

use crate::{
    built_in::{self, entries, listed, new_length},
    code::Code,
    heap::Shared,
    limits::{Limits, Result, fail, short},
    number,
    table::Table,
    value::{Callable, Function, HASHED, Object, Value},
};

/// An instruction, for the words that its message needs.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub code: &'a Code,
    pub at: usize,
}

impl Place<'_> {
    /// `card, which is undefined` or only `undefined`
    pub fn describe(&self, value: &Value) -> String {
        match self.code.about(self.at) {
            Some(words) => format!("{words}, which is {}", value.kind()),
            None => value.kind().into(),
        }
    }
}

/// `object.name`
pub fn member(limits: &mut Limits, object: &Value, name: &Value, place: Place) -> Result {
    if let Value::Object(object) = object {
        let value = object.0.with_table(|table| table.get(name).cloned());
        return Ok(value.unwrap_or(Value::Undefined));
    }
    let text = name.as_text().unwrap_or_default();
    Ok(match object {
        Value::List(list) if text == "length" => Value::Number(list.len() as f64),
        Value::Text(content) if text == "length" => Value::Number(content.count() as f64),
        Value::List(_) | Value::Text(_) => match number::read_place(text) {
            Some(index) => return item(limits, object, index),
            None => Value::Undefined,
        },
        Value::Function(Function(Callable::Set(shared) | Callable::Map(shared)))
            if text == "size" =>
        {
            Value::Number(shared.with_table(Table::len) as f64)
        }
        Value::Function(Function(Callable::Space(_))) => {
            built_in::member(object, text).unwrap_or(Value::Undefined)
        }
        Value::Function(Function(Callable::Ability(_))) => {
            return fail(format!(
                "{text} of an ability can only be called, as in {}.{text}().",
                place.code.about(place.at).unwrap_or("time")
            ));
        }
        Value::Undefined | Value::Null => {
            return fail(format!("Cannot read {text} of {}.", place.describe(object)));
        }
        _ => Value::Undefined,
    })
}

/// `object[key]`
pub fn index(limits: &mut Limits, object: &Value, key: &Value, place: Place) -> Result {
    if let Value::Number(index) = key
        && matches!(object, Value::List(_) | Value::Text(_))
    {
        if *index < 0.0 || *index != libm::trunc(*index) {
            return Ok(Value::Undefined);
        }
        return item(limits, object, *index as usize);
    }
    let name = built_in::key(limits, key)?;
    member(limits, object, &name, place)
}

fn item(limits: &mut Limits, object: &Value, index: usize) -> Result {
    let item = match object {
        Value::List(list) => list.get(index),
        Value::Text(text) if index < text.count() => {
            if text.count() != text.as_str().len() {
                limits.charge(index / HASHED)?;
            }
            Some(limits.text(text.part(index, index + 1)))
        }
        _ => None,
    };
    Ok(item.unwrap_or(Value::Undefined))
}

/// `object[key] = value`
pub fn set(
    limits: &mut Limits,
    object: &Value,
    key: &Value,
    value: Value,
    place: Place,
) -> Result<()> {
    if object.shared().is_some_and(|shared| shared.frozen.get()) {
        return Ok(());
    }
    match object {
        Value::List(list) => {
            let index = match key {
                Value::Number(number) => {
                    let index = *number as usize;
                    (index as f64 == *number).then_some(index)
                }
                Value::Text(text) if text.as_str() == "length" => {
                    let length = limits.number(&value)?;
                    return set_length(limits, &list.0, length);
                }
                _ => number::read_place(limits.string(key)?.as_str()),
            };
            let Some(index) = index else {
                let key = limits.string(key)?;
                return fail(format!("{} is no place in a list.", short(key.as_str())));
            };
            let len = list.len();
            if index > len {
                set_length(limits, &list.0, index as f64)?;
            }
            if index >= len {
                limits.grow(&list.0)?;
            }
            // The old value is dropped when nothing is borrowed any more.
            drop(list.0.change_list(|items| match items.get_mut(index) {
                Some(item) => mem::replace(item, value),
                None => {
                    items.push(value);
                    Value::Undefined
                }
            }));
            Ok(())
        }
        Value::Object(object) => {
            let key = built_in::key(limits, key)?;
            put(limits, object, key, value)
        }
        Value::Undefined | Value::Null => {
            let key = limits.string(key)?;
            fail(format!(
                "Cannot write {} of {}.",
                short(key.as_str()),
                place.describe(object)
            ))
        }
        _ => {
            let key = limits.string(key)?;
            fail(format!(
                "Cannot write {}, because this is {}.",
                short(key.as_str()),
                object.kind()
            ))
        }
    }
}

fn set_length(limits: &mut Limits, list: &Rc<Shared>, length: f64) -> Result<()> {
    let length = new_length(length)?;
    let more = length.saturating_sub(list.with_list(<[Value]>::len));
    limits.items(more)?;
    let mut removed = Vec::new();
    list.change_list(|items| {
        if length < items.len() {
            removed = items.split_off(length);
        }
        items.resize(length, Value::Undefined);
    });
    Ok(())
}

/// `delete object[key]`
pub fn delete(limits: &mut Limits, object: &Value, key: &Value, place: Place) -> Result {
    match object {
        Value::Object(object) if !object.0.frozen.get() => {
            let key = built_in::key(limits, key)?;
            object.0.change_table(|table| table.remove(&key));
        }
        Value::List(list) if !list.0.frozen.get() => {
            let index = number::read_place(limits.string(key)?.as_str());
            if index.is_some_and(|index| index < list.len()) {
                set(limits, object, key, Value::Undefined, place)?;
            }
        }
        Value::Undefined | Value::Null => {
            return fail(format!("Cannot delete from {}.", place.describe(object)));
        }
        _ => return Ok(Value::Flag(object.shared().is_none())),
    }
    Ok(Value::Flag(true))
}

/// What a loop goes through.
pub fn each(limits: &mut Limits, value: Value, names: bool, place: Place) -> Result {
    if names {
        if value.is_nothing() || matches!(value, Value::Function(_)) {
            return Ok(limits.list(Vec::new()));
        }
        let names = entries(limits, &value, "keys")?;
        return Ok(limits.list(names.into_iter().map(|(name, _)| name).collect()));
    }
    let is_right = matches!(
        value,
        Value::List(_)
            | Value::Text(_)
            | Value::Function(Function(Callable::Set(_) | Callable::Map(_)))
    );
    if is_right {
        return Ok(value);
    }
    listed(limits, &value, place.code.about(place.at))
}

/// The next value of a loop, and where it goes on.
pub fn next(limits: &mut Limits, value: &Value, at: usize) -> Result<Option<(Value, usize)>> {
    Ok(match value {
        Value::List(list) => list.get(at).map(|item| (item, at + 1)),
        Value::Text(text) => {
            let rest = text.as_str().get(at..);
            let letter = rest.and_then(|rest| rest.chars().next());
            letter.map(|letter| {
                let end = at + letter.len_utf8();
                (limits.text(&text.as_str()[at..end]), end)
            })
        }
        Value::Function(Function(Callable::Set(shared) | Callable::Map(shared))) => {
            let found = shared.with_table(|table| {
                let (next, key, value) = table.after(at)?;
                Some((next, key.clone(), value.clone()))
            });
            // There may have been many gaps.
            limits.charge(0)?;
            let is_map = matches!(value, Value::Function(Function(Callable::Map(_))));
            found.map(|(next, key, value)| match is_map {
                true => (limits.list(alloc::vec![key, value]), next),
                false => (key, next),
            })
        }
        _ => None,
    })
}

/// An object with everything but some names.
pub fn without(limits: &mut Limits, object: &Value, names: &[Value]) -> Result {
    let mut left = Table::default();
    for name in names {
        left.set(built_in::key(limits, name)?, Value::Null);
    }
    let mut table = Table::default();
    for (key, value) in entries(limits, object, "entries")? {
        limits.key(&key)?;
        if left.get(&key).is_none() {
            table.set(key, value);
        }
    }
    limits.room(table.bytes())?;
    Ok(limits.object(table))
}

/// Writes a value under a name. Nothing may be borrowed here.
pub fn put(limits: &mut Limits, object: &Object, name: Value, value: Value) -> Result<()> {
    limits.grow(&object.0)?;
    object.0.change_table(|table| table.set(name, value));
    Ok(())
}
