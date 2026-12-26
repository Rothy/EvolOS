//! What happens when the user does something with a part of the view.

use alloc::{rc::Rc, string::String, vec::Vec};
use evolos_script::{Budget, Expression, Fault, Machine, Statements, Value};
use evolos_view_parts::description::Code;

use crate::{Event, Range, single, typed_number, typed_text, within};

pub type Program = Rc<Code<Statements>>;

#[derive(Debug)]
pub struct Act {
    /// The names around it, as they were when it was drawn.
    pub locals: Rc<[Value]>,
    pub deed: Deed,
}

#[derive(Debug)]
pub enum Deed {
    Run(Program),
    Field {
        place: Rc<Code<Expression>>,
        code: Option<Program>,
        kind: Kind,
    },
    /// A tab or a section. Only the screen changes.
    Choose(usize),
    Board {
        down: Option<Program>,
        moved: Option<Program>,
        up: Option<Program>,
    },
    Thing {
        press: Option<Program>,
        drop: Option<Program>,
        /// Nothing if it cannot be dragged now.
        drag: Option<Value>,
    },
}

#[derive(Debug)]
pub enum Kind {
    Flag,
    Text(u8),
    Number(Range),
    Slider(Range),
    Choice(Vec<Value>),
}

/// A program that stopped, with its line and its text.
pub struct Broken {
    pub fault: Fault,
    pub line: u32,
    pub source: String,
}

pub fn run(
    machine: &mut Machine,
    program: &Program,
    locals: &[Value],
    budget: &mut Budget,
) -> Result<(), Broken> {
    let result = machine.run(&program.run, locals, budget);
    result.map_err(|fault| broken(fault, program))
}

fn broken<T>(fault: Fault, code: &Code<T>) -> Broken {
    Broken {
        fault,
        line: code.line,
        source: code.source.clone(),
    }
}

/// The value of a field, and then what its author wants to happen.
pub fn set(
    machine: &mut Machine,
    act: &Act,
    value: Value,
    budget: &mut Budget,
) -> Result<(), Broken> {
    let Deed::Field { place, code, .. } = &act.deed else {
        return Ok(());
    };
    let result = machine.set(&place.run, &act.locals, value, budget);
    result.map_err(|fault| broken(fault, place))?;
    match code {
        Some(code) => run(machine, code, &act.locals, budget),
        None => Ok(()),
    }
}

/// What an event makes of the value of a field, and the text to show for it.
/// Nothing if the event does not fit.
pub fn after(kind: &Kind, event: &Event, now: &Value) -> Option<(Value, Option<String>)> {
    let value = match (kind, event) {
        (Kind::Flag, Event::Press(_)) => Value::Flag(!now.truthy()),
        (Kind::Text(lines), Event::Edit(_, text)) => Value::new_text(&typed_text(text, *lines).0),
        (Kind::Number(range), Event::Edit(_, text)) => {
            let (typed, _) = typed_number(text, range);
            let value = match (single::read_number(&typed), range.max) {
                (Some(number), Some(max)) => Value::Number(number.min(max)),
                (Some(number), None) => Value::Number(number),
                (None, _) => Value::Null,
            };
            let is_as_typed = match value.as_number() {
                Some(number) => single::read_number(&typed) == Some(number),
                None => true,
            };
            return Some((value, is_as_typed.then_some(typed)));
        }
        (Kind::Number(range), Event::More(_) | Event::Less(_)) => {
            let step = match event {
                Event::More(_) => range.step,
                _ => -range.step,
            };
            let now = Some(now.number()).filter(|now| now.is_finite());
            limited(range, now.unwrap_or(0.0) + step)
        }
        (Kind::Slider(range), Event::Slide(_, value)) if value.is_finite() => {
            let min = range.min.unwrap_or(0.0);
            let steps = libm::round((value - min) / range.step);
            limited(range, min + steps * range.step)
        }
        (Kind::Choice(options), Event::Choose(_, option)) => {
            let option = options.get(*option)?;
            // `[1, 2]` in a list of texts still means numbers.
            match (now, option) {
                (Value::Number(_), Value::Text(text)) => {
                    let number = single::read_number(text.as_str());
                    number.map_or_else(|| option.clone(), Value::Number)
                }
                (Value::Flag(_), Value::Text(text)) => match text.as_str() {
                    "true" => Value::Flag(true),
                    "false" => Value::Flag(false),
                    _ => option.clone(),
                },
                _ => option.clone(),
            }
        }
        _ => return None,
    };
    Some((value, None))
}

pub fn limited(range: &Range, number: f64) -> Value {
    Value::Number(single::number(&within(range, number)))
}
