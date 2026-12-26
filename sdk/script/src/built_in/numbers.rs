//! `Number`, `Boolean` and the methods of numbers.

use super::{Entry, Value, at, native, whole};
use crate::{
    limits::{Limits, Result, fail},
    number,
    value::PARSED,
};

pub static NUMBERS: &[(&str, f64)] = &[
    ("MAX_SAFE_INTEGER", LARGEST),
    ("MIN_SAFE_INTEGER", -LARGEST),
    ("MAX_VALUE", f64::MAX),
    ("MIN_VALUE", 5e-324),
    ("EPSILON", f64::EPSILON),
    ("POSITIVE_INFINITY", f64::INFINITY),
    ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
    ("NaN", f64::NAN),
];

/// Up to here every whole number is exact.
const LARGEST: f64 = 9_007_199_254_740_991.0;

pub static FUNCTIONS: &[Entry] = &[
    native("isInteger", |_, _, arguments| {
        Ok(Value::Flag(
            at(arguments, 0).as_number().is_some_and(is_whole),
        ))
    }),
    native("isSafeInteger", |_, _, arguments| {
        let number = at(arguments, 0).as_number();
        let is_safe = |number| is_whole(number) && libm::fabs(number) <= LARGEST;
        Ok(Value::Flag(number.is_some_and(is_safe)))
    }),
    native("isFinite", |_, _, arguments| {
        let number = at(arguments, 0).as_number();
        Ok(Value::Flag(number.is_some_and(f64::is_finite)))
    }),
    native("isNaN", |_, _, arguments| {
        let number = at(arguments, 0).as_number();
        Ok(Value::Flag(number.is_some_and(f64::is_nan)))
    }),
    native("parseInt", parse_int),
    native("parseFloat", parse_float),
];

pub static METHODS: &[Entry] = &[
    native("toFixed", |limits, value, arguments| {
        let digits = digits(limits, at(arguments, 0), 0.0, "toFixed")?;
        limits.charge(work(digits))?;
        Ok(limits.text(number::fixed(value.number(), digits)))
    }),
    native("toPrecision", |limits, value, arguments| {
        if matches!(at(arguments, 0), Value::Undefined) {
            return Ok(limits.text(number::text(value.number())));
        }
        let digits = digits(limits, at(arguments, 0), 1.0, "toPrecision")?;
        limits.charge(5 * work(digits))?;
        Ok(limits.text(number::precise(value.number(), digits)))
    }),
    native("toString", |limits, value, arguments| {
        let base = at(arguments, 0);
        let Some(number) = value.as_number().filter(|_| !base.is_nothing()) else {
            return Ok(limits.text(value.text()));
        };
        let base = whole(limits, base)?;
        if !(2.0..=36.0).contains(&base) {
            return fail("toString needs a base from 2 to 36.");
        }
        // Each digit of a huge number is a division of the whole.
        let size = libm::ilogb(number).unsigned_abs().min(1100) as usize;
        limits.charge(work(size * size / 8))?;
        Ok(limits.text(number::in_base(number, base as u32)))
    }),
    native("toLocaleString", |limits, value, arguments| {
        let Some(number) = value.as_number() else {
            return Ok(limits.text(value.text()));
        };
        let is_german = at(arguments, 0)
            .as_text()
            .is_some_and(|language| language.starts_with("de"));
        let option = |name| {
            let options = at(arguments, 1).as_object()?;
            let digits = options.get(name)?.as_number()?;
            Some(digits.clamp(0.0, 100.0) as usize)
        };
        let least = option("minimumFractionDigits");
        let most = option("maximumFractionDigits").unwrap_or(least.unwrap_or(0).max(3));
        let least = least.unwrap_or(0).min(most);
        limits.charge(2 * work(most))?;
        Ok(limits.text(number::grouped(number, least, most, is_german)))
    }),
    native("valueOf", |_, value, _| Ok(value.clone())),
];

/// The steps for a number with so many digits.
fn work(digits: usize) -> usize {
    20 + digits
}

fn is_whole(number: f64) -> bool {
    number.is_finite() && libm::trunc(number) == number
}

fn digits(limits: &mut Limits, value: &Value, least: f64, name: &str) -> Result<usize> {
    let digits = whole(limits, value)?;
    if !(least..=100.0).contains(&digits) {
        return fail(alloc::format!("{name} needs {least} to 100 digits."));
    }
    Ok(digits as usize)
}

pub fn number(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let number = arguments.first().map(|value| limits.number(value));
    Ok(Value::Number(number.transpose()?.unwrap_or(0.0)))
}

pub fn flag(_: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    Ok(Value::Flag(at(arguments, 0).truthy()))
}

pub fn parse_int(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let text = limits.string(at(arguments, 0))?;
    limits.charge(text.as_str().len() / PARSED)?;
    let base = whole(limits, at(arguments, 1))?;
    Ok(Value::Number(number::read_whole(text.as_str(), base)))
}

pub fn parse_float(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let text = limits.string(at(arguments, 0))?;
    limits.charge(text.as_str().len() / PARSED)?;
    Ok(Value::Number(number::read_start(text.as_str())))
}

pub fn is_nan(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let number = limits.number(at(arguments, 0))?;
    Ok(Value::Flag(number.is_nan()))
}

pub fn is_finite(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    let number = limits.number(at(arguments, 0))?;
    Ok(Value::Flag(number.is_finite()))
}
