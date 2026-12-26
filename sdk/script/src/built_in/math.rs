//! `Math`

use super::{Entry, Value, at, native};
use crate::{
    limits::{Limits, Result},
    number,
};

pub static NUMBERS: &[(&str, f64)] = &[
    ("PI", core::f64::consts::PI),
    ("E", core::f64::consts::E),
    ("SQRT2", core::f64::consts::SQRT_2),
    ("SQRT1_2", core::f64::consts::FRAC_1_SQRT_2),
    ("LN2", core::f64::consts::LN_2),
    ("LN10", core::f64::consts::LN_10),
    ("LOG2E", core::f64::consts::LOG2_E),
    ("LOG10E", core::f64::consts::LOG10_E),
];

macro_rules! simple {
    ($name:literal, $run:expr) => {
        native($name, |limits, _, arguments| {
            let run: fn(f64) -> f64 = $run;
            Ok(Value::Number(run(limits.number(at(arguments, 0))?)))
        })
    };
}

pub static FUNCTIONS: &[Entry] = &[
    simple!("floor", libm::floor),
    simple!("round", round),
    simple!("ceil", libm::ceil),
    simple!("trunc", libm::trunc),
    simple!("abs", libm::fabs),
    simple!("sqrt", libm::sqrt),
    simple!("cbrt", libm::cbrt),
    simple!("sin", libm::sin),
    simple!("cos", libm::cos),
    simple!("tan", libm::tan),
    simple!("asin", libm::asin),
    simple!("acos", libm::acos),
    simple!("atan", libm::atan),
    simple!("sinh", libm::sinh),
    simple!("cosh", libm::cosh),
    simple!("tanh", libm::tanh),
    simple!("asinh", libm::asinh),
    simple!("acosh", libm::acosh),
    simple!("atanh", libm::atanh),
    simple!("exp", libm::exp),
    simple!("expm1", libm::expm1),
    simple!("log", libm::log),
    simple!("log2", libm::log2),
    simple!("log10", libm::log10),
    simple!("log1p", libm::log1p),
    simple!("fround", |number| f64::from(number as f32)),
    simple!("sign", |number| {
        if number == 0.0 || number.is_nan() {
            number
        } else {
            number.signum()
        }
    }),
    native("random", |limits, _, _| Ok(Value::Number(limits.random()))),
    native("max", |limits, _, arguments| {
        extreme(limits, arguments, f64::NEG_INFINITY, |a, b| {
            a > b || (a == b && !a.is_sign_negative())
        })
    }),
    native("min", |limits, _, arguments| {
        extreme(limits, arguments, f64::INFINITY, |a, b| {
            a < b || (a == b && a.is_sign_negative())
        })
    }),
    native("pow", |limits, _, arguments| {
        let (base, power) = (
            limits.number(at(arguments, 0))?,
            limits.number(at(arguments, 1))?,
        );
        Ok(Value::Number(raise(base, power)))
    }),
    native("atan2", |limits, _, arguments| {
        let (y, x) = (
            limits.number(at(arguments, 0))?,
            limits.number(at(arguments, 1))?,
        );
        Ok(Value::Number(libm::atan2(y, x)))
    }),
    native("hypot", hypot),
    native("imul", |limits, _, arguments| {
        let a = number::to_int(limits.number(at(arguments, 0))?);
        let b = number::to_int(limits.number(at(arguments, 1))?);
        Ok(Value::Number(a.wrapping_mul(b).into()))
    }),
    native("clz32", |limits, _, arguments| {
        let bits = number::to_int(limits.number(at(arguments, 0))?);
        Ok(Value::Number(bits.leading_zeros().into()))
    }),
];

/// Halves go up, also below zero.
fn round(number: f64) -> f64 {
    let below = libm::floor(number);
    if number - below >= 0.5 {
        return libm::copysign(below + 1.0, number);
    }
    libm::copysign(below, number)
}

fn extreme(
    limits: &mut Limits,
    arguments: &[Value],
    start: f64,
    is_better: fn(f64, f64) -> bool,
) -> Result {
    limits.charge(arguments.len() / 4)?;
    let mut best = start;
    for value in arguments {
        let number = limits.number(value)?;
        if number.is_nan() {
            return Ok(Value::Number(number));
        }
        if is_better(number, best) {
            best = number;
        }
    }
    Ok(Value::Number(best))
}

fn hypot(limits: &mut Limits, _: &Value, arguments: &[Value]) -> Result {
    limits.charge(arguments.len() * 2)?;
    let mut length = 0.0;
    for value in arguments {
        length = libm::hypot(length, limits.number(value)?);
    }
    Ok(Value::Number(length))
}

/// `base ** power`
pub fn raise(base: f64, power: f64) -> f64 {
    if power.is_nan() || (libm::fabs(base) == 1.0 && power.is_infinite()) {
        return f64::NAN;
    }
    libm::pow(base, power)
}
