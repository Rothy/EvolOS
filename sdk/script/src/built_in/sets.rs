//! `Set` and `Map`.

use alloc::vec::Vec;

use super::{Entry, Value, at, calling, lists, native, objects::as_table};
use crate::{
    heap::{Body, Shared},
    limits::{Limits, Result, fail},
    table::Table,
    value::{Callable, Function},
};

pub static FUNCTIONS: &[Entry] = &[calling("groupBy", "groupInMap")];

pub static SETS: &[Entry] = &[
    native("add", |limits, value, arguments| {
        put(limits, value, at(arguments, 0), at(arguments, 0))
    }),
    native("has", has),
    native("delete", delete),
    native("clear", clear),
    native("values", keys),
    native("keys", keys),
    native("entries", |limits, value, _| {
        let entries = all(limits, value, |key, _| (key.clone(), key.clone()))?;
        pairs(limits, entries)
    }),
    calling("forEach", "forEachIn"),
    native("union", |limits, value, arguments| {
        let mut table = copy(limits, value)?;
        let other = copy(limits, at(arguments, 0))?;
        for (key, value) in other.into_entries() {
            table.set(key, value);
        }
        Ok(new_set(limits, table))
    }),
    native("intersection", |limits, value, arguments| {
        let other = copy(limits, at(arguments, 0))?;
        kept(limits, value, |key| other.get(key).is_some())
    }),
    native("difference", |limits, value, arguments| {
        let other = copy(limits, at(arguments, 0))?;
        kept(limits, value, |key| other.get(key).is_none())
    }),
    native("isSubsetOf", |limits, value, arguments| {
        let other = copy(limits, at(arguments, 0))?;
        let mut mine = copy(limits, value)?.into_entries();
        Ok(Value::Flag(mine.all(|(key, _)| other.get(&key).is_some())))
    }),
    native("isSupersetOf", |limits, value, arguments| {
        let mine = copy(limits, value)?;
        let mut other = copy(limits, at(arguments, 0))?.into_entries();
        Ok(Value::Flag(other.all(|(key, _)| mine.get(&key).is_some())))
    }),
];

pub static MAPS: &[Entry] = &[
    native("get", |_, value, arguments| {
        let found = as_table(value)
            .and_then(|shared| shared.with_table(|table| table.get(at(arguments, 0)).cloned()));
        Ok(found.unwrap_or(Value::Undefined))
    }),
    native("set", |limits, value, arguments| {
        put(limits, value, at(arguments, 0), at(arguments, 1))
    }),
    native("has", has),
    native("delete", delete),
    native("clear", clear),
    native("keys", keys),
    native("values", |limits, value, _| {
        let values = all(limits, value, |_, value| value.clone())?;
        Ok(limits.list(values))
    }),
    native("entries", |limits, value, _| {
        let entries = all(limits, value, |key, value| (key.clone(), value.clone()))?;
        pairs(limits, entries)
    }),
    calling("forEach", "forEachIn"),
];

fn put(limits: &mut Limits, value: &Value, key: &Value, item: &Value) -> Result {
    let Some(shared) = as_table(value) else {
        return fail("This is no Set and no Map.");
    };
    // The table can double.
    if shared.with_table(Table::len).is_power_of_two() {
        limits.room(shared.with_table(Table::bytes))?;
    }
    shared.change_table(|table| {
        // Zero has no sign as a key.
        let key = match key {
            Value::Number(number) => Value::Number(number + 0.0),
            other => other.clone(),
        };
        table.set(key, item.clone());
    });
    Ok(value.clone())
}

fn has(_: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    let is_there = as_table(value)
        .is_some_and(|shared| shared.with_table(|table| table.get(at(arguments, 0)).is_some()));
    Ok(Value::Flag(is_there))
}

fn delete(_: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    let shared = as_table(value);
    let removed =
        shared.and_then(|shared| shared.change_table(|table| table.remove(at(arguments, 0))));
    Ok(Value::Flag(removed.unwrap_or(false)))
}

fn clear(_: &mut Limits, value: &Value, _: &[Value]) -> Result {
    if let Some(shared) = as_table(value) {
        // The old content is dropped when nothing is borrowed any more.
        drop(shared.change_table(core::mem::take));
    }
    Ok(Value::Undefined)
}

fn keys(limits: &mut Limits, value: &Value, _: &[Value]) -> Result {
    let keys = all(limits, value, |key, _| key.clone())?;
    Ok(limits.list(keys))
}

fn all<T>(
    limits: &mut Limits,
    value: &Value,
    pick: impl Fn(&Value, &Value) -> T,
) -> Result<Vec<T>> {
    let Some(shared) = as_table(value) else {
        return Ok(Vec::new());
    };
    limits.items(shared.with_table(Table::len).saturating_mul(2))?;
    Ok(shared.with_table(|table| {
        let entries = table.entries();
        entries.map(|(key, value)| pick(key, value)).collect()
    }))
}

fn pairs(limits: &mut Limits, entries: Vec<(Value, Value)>) -> Result {
    limits.items(entries.len().saturating_mul(8))?;
    let entries = entries.into_iter();
    let entries: Vec<Value> = entries
        .map(|(key, value)| limits.list(alloc::vec![key, value]))
        .collect();
    Ok(limits.list(entries))
}

fn copy(limits: &mut Limits, value: &Value) -> Result<Table> {
    let Some(shared) = as_table(value) else {
        return fail("This method needs another Set.");
    };
    limits.items(shared.with_table(Table::len).saturating_mul(4))?;
    Ok(shared.with_table(Table::clone))
}

fn kept(limits: &mut Limits, value: &Value, is_kept: impl Fn(&Value) -> bool) -> Result {
    let mut table = Table::default();
    for (key, value) in copy(limits, value)?.into_entries() {
        if is_kept(&key) {
            table.set(key, value);
        }
    }
    Ok(new_set(limits, table))
}

fn new_set(limits: &Limits, table: Table) -> Value {
    let shared = Shared::new(Some(&limits.heap), Body::Table(table));
    Value::Function(Function(Callable::Set(shared)))
}

/// `new Set(values)`
pub fn set(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let set = new_set(limits, Table::default());
    for item in given(limits, at(arguments, 0))? {
        limits.charge(1)?;
        put(limits, &set, &item, &item)?;
    }
    Ok(set)
}

/// `new Map(entries)`
pub fn map(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let shared = Shared::new(Some(&limits.heap), Body::Table(Table::default()));
    let map = Value::Function(Function(Callable::Map(shared)));
    for entry in given(limits, at(arguments, 0))? {
        limits.charge(1)?;
        let Value::List(entry) = entry else {
            return fail("new Map needs a list of [key, value].");
        };
        let (key, value) = (entry.get(0), entry.get(1));
        let (key, value) = (
            key.unwrap_or(Value::Undefined),
            value.unwrap_or(Value::Undefined),
        );
        put(limits, &map, &key, &value)?;
    }
    Ok(map)
}

fn given(limits: &mut Limits, value: &Value) -> Result<Vec<Value>> {
    if value.is_nothing() {
        return Ok(Vec::new());
    }
    match lists::listed(limits, value, None)? {
        Value::List(list) => Ok(list.items()),
        _ => Ok(Vec::new()),
    }
}
