//! `Array` and the methods of lists. What calls a function is in the prelude.

use alloc::{format, string::String, vec::Vec};
use core::cmp::Ordering;

use super::{Entry, Value, at, calling, count, either, found, native, place, whole, written};
use crate::{
    limits::{Limits, Result, fail},
    table::Table,
    value::{Callable, Function},
};

/// The most items that `Array(count)` makes, and the longest list.
const MOST: f64 = 10_000_000.0;

pub static FUNCTIONS: &[Entry] = &[
    native("isArray", |_, _, arguments| {
        Ok(Value::Flag(matches!(at(arguments, 0), Value::List(_))))
    }),
    native("of", |limits, _, arguments| {
        Ok(limits.list(arguments.to_vec()))
    }),
    written("from", "arrayFrom"),
];

pub static METHODS: &[Entry] = &[
    native("push", |limits, value, arguments| {
        limits.items(arguments.len())?;
        change(value, "push", |items| {
            items.extend_from_slice(arguments);
            count(items.len())
        })
    }),
    native("pop", |_, value, _| {
        change(value, "pop", |items| {
            items.pop().unwrap_or(Value::Undefined)
        })
    }),
    native("shift", |limits, value, _| {
        limits.charge(len(value) / 16)?;
        change(value, "shift", |items| {
            if items.is_empty() {
                return Value::Undefined;
            }
            items.remove(0)
        })
    }),
    native("unshift", |limits, value, arguments| {
        limits.items(arguments.len())?;
        limits.charge(len(value) / 16)?;
        change(value, "unshift", |items| {
            items.splice(0..0, arguments.iter().cloned());
            count(items.len())
        })
    }),
    native("splice", |limits, value, arguments| {
        let (from, to) = cut(len(value), arguments);
        limits.items(to - from + arguments.len())?;
        limits.charge(len(value) / 16)?;
        let new = arguments.get(2..).unwrap_or_default();
        let removed = change_with(value, "splice", |items| {
            items.splice(from..to, new.iter().cloned()).collect()
        })?;
        Ok(limits.list(removed))
    }),
    native("toSpliced", |limits, value, arguments| {
        let mut items = copy(limits, value)?;
        let (from, to) = cut(items.len(), arguments);
        limits.items(arguments.len())?;
        let new = arguments.get(2..).unwrap_or_default();
        items.splice(from..to, new.iter().cloned());
        Ok(limits.list(items))
    }),
    native("with", |limits, value, arguments| {
        let mut items = copy(limits, value)?;
        let wanted = whole(at(arguments, 0));
        let index = if wanted < 0.0 {
            items.len() as f64 + wanted
        } else {
            wanted
        };
        let item = (index >= 0.0)
            .then(|| items.get_mut(index as usize))
            .flatten();
        let Some(item) = item else {
            return fail(format!("with({wanted}) is outside of the list."));
        };
        *item = at(arguments, 1).clone();
        Ok(limits.list(items))
    }),
    native("slice", |limits, value, arguments| {
        let len = len(value);
        let from = place(at(arguments, 0), len, 0);
        let to = place(at(arguments, 1), len, len).max(from);
        limits.items(to - from)?;
        Ok(limits.list(with(value, |items| items[from..to].to_vec())))
    }),
    native("concat", |limits, value, arguments| {
        let mut items = copy(limits, value)?;
        for argument in arguments {
            if matches!(argument, Value::List(_)) {
                limits.items(items.len() + len(argument))?;
                with(argument, |more| items.extend_from_slice(more));
            } else {
                items.push(argument.clone());
            }
        }
        Ok(limits.list(items))
    }),
    native("join", |limits, value, arguments| {
        let separator = match at(arguments, 0) {
            Value::Undefined => limits.string(&Value::new_text(","))?,
            separator => limits.string(separator)?,
        };
        let mut text = String::new();
        let mut index = 0;
        while let Some(item) = with(value, |items| items.get(index).cloned()) {
            if index > 0 {
                text.push_str(separator.as_str());
            }
            if !item.is_nothing() {
                limits.write(&item, &mut text)?;
            }
            index += 1;
            if index % 64 == 0 {
                limits.letters(text.len())?;
            }
        }
        limits.letters(text.len())?;
        Ok(limits.text(text))
    }),
    native("reverse", |limits, value, _| {
        limits.items(len(value))?;
        change(value, "reverse", |items| {
            items.reverse();
            Value::Undefined
        })?;
        Ok(value.clone())
    }),
    native("toReversed", |limits, value, _| {
        let mut items = copy(limits, value)?;
        items.reverse();
        Ok(limits.list(items))
    }),
    native("indexOf", |limits, value, arguments| {
        limits.charge(len(value) / 8)?;
        let from = place(at(arguments, 1), len(value), 0);
        let wanted = at(arguments, 0);
        let place = with(value, |items| {
            items[from..].iter().position(|item| item.same(wanted))
        });
        Ok(found(place.map(|place| place + from)))
    }),
    native("lastIndexOf", |limits, value, arguments| {
        limits.charge(len(value) / 8)?;
        let wanted = at(arguments, 0);
        Ok(found(with(value, |items| {
            items.iter().rposition(|item| item.same(wanted))
        })))
    }),
    native("includes", |limits, value, arguments| {
        limits.charge(len(value) / 8)?;
        let from = place(at(arguments, 1), len(value), 0);
        let wanted = at(arguments, 0);
        Ok(Value::Flag(with(value, |items| {
            items[from..].iter().any(|item| item.is_key(wanted))
        })))
    }),
    native("at", |_, value, arguments| {
        let wanted = whole(at(arguments, 0));
        let index = if wanted < 0.0 {
            len(value) as f64 + wanted
        } else {
            wanted
        };
        if index < 0.0 {
            return Ok(Value::Undefined);
        }
        let item = with(value, |items| items.get(index as usize).cloned());
        Ok(item.unwrap_or(Value::Undefined))
    }),
    native("fill", |limits, value, arguments| {
        let len = len(value);
        limits.items(len)?;
        let from = place(at(arguments, 1), len, 0);
        let to = place(at(arguments, 2), len, len).max(from);
        change(value, "fill", |items| {
            items[from..to].fill(at(arguments, 0).clone());
            Value::Undefined
        })?;
        Ok(value.clone())
    }),
    native("flat", |limits, value, arguments| {
        let depth = match at(arguments, 0) {
            Value::Undefined => 1.0,
            depth => whole(depth),
        };
        let mut flat = Vec::new();
        // The lists that are open, with the place in each.
        let mut open = alloc::vec![(value.clone(), 0)];
        while let Some((list, index)) = open.last_mut() {
            let Some(item) = with(list, |items| items.get(*index).cloned()) else {
                open.pop();
                continue;
            };
            *index += 1;
            limits.charge(1)?;
            if matches!(item, Value::List(_)) && open.len() as f64 <= depth {
                limits.items(open.len())?;
                open.push((item, 0));
                continue;
            }
            flat.push(item);
            if flat.len() % 256 == 0 {
                limits.items(flat.len())?;
            }
        }
        Ok(limits.list(flat))
    }),
    native("keys", |limits, value, _| {
        limits.items(len(value))?;
        Ok(limits.list((0..len(value)).map(count).collect()))
    }),
    native("values", |limits, value, _| {
        let items = copy(limits, value)?;
        Ok(limits.list(items))
    }),
    native("entries", |limits, value, _| {
        let mut entries = Vec::new();
        for (index, item) in copy(limits, value)?.into_iter().enumerate() {
            limits.items(1)?;
            entries.push(limits.list(alloc::vec![count(index), item]));
        }
        Ok(limits.list(entries))
    }),
    native("toString", |limits, value, _| {
        Ok(Value::Text(limits.string(value)?))
    }),
    either("sort", sort, "sort"),
    written("toSorted", "toSorted"),
    calling("forEach", "forEach"),
    calling("map", "map"),
    calling("filter", "filter"),
    calling("find", "find"),
    calling("findIndex", "findIndex"),
    calling("findLast", "findLast"),
    calling("findLastIndex", "findLastIndex"),
    calling("some", "some"),
    calling("every", "every"),
    calling("reduce", "reduce"),
    calling("reduceRight", "reduceRight"),
    calling("flatMap", "flatMap"),
];

pub fn len(value: &Value) -> usize {
    with(value, <[Value]>::len)
}

fn with<R>(value: &Value, look: impl FnOnce(&[Value]) -> R) -> R {
    match value {
        Value::List(list) => list.0.with_list(look),
        _ => look(&[]),
    }
}

fn copy(limits: &mut Limits, value: &Value) -> Result<Vec<Value>> {
    limits.items(len(value))?;
    Ok(with(value, <[Value]>::to_vec))
}

fn change(value: &Value, name: &str, change: impl FnOnce(&mut Vec<Value>) -> Value) -> Result {
    change_with(value, name, change)
}

fn change_with<R>(
    value: &Value,
    name: &str,
    change: impl FnOnce(&mut Vec<Value>) -> R,
) -> Result<R> {
    let Value::List(list) = value else {
        return fail(format!("{name} needs a list."));
    };
    if list.0.frozen.get() {
        return fail(format!("This list is frozen, so {name} cannot change it."));
    }
    match list.0.change_list(change) {
        Some(result) => Ok(result),
        None => fail(format!("{name} needs a list.")),
    }
}

/// What `splice(start, count)` removes.
fn cut(len: usize, arguments: &[Value]) -> (usize, usize) {
    if arguments.is_empty() {
        return (0, 0);
    }
    let from = place(at(arguments, 0), len, 0);
    let count = match arguments.get(1) {
        Some(count) => whole(count).clamp(0.0, (len - from) as f64) as usize,
        None => len - from,
    };
    (from, from + count)
}

/// Sorts by the text of each item.
fn sort(limits: &mut Limits, value: &Value, _: &[Value]) -> Result {
    let items = copy(limits, value)?;
    let mut size = 0;
    let mut texts = Vec::new();
    let mut missing = Vec::new();
    for item in items {
        if matches!(item, Value::Undefined) {
            missing.push(item);
            continue;
        }
        let text = limits.string(&item)?;
        size += text.as_str().len();
        texts.push((text, item));
    }
    let rounds = usize::BITS - texts.len().leading_zeros();
    limits.charge((texts.len() + size / 16) * rounds as usize / 4)?;
    texts.sort_by(|a, b| {
        // Both are often the same text.
        if a.0 == b.0 {
            return Ordering::Equal;
        }
        a.0.as_str().cmp(b.0.as_str())
    });
    let sorted = texts.into_iter().map(|(_, item)| item);
    let sorted: Vec<Value> = sorted.chain(missing).collect();
    change(value, "sort", |items| {
        *items = sorted;
        Value::Undefined
    })?;
    Ok(value.clone())
}

/// `Array(3)` or `Array(1, 2)`
pub fn array(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let [Value::Number(wanted)] = arguments else {
        return Ok(limits.list(arguments.to_vec()));
    };
    let wanted = new_length(*wanted)?;
    limits.items(wanted)?;
    Ok(limits.list(alloc::vec![Value::Undefined; wanted]))
}

/// Checks the length that a list should get.
pub fn new_length(wanted: f64) -> Result<usize> {
    if wanted < 0.0 || wanted != libm::trunc(wanted) {
        return fail(format!("A list cannot have the length {wanted}."));
    }
    if wanted > MOST {
        return Err(crate::limits::TOO_LARGE);
    }
    Ok(wanted as usize)
}

/// All values in something that `for of` and `...` know.
pub fn listed(limits: &mut Limits, value: &Value, words: Option<&str>) -> Result {
    match value {
        Value::List(_) => Ok(value.clone()),
        Value::Text(text) => {
            limits.items(text.count().saturating_mul(4))?;
            let mut letter = [0; 4];
            let letters = text.as_str().chars();
            let letters = letters.map(|one| limits.text(&*one.encode_utf8(&mut letter)));
            let letters: Vec<Value> = letters.collect();
            Ok(limits.list(letters))
        }
        Value::Function(Function(Callable::Set(shared))) => {
            limits.items(shared.with_table(Table::len))?;
            let keys = shared.with_table(|table| {
                let keys = table.entries().map(|(key, _)| key.clone());
                keys.collect::<Vec<_>>()
            });
            Ok(limits.list(keys))
        }
        Value::Function(Function(Callable::Map(shared))) => {
            let entries = shared.with_table(|table| {
                let entries = table.entries();
                let pairs = entries.map(|(key, value)| alloc::vec![key.clone(), value.clone()]);
                pairs.collect::<Vec<_>>()
            });
            limits.items(entries.len().saturating_mul(8))?;
            let entries = entries.into_iter().map(|entry| limits.list(entry));
            let entries: Vec<Value> = entries.collect();
            Ok(limits.list(entries))
        }
        other => {
            let words = words.map_or_else(
                || format!("This is {}", other.kind()),
                |words| format!("{words} is {}", other.kind()),
            );
            let instead = match other {
                Value::Object(_) => " Object.values and Object.entries make lists.",
                _ => "",
            };
            fail(format!("{words}, but a list is needed here.{instead}"))
        }
    }
}
