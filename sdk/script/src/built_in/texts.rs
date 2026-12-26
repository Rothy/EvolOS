//! `String` and the methods of texts. They count characters, not the halves
//! that JavaScript cuts some of them into.

use alloc::{string::String, vec::Vec};

use super::{Entry, Value, at, found, native, order, place, whole, written};
use crate::{
    limits::{Limits, Result, fail},
    value::Text,
};

pub static FUNCTIONS: &[Entry] = &[
    native("fromCharCode", from_codes),
    native("fromCodePoint", from_codes),
];

pub static METHODS: &[Entry] = &[
    native("at", |limits, value, arguments| {
        let text = this(limits, value)?;
        let (len, at) = (text.count(), whole(at(arguments, 0)));
        let place = if at < 0.0 { len as f64 + at } else { at };
        if place < 0.0 || place >= len as f64 {
            return Ok(Value::Undefined);
        }
        one(limits, &text, place as usize)
    }),
    native("charAt", |limits, value, arguments| {
        let text = this(limits, value)?;
        let place = whole(at(arguments, 0));
        if place < 0.0 || place >= text.count() as f64 {
            return Ok(limits.text(""));
        }
        one(limits, &text, place as usize)
    }),
    native("charCodeAt", |limits, value, arguments| {
        Ok(Value::Number(
            code(limits, value, arguments)?.unwrap_or(f64::NAN),
        ))
    }),
    native("codePointAt", |limits, value, arguments| {
        Ok(code(limits, value, arguments)?.map_or(Value::Undefined, Value::Number))
    }),
    native("indexOf", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        limits.charge(text.as_str().len() / 16)?;
        let from = text.place(place(at(arguments, 1), text.count(), 0));
        let place = text.as_str()[from..].find(wanted.as_str());
        Ok(found(place.map(|place| characters(&text, from + place))))
    }),
    native("lastIndexOf", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        limits.charge(text.as_str().len() / 16)?;
        let len = text.count();
        let last = text.place(place(at(arguments, 1), len, len));
        let end = (last + wanted.as_str().len()).min(text.as_str().len());
        let part = text.as_str().get(..end).unwrap_or(text.as_str());
        let place = part.rfind(wanted.as_str());
        Ok(found(place.map(|place| characters(&text, place))))
    }),
    native("includes", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        limits.charge(text.as_str().len() / 16)?;
        let from = text.place(place(at(arguments, 1), text.count(), 0));
        Ok(Value::Flag(text.as_str()[from..].contains(wanted.as_str())))
    }),
    native("startsWith", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        let from = text.place(place(at(arguments, 1), text.count(), 0));
        Ok(Value::Flag(
            text.as_str()[from..].starts_with(wanted.as_str()),
        ))
    }),
    native("endsWith", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        let len = text.count();
        let end = text.place(place(at(arguments, 1), len, len));
        Ok(Value::Flag(text.as_str()[..end].ends_with(wanted.as_str())))
    }),
    native("slice", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let from = place(at(arguments, 0), len, 0);
        part(limits, &text, from, place(at(arguments, 1), len, len))
    }),
    native("substring", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let limit = |value: &Value, missing: usize| {
            if matches!(value, Value::Undefined) {
                return missing;
            }
            whole(value).clamp(0.0, len as f64) as usize
        };
        let (a, b) = (limit(at(arguments, 0), 0), limit(at(arguments, 1), len));
        part(limits, &text, a.min(b), a.max(b))
    }),
    native("substr", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let from = place(at(arguments, 0), len, 0);
        let size = match at(arguments, 1) {
            Value::Undefined => len,
            size => whole(size).clamp(0.0, len as f64) as usize,
        };
        part(limits, &text, from, (from + size).min(len))
    }),
    native("toUpperCase", |limits, value, _| {
        change(limits, value, |text| text.to_uppercase())
    }),
    native("toLowerCase", |limits, value, _| {
        change(limits, value, |text| text.to_lowercase())
    }),
    native("toLocaleUpperCase", |limits, value, _| {
        change(limits, value, |text| text.to_uppercase())
    }),
    native("toLocaleLowerCase", |limits, value, _| {
        change(limits, value, |text| text.to_lowercase())
    }),
    native("trim", |limits, value, _| {
        change(limits, value, |text| text.trim_matches(is_space).into())
    }),
    native("trimStart", |limits, value, _| {
        change(limits, value, |text| {
            text.trim_start_matches(is_space).into()
        })
    }),
    native("trimEnd", |limits, value, _| {
        change(limits, value, |text| text.trim_end_matches(is_space).into())
    }),
    native("padStart", |limits, value, arguments| {
        let text = this(limits, value)?;
        let mut padded = pad(limits, &text, arguments)?;
        padded.push_str(text.as_str());
        Ok(limits.text(padded))
    }),
    native("padEnd", |limits, value, arguments| {
        let text = this(limits, value)?;
        let mut padded = pad(limits, &text, arguments)?;
        padded.insert_str(0, text.as_str());
        Ok(limits.text(padded))
    }),
    native("repeat", |limits, value, arguments| {
        let text = this(limits, value)?;
        let times = whole(at(arguments, 0));
        if times < 0.0 {
            return fail("repeat needs a number that is not negative.");
        }
        let times = if text.count() == 0 { 0 } else { times as usize };
        limits.letters(text.as_str().len().saturating_mul(times))?;
        Ok(limits.text(text.as_str().repeat(times)))
    }),
    native("split", split),
    native("concat", |limits, value, arguments| {
        let mut text = String::from(this(limits, value)?.as_str());
        for argument in arguments {
            limits.write(argument, &mut text)?;
        }
        limits.letters(text.len())?;
        Ok(limits.text(text))
    }),
    written("replace", "replace"),
    written("replaceAll", "replaceAll"),
    native("localeCompare", |limits, value, arguments| {
        let text = this(limits, value)?;
        let other = limits.string(at(arguments, 0))?;
        limits.charge((text.as_str().len() + other.as_str().len()) / 8)?;
        let ordering = order::compare(text.as_str(), other.as_str(), at(arguments, 2));
        Ok(Value::Number(f64::from(ordering as i8)))
    }),
    native("normalize", itself),
    native("toString", itself),
    native("valueOf", itself),
];

fn itself(_: &mut Limits, value: &Value, _: &[Value]) -> Result {
    Ok(value.clone())
}

fn this(limits: &mut Limits, value: &Value) -> Result<Text> {
    limits.string(value)
}

pub fn string(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    match arguments.first() {
        Some(value) => Ok(Value::Text(limits.string(value)?)),
        None => Ok(limits.text("")),
    }
}

/// White space as JavaScript sees it.
fn is_space(letter: char) -> bool {
    letter.is_whitespace() || letter == '\u{feff}'
}

/// How many characters are before a place in bytes.
fn characters(text: &Text, place: usize) -> usize {
    if text.count() == text.as_str().len() {
        return place;
    }
    text.as_str()[..place].chars().count()
}

fn one(limits: &mut Limits, text: &Text, place: usize) -> Result {
    part(limits, text, place, place + 1)
}

fn part(limits: &mut Limits, text: &Text, from: usize, to: usize) -> Result {
    if from == 0 && to >= text.count() {
        return Ok(Value::Text(text.clone()));
    }
    let is_plain = text.count() == text.as_str().len();
    limits.letters(if is_plain {
        to.saturating_sub(from)
    } else {
        text.as_str().len()
    })?;
    Ok(limits.text(text.part(from, to)))
}

fn code(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result<Option<f64>> {
    let text = this(limits, value)?;
    let place = whole(at(arguments, 0));
    if place < 0.0 {
        return Ok(None);
    }
    let place = place as usize;
    if text.count() == text.as_str().len() {
        let byte = text.as_str().as_bytes().get(place);
        return Ok(byte.map(|byte| f64::from(*byte)));
    }
    limits.charge(place.min(text.count()) / 16)?;
    let letter = text.as_str().chars().nth(place);
    Ok(letter.map(|letter| f64::from(u32::from(letter))))
}

fn from_codes(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let letters = arguments.iter().map(|code| {
        let code = whole(code);
        let letter = (0.0..=1_114_111.0)
            .contains(&code)
            .then(|| char::from_u32(code as u32));
        letter.flatten().unwrap_or(char::REPLACEMENT_CHARACTER)
    });
    let text: String = letters.collect();
    Ok(limits.text(text))
}

fn change(limits: &mut Limits, value: &Value, change: fn(&str) -> String) -> Result {
    let text = this(limits, value)?;
    limits.letters(text.as_str().len())?;
    let changed = change(text.as_str());
    if changed == text.as_str() {
        return Ok(Value::Text(text));
    }
    Ok(limits.text(changed))
}

/// What is missing to a length.
fn pad(limits: &mut Limits, text: &Text, arguments: &[Value]) -> Result<String> {
    let missing = whole(at(arguments, 0)) - text.count() as f64;
    let filler = match at(arguments, 1) {
        Value::Undefined => Text::new(None, " "),
        filler => limits.string(filler)?,
    };
    if missing <= 0.0 || filler.count() == 0 {
        return Ok(String::new());
    }
    let missing = missing as usize;
    limits.letters(
        missing
            .saturating_mul(4)
            .saturating_add(text.as_str().len()),
    )?;
    Ok(filler.as_str().chars().cycle().take(missing).collect())
}

fn split(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    let text = this(limits, value)?;
    let most = match at(arguments, 1) {
        Value::Undefined => usize::MAX,
        most => whole(most).max(0.0) as usize,
    };
    if matches!(at(arguments, 0), Value::Undefined) {
        return Ok(limits.list(alloc::vec![Value::Text(text)]));
    }
    let separator = limits.string(at(arguments, 0))?;
    limits.charge(text.as_str().len() / 16)?;
    let mut parts = Vec::new();
    let mut add = |part: &str| {
        if parts.len() % 256 == 0 {
            limits.items(parts.len())?;
        }
        limits.charge(1)?;
        parts.push(limits.text(part));
        Ok(())
    };
    if separator.count() == 0 {
        for (place, letter) in text.as_str().char_indices().take(most) {
            add(&text.as_str()[place..place + letter.len_utf8()])?;
        }
    } else {
        for part in text.as_str().split(separator.as_str()).take(most) {
            add(part)?;
        }
    }
    Ok(limits.list(parts))
}
