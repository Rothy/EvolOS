//! `Set` and `Map`.

use alloc::{rc::Rc, vec::Vec};

use super::{Entry, Value, at, calling, lists, native, objects::as_table};
use crate::{
    heap::{Body, Shared},
    limits::{Limits, Result, fail},
    table::Table,
    value::{Callable, Function},
};

/// The bytes for one more value, also while the table grows.
const ENTRY: usize = 128;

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
        let other = other(at(arguments, 0))?;
        let count = other.with_table(Table::len);
        limits.charge(count * 2)?;
        limits.room(count.saturating_mul(ENTRY))?;
        other.with_table(|other| {
            for (key, value) in other.entries() {
                table.set(key.clone(), value.clone());
            }
        });
        Ok(new_set(limits, table))
    }),
    native("intersection", |limits, value, arguments| {
        kept(limits, value, at(arguments, 0), true)
    }),
    native("difference", |limits, value, arguments| {
        kept(limits, value, at(arguments, 0), false)
    }),
    native("isSubsetOf", |limits, value, arguments| {
        holds(limits, at(arguments, 0), value)
    }),
    native("isSupersetOf", |limits, value, arguments| {
        holds(limits, value, at(arguments, 0))
    }),
];

pub static MAPS: &[Entry] = &[
    native("get", |limits, value, arguments| {
        limits.key(at(arguments, 0))?;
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
    limits.key(key)?;
    limits.grow(shared)?;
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

fn has(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    limits.key(at(arguments, 0))?;
    let is_there = as_table(value)
        .is_some_and(|shared| shared.with_table(|table| table.get(at(arguments, 0)).is_some()));
    Ok(Value::Flag(is_there))
}

fn delete(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    limits.key(at(arguments, 0))?;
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
    limits.pairs(entries.len())?;
    let entries = entries.into_iter();
    let entries: Vec<Value> = entries
        .map(|(key, value)| limits.list(alloc::vec![key, value]))
        .collect();
    Ok(limits.list(entries))
}

fn copy(limits: &mut Limits, value: &Value) -> Result<Table> {
    let shared = other(value)?;
    limits.charge(shared.with_table(Table::len))?;
    limits.room(shared.with_table(Table::bytes))?;
    Ok(shared.with_table(Table::clone))
}

fn other(value: &Value) -> Result<&Rc<Shared>> {
    match as_table(value) {
        Some(shared) => Ok(shared),
        None => fail("This method needs another Set."),
    }
}

/// The values of a `Set` that another one has, or has not.
fn kept(limits: &mut Limits, value: &Value, by: &Value, is_kept: bool) -> Result {
    let by = other(by)?;
    let keys = all(limits, value, |key, _| key.clone())?;
    limits.charge(keys.len() * 4)?;
    limits.room(keys.len().saturating_mul(ENTRY))?;
    let mut table = Table::default();
    by.with_table(|by| {
        for key in keys {
            if by.get(&key).is_some() == is_kept {
                table.set(key.clone(), key);
            }
        }
    });
    Ok(new_set(limits, table))
}

/// Whether one `Set` has all values of another.
fn holds(limits: &mut Limits, large: &Value, small: &Value) -> Result {
    let (large, small) = (other(large)?, other(small)?);
    limits.charge(small.with_table(Table::len) * 2)?;
    let has_all = small.with_table(|small| {
        large.with_table(|large| small.entries().all(|(key, _)| large.get(key).is_some()))
    });
    Ok(Value::Flag(has_all))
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
        Value::List(list) => {
            limits.items(list.len())?;
            Ok(list.items())
        }
        _ => Ok(Vec::new()),
    }
}
