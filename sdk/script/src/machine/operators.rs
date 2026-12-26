//! What the operators do with two values.

use alloc::{format, string::String};

use crate::{
    built_in::{contains, is_error, raise},
    limits::{Limits, Result, fail},
    number::to_int,
    syntax::{Binary, Unary},
    value::{COPIED, Callable, Function, Value},
};

/// The steps for the rest of a huge number divided by a tiny one.
const FAR_REMAINDER: usize = 300;

/// The fast way for two numbers. `None` if the operator needs something else.
#[inline]
pub fn numbers(binary: Binary, a: f64, b: f64) -> Option<Value> {
    Some(match binary {
        Binary::Add => Value::Number(a + b),
        Binary::Subtract => Value::Number(a - b),
        Binary::Multiply => Value::Number(a * b),
        Binary::Divide => Value::Number(a / b),
        Binary::Remainder => Value::Number(remainder(a, b)?),
        Binary::Power => Value::Number(raise(a, b)),
        Binary::And => Value::Number((to_int(a) & to_int(b)).into()),
        Binary::Or => Value::Number((to_int(a) | to_int(b)).into()),
        Binary::Xor => Value::Number((to_int(a) ^ to_int(b)).into()),
        Binary::Left => Value::Number(to_int(a).wrapping_shl(to_int(b) as u32).into()),
        Binary::Right => Value::Number(to_int(a).wrapping_shr(to_int(b) as u32).into()),
        Binary::RightUnsigned => {
            Value::Number((to_int(a) as u32).wrapping_shr(to_int(b) as u32).into())
        }
        Binary::In | Binary::InstanceOf => return None,
        _ => Value::Flag(compare_numbers(binary, a, b)),
    })
}

/// The same for operators that give a flag.
#[inline]
pub fn compare_numbers(binary: Binary, a: f64, b: f64) -> bool {
    match binary {
        Binary::Same | Binary::Equal => a == b,
        Binary::NotSame | Binary::NotEqual => a != b,
        Binary::Less => a < b,
        Binary::LessOrSame => a <= b,
        Binary::More => a > b,
        Binary::MoreOrSame => a >= b,
        _ => numbers(binary, a, b).is_some_and(|value| value.truthy()),
    }
}

/// `None` if it takes much longer than one step.
fn remainder(a: f64, b: f64) -> Option<f64> {
    let (left, right) = (a as i32, b as i32);
    let is_whole = f64::from(left) == a && f64::from(right) == b;
    // A result of zero keeps the sign, which whole numbers do not have.
    if is_whole && left > 0 && right > 0 {
        return Some((left % right).into());
    }
    // The time grows with the distance between the two.
    ((a / b).abs() < 1e20).then(|| libm::fmod(a, b))
}

pub fn binary(limits: &mut Limits, binary: Binary, a: &Value, b: &Value) -> Result {
    Ok(Value::Flag(match binary {
        Binary::Same => limits.same(a, b)?,
        Binary::NotSame => !limits.same(a, b)?,
        Binary::Equal => limits.loosely_same(a, b)?,
        Binary::NotEqual => !limits.loosely_same(a, b)?,
        Binary::Less | Binary::LessOrSame | Binary::More | Binary::MoreOrSame => {
            return ordered(limits, binary, a, b);
        }
        Binary::In => {
            if b.shared().is_none() {
                return fail(format!("in needs an object, but this is {}.", b.kind()));
            }
            return contains(limits, b, a);
        }
        Binary::InstanceOf => return is_instance(a, b),
        Binary::Add if is_textual(a) || is_textual(b) => return joined(limits, a, b),
        _ => {
            let (a, b) = (limits.number(a)?, limits.number(b)?);
            if let Some(result) = numbers(binary, a, b) {
                return Ok(result);
            }
            limits.charge(FAR_REMAINDER)?;
            return Ok(Value::Number(libm::fmod(a, b)));
        }
    }))
}

/// Whether `+` puts texts together.
fn is_textual(value: &Value) -> bool {
    !matches!(
        value,
        Value::Undefined | Value::Null | Value::Flag(_) | Value::Number(_)
    )
}

fn joined(limits: &mut Limits, a: &Value, b: &Value) -> Result {
    if let (Value::Text(a), Value::Text(b)) = (a, b) {
        let (a, b) = (a.as_str(), b.as_str());
        limits.letters(a.len() + b.len())?;
        let mut text = String::with_capacity(a.len() + b.len());
        text.push_str(a);
        text.push_str(b);
        return Ok(limits.text(text));
    }
    let mut text = String::new();
    limits.write(a, &mut text)?;
    limits.write(b, &mut text)?;
    limits.letters(text.len())?;
    Ok(limits.text(text))
}

fn ordered(limits: &mut Limits, binary: Binary, a: &Value, b: &Value) -> Result {
    let a = if a.shared().is_some() {
        Value::Text(limits.string(a)?)
    } else {
        a.clone()
    };
    let b = if b.shared().is_some() {
        Value::Text(limits.string(b)?)
    } else {
        b.clone()
    };
    if let (Some(a), Some(b)) = (a.as_text(), b.as_text()) {
        limits.charge(a.len().min(b.len()) / COPIED)?;
        return Ok(Value::Flag(match binary {
            Binary::Less => a < b,
            Binary::LessOrSame => a <= b,
            Binary::More => a > b,
            _ => a >= b,
        }));
    }
    Ok(Value::Flag(compare_numbers(
        binary,
        limits.number(&a)?,
        limits.number(&b)?,
    )))
}

fn is_instance(value: &Value, kind: &Value) -> Result {
    let Value::Function(Function(Callable::Space(space))) = kind else {
        return fail("instanceof only knows Array, Object, Error, Set and Map.");
    };
    Ok(Value::Flag(match space.0.name {
        "Array" => matches!(value, Value::List(_)),
        "Object" => value.shared().is_some(),
        "Set" => matches!(value, Value::Function(Function(Callable::Set(_)))),
        "Map" => matches!(value, Value::Function(Function(Callable::Map(_)))),
        "Error" => is_error(value),
        name => {
            let known = value.as_object().and_then(|object| object.get("name"));
            is_error(value) && known.is_some_and(|known| known.as_text() == Some(name))
        }
    }))
}

pub fn unary(limits: &mut Limits, unary: Unary, value: &Value) -> Result {
    Ok(match unary {
        Unary::Not => Value::Flag(!value.truthy()),
        Unary::Minus => Value::Number(-limits.number(value)?),
        Unary::Plus => Value::Number(limits.number(value)?),
        Unary::Invert => Value::Number((!to_int(limits.number(value)?)).into()),
        Unary::Void => Value::Undefined,
        Unary::TypeOf => limits.text(match value {
            Value::Undefined => "undefined",
            Value::Flag(_) => "boolean",
            Value::Number(_) => "number",
            Value::Text(_) => "string",
            Value::Null | Value::List(_) | Value::Object(_) => "object",
            Value::Function(Function(callable)) => match callable {
                Callable::Closure(_) | Callable::BuiltIn(_) => "function",
                Callable::Space(space) if space.0.is_callable() => "function",
                _ => "object",
            },
        }),
    })
}
