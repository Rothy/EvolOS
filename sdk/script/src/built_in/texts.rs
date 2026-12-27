//! `String` and the methods of texts. They count characters, not the halves
//! that JavaScript cuts some of them into.

use alloc::{string::String, vec::Vec};

use super::{Entry, Value, at, found, native, order, place, whole, written};
use crate::{
    limits::{ALLOCATED, Limits, Result, fail},
    value::{COPIED, PARSED, SEARCHED, Text},
};

pub static FUNCTIONS: &[Entry] = &[
    native("fromCharCode", from_codes),
    native("fromCodePoint", from_codes),
];

pub static METHODS: &[Entry] = &[
    native("at", |limits, value, arguments| {
        let text = this(limits, value)?;
        let (len, at) = (text.count(), whole(limits, at(arguments, 0))?);
        let place = if at < 0.0 { len as f64 + at } else { at };
        if place < 0.0 || place >= len as f64 {
            return Ok(Value::Undefined);
        }
        one(limits, &text, place as usize)
    }),
    native("charAt", |limits, value, arguments| {
        let text = this(limits, value)?;
        let place = whole(limits, at(arguments, 0))?;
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
        let from = start(limits, &text, arguments)?;
        look_for(limits, &wanted, &text)?;
        let place = text.as_str()[from..].find(wanted.as_str());
        let place = place.map(|place| characters(limits, &text, from + place));
        Ok(found(place.transpose()?))
    }),
    native("lastIndexOf", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        look_for(limits, &wanted, &text)?;
        let len = text.count();
        let last = place(limits, at(arguments, 1), len, len)?;
        let end = (byte(limits, &text, last)? + wanted.as_str().len()).min(text.as_str().len());
        let part = text.as_str().get(..end).unwrap_or(text.as_str());
        let place = part.rfind(wanted.as_str());
        let place = place.map(|place| characters(limits, &text, place));
        Ok(found(place.transpose()?))
    }),
    native("includes", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        let from = start(limits, &text, arguments)?;
        look_for(limits, &wanted, &text)?;
        Ok(Value::Flag(text.as_str()[from..].contains(wanted.as_str())))
    }),
    native("startsWith", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        let from = start(limits, &text, arguments)?;
        limits.charge(wanted.as_str().len() / COPIED)?;
        Ok(Value::Flag(
            text.as_str()[from..].starts_with(wanted.as_str()),
        ))
    }),
    native("endsWith", |limits, value, arguments| {
        let text = this(limits, value)?;
        let wanted = limits.string(at(arguments, 0))?;
        let len = text.count();
        let end = place(limits, at(arguments, 1), len, len)?;
        let end = byte(limits, &text, end)?;
        limits.charge(wanted.as_str().len() / COPIED)?;
        Ok(Value::Flag(text.as_str()[..end].ends_with(wanted.as_str())))
    }),
    native("slice", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let from = place(limits, at(arguments, 0), len, 0)?;
        let to = place(limits, at(arguments, 1), len, len)?;
        part(limits, &text, from, to)
    }),
    native("substring", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let mut limit = |value: &Value, missing: usize| match value {
            Value::Undefined => Ok(missing),
            value => Ok(whole(limits, value)?.clamp(0.0, len as f64) as usize),
        };
        let a = limit(at(arguments, 0), 0)?;
        let b = limit(at(arguments, 1), len)?;
        part(limits, &text, a.min(b), a.max(b))
    }),
    native("substr", |limits, value, arguments| {
        let text = this(limits, value)?;
        let len = text.count();
        let from = place(limits, at(arguments, 0), len, 0)?;
        let size = match at(arguments, 1) {
            Value::Undefined => len,
            size => whole(limits, size)?.clamp(0.0, len as f64) as usize,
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
        trim(limits, value, |text| text.trim_matches(is_space))
    }),
    native("trimStart", |limits, value, _| {
        trim(limits, value, |text| text.trim_start_matches(is_space))
    }),
    native("trimEnd", |limits, value, _| {
        trim(limits, value, |text| text.trim_end_matches(is_space))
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
        let times = whole(limits, at(arguments, 0))?;
        if times < 0.0 {
            return fail("repeat needs a number that is not negative.");
        }
        let times = if text.count() == 0 { 0 } else { times as usize };
        limits.letters(text.as_str().len().saturating_mul(times))?;
        Ok(limits.text(text.as_str().repeat(times)))
    }),
    native("split", split),
    native("concat", |limits, value, arguments| {
        let mut text = String::new();
        limits.write(value, &mut text)?;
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
        limits.charge((text.as_str().len() + other.as_str().len()) / 2)?;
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
fn characters(limits: &mut Limits, text: &Text, place: usize) -> Result<usize> {
    if is_plain(text) {
        return Ok(place);
    }
    limits.charge(place / SEARCHED)?;
    Ok(text.as_str()[..place].chars().count())
}

/// The place in bytes of a character.
fn byte(limits: &mut Limits, text: &Text, character: usize) -> Result<usize> {
    if !is_plain(text) {
        limits.charge(character / SEARCHED * 2)?;
    }
    Ok(text.place(character))
}

/// Whether each character is one byte.
fn is_plain(text: &Text) -> bool {
    text.count() == text.as_str().len()
}

/// Where a search begins, in bytes.
fn start(limits: &mut Limits, text: &Text, arguments: &[Value]) -> Result<usize> {
    let from = place(limits, at(arguments, 1), text.count(), 0)?;
    byte(limits, text, from)
}

/// Pays for looking for one text in another. The wanted text is prepared
/// first, even if it is the longer one.
fn look_for(limits: &mut Limits, wanted: &Text, text: &Text) -> Result<()> {
    limits.charge(text.as_str().len() / SEARCHED + wanted.as_str().len() / PARSED)
}

fn one(limits: &mut Limits, text: &Text, place: usize) -> Result {
    part(limits, text, place, place + 1)
}

fn part(limits: &mut Limits, text: &Text, from: usize, to: usize) -> Result {
    if from == 0 && to >= text.count() {
        return Ok(Value::Text(text.clone()));
    }
    if !is_plain(text) {
        limits.charge(to.min(text.count()) / SEARCHED * 2)?;
    }
    let part = text.part(from, to);
    limits.letters(part.len())?;
    Ok(limits.text(part))
}

fn code(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result<Option<f64>> {
    let text = this(limits, value)?;
    let place = whole(limits, at(arguments, 0))?;
    if place < 0.0 {
        return Ok(None);
    }
    let place = place as usize;
    if is_plain(&text) {
        let byte = text.as_str().as_bytes().get(place);
        return Ok(byte.map(|byte| f64::from(*byte)));
    }
    limits.charge(place.min(text.count()) / SEARCHED * 2)?;
    let letter = text.as_str().chars().nth(place);
    Ok(letter.map(|letter| f64::from(u32::from(letter))))
}

fn from_codes(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    limits.charge(arguments.len())?;
    limits.room(arguments.len() * 4)?;
    let mut text = String::new();
    for code in arguments {
        let code = whole(limits, code)?;
        let letter = (0.0..=1_114_111.0)
            .contains(&code)
            .then(|| char::from_u32(code as u32));
        text.push(letter.flatten().unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    Ok(limits.text(text))
}

fn change(limits: &mut Limits, value: &Value, change: fn(&str) -> String) -> Result {
    let text = this(limits, value)?;
    let bytes = text.as_str().len();
    if is_plain(&text) {
        limits.charge(bytes / SEARCHED)?;
        limits.room(bytes)?;
    } else {
        // Each letter is looked up, and some become three.
        limits.charge(bytes)?;
        limits.room(bytes.saturating_mul(3))?;
    }
    let changed = change(text.as_str());
    if changed == text.as_str() {
        return Ok(Value::Text(text));
    }
    Ok(limits.text(changed))
}

fn trim(limits: &mut Limits, value: &Value, trim: fn(&str) -> &str) -> Result {
    let text = this(limits, value)?;
    limits.charge(text.as_str().len() / SEARCHED)?;
    let trimmed = trim(text.as_str());
    if trimmed.len() == text.as_str().len() {
        return Ok(Value::Text(text));
    }
    limits.letters(trimmed.len())?;
    Ok(limits.text(trimmed))
}

/// What is missing to a length, with room for the text itself.
fn pad(limits: &mut Limits, text: &Text, arguments: &[Value]) -> Result<String> {
    let missing = whole(limits, at(arguments, 0))? - text.count() as f64;
    let filler = match at(arguments, 1) {
        Value::Undefined => Text::new(None, " "),
        filler => limits.string(filler)?,
    };
    let missing = missing.max(0.0) as usize;
    let missing = if filler.count() == 0 { 0 } else { missing };
    let times = missing / filler.count().max(1);
    let rest = filler.part(0, missing - times * filler.count());
    let bytes = filler.as_str().len().saturating_mul(times);
    let bytes = bytes.saturating_add(rest.len() + text.as_str().len());
    limits.letters(bytes)?;
    let mut padded = String::with_capacity(bytes);
    (0..times).for_each(|_| padded.push_str(filler.as_str()));
    padded.push_str(rest);
    Ok(padded)
}

fn split(limits: &mut Limits, value: &Value, arguments: &[Value]) -> Result {
    let text = this(limits, value)?;
    let most = match at(arguments, 1) {
        Value::Undefined => usize::MAX,
        most => whole(limits, most)?.max(0.0) as usize,
    };
    if matches!(at(arguments, 0), Value::Undefined) {
        return Ok(limits.list(alloc::vec![Value::Text(text)]));
    }
    let separator = limits.string(at(arguments, 0))?;
    look_for(limits, &separator, &text)?;
    let mut parts = Vec::new();
    let mut add = |part: &str| {
        let more = if parts.len() == parts.capacity() {
            2 * parts.len() * size_of::<Value>()
        } else {
            0
        };
        limits.charge(ALLOCATED)?;
        limits.room(part.len() + more)?;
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
