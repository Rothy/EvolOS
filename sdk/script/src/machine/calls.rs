//! Calls functions. The result goes to the place where the call began on the
//! stack.

use alloc::{format, rc::Rc, string::String, vec::Vec};

use super::{Machine, access::Place, names::adopt};
use crate::{
    built_in::{self, BuiltIn, Run},
    code::Module,
    heap::{Body, Shared},
    limits::{Result, Stop, TOO_DEEP, TOO_LARGE, fail},
    value::{Callable, Function, Value},
};

/// How many functions may wait for each other. They wait in lists, not on the
/// stack of the cell.
const MOST_FRAMES: usize = 10_000;
/// How many values they may hold together.
const MOST_VALUES: usize = 200_000;

/// How many are looked at to say where a mistake is.
const MOST_LOOKED_AT: usize = 100;

pub struct Frame {
    pub module: Rc<Module>,
    /// Not there for lines outside of functions.
    pub closure: Option<Rc<Shared>>,
    pub code: u32,
    /// The next instruction.
    pub at: u32,
    /// Where its variables begin, the arguments first.
    pub base: u32,
    /// Where the result goes.
    pub floor: u32,
}

impl Machine {
    /// Begins the lines outside of functions. The values are on the stack.
    pub(super) fn begin(&mut self, module: &Rc<Module>) -> Result<()> {
        self.enter(Rc::clone(module), 0, None, 0, 0)
    }

    fn enter(
        &mut self,
        module: Rc<Module>,
        index: u32,
        closure: Option<Rc<Shared>>,
        base: usize,
        floor: usize,
    ) -> Result<()> {
        let Some(code) = module.codes.get(index as usize) else {
            return fail("This function is not there.");
        };
        if self.limits.heap.needs_search() {
            self.limits.collect()?;
        }
        let parameters = code.parameters as usize;
        if code.has_rest {
            let named = parameters - 1;
            let given = self.stack.len() - base;
            let rest: Vec<Value> = match given > named {
                true => self.stack.drain(base + named..).collect(),
                false => Vec::new(),
            };
            self.stack.resize(base + named, Value::Undefined);
            let rest = self.limits.list(rest);
            self.stack.push(rest);
        } else {
            self.stack.truncate(base + parameters);
        }
        let end = base + code.slots as usize;
        if self.frames.len() >= MOST_FRAMES || end > MOST_VALUES {
            return Err(TOO_DEEP);
        }
        self.limits.charge(code.slots as usize / 16)?;
        self.stack.resize(end, Value::Undefined);
        if module.machine.get() != self.id {
            self.link(&module);
        }
        self.frames.push(Frame {
            module,
            closure,
            code: index,
            at: 0,
            base: base as u32,
            floor: floor as u32,
        });
        Ok(())
    }

    /// Calls what is on the stack before its arguments. True if a function of
    /// the program or the prelude runs now.
    pub(super) fn call(&mut self, count: usize, place: Place) -> Result<bool> {
        let floor = self.stack.len() - count - 1;
        let callee = self.stack[floor].clone();
        self.call_value(&callee, floor, place, None)
    }

    /// The arguments are on the stack after `floor`.
    fn call_value(
        &mut self,
        callee: &Value,
        floor: usize,
        place: Place,
        receiver: Option<&'static str>,
    ) -> Result<bool> {
        if let Value::Function(Function(Callable::Closure(shared))) = callee {
            let found = match &*shared.body.borrow() {
                Body::Closure { module, code, .. } => Some((Rc::clone(module), *code)),
                _ => None,
            };
            if let Some((module, code)) = found {
                self.enter(module, code, Some(Rc::clone(shared)), floor + 1, floor)?;
                return Ok(true);
            }
        }
        if let Some(function) = built_in::called(callee) {
            return self.call_built_in(function, None, floor + 1, floor);
        }
        let mut text = match place.code.about(place.at) {
            Some(words) => format!("{words} is not a function."),
            None => format!("This is not a function, but {}.", callee.kind()),
        };
        if let Some(kind) = receiver
            && let Some(words) = place.code.about(place.at)
            && let Some((object, _)) = words.rsplit_once('.')
            && !object.is_empty()
        {
            text.push_str(&format!(" {} is {kind}.", object.trim_end_matches('?')));
        }
        fail(text)
    }

    /// Calls a function of the language. Its result goes to `floor`.
    pub(super) fn call_built_in(
        &mut self,
        function: BuiltIn,
        receiver: Option<&Value>,
        base: usize,
        floor: usize,
    ) -> Result<bool> {
        let (written, has_function) = match function.0.run {
            Run::Native(run) => {
                let receiver = receiver.unwrap_or(&Value::Undefined);
                let result = run(&mut self.limits, receiver, &self.stack[base..])?;
                self.stack.truncate(floor);
                self.stack.push(result);
                return Ok(false);
            }
            Run::Either(run, written) => {
                if matches!(self.stack.get(base), None | Some(Value::Undefined)) {
                    let receiver = receiver.unwrap_or(&Value::Undefined);
                    let result = run(&mut self.limits, receiver, &self.stack[base..])?;
                    self.stack.truncate(floor);
                    self.stack.push(result);
                    return Ok(false);
                }
                (written, true)
            }
            Run::Written(written) => (written, false),
            Run::Calling(written) => (written, true),
        };
        // The value before the point is the first argument.
        let base = if receiver.is_some() { floor } else { base };
        if has_function && !self.stack.get(base + 1).is_some_and(is_callable) {
            return fail(format!("{} needs a function.", function.0.name));
        }
        let Some(Value::Function(Function(Callable::Closure(shared)))) =
            self.names.get(written).map(|name| &name.value)
        else {
            return fail("This function is not there.");
        };
        let shared = Rc::clone(shared);
        let module = Rc::clone(&self.prelude);
        let code = match &*shared.body.borrow() {
            Body::Closure { code, .. } => *code,
            _ => 0,
        };
        self.enter(module, code, Some(shared), base, floor)?;
        Ok(true)
    }

    /// Calls `object.name(…)`. The object is on the stack before the arguments.
    pub(super) fn call_member(
        &mut self,
        count: usize,
        name: u32,
        module: &Module,
        place: Place,
    ) -> Result<bool> {
        let floor = self.stack.len() - count - 1;
        let constant = &module.constants[name as usize];
        let object = self.stack[floor].clone();
        if let Value::Object(object) = &object {
            let own = object
                .0
                .with_table(|table| table.get(&constant.value).cloned());
            if let Some(callee) = own {
                return self.call_value(&callee, floor, place, None);
            }
        }
        let method = constant.methods.as_ref().and_then(|all| all.of(&object));
        if let Some(entry) = method {
            return self.call_built_in(BuiltIn(entry), Some(&object), floor + 1, floor);
        }
        let name = constant.value.as_text().unwrap_or_default();
        match &object {
            Value::Function(Function(Callable::Ability(ability))) => {
                self.call_ability(*ability, name, floor)?;
                Ok(false)
            }
            Value::Undefined | Value::Null => {
                let words = place.code.about(place.at);
                let object_words = words.and_then(|words| words.rsplit_once('.'));
                let object = match object_words {
                    Some((words, _)) if !words.is_empty() => {
                        format!("{words}, which is {}", object.kind())
                    }
                    _ => object.kind().into(),
                };
                fail(format!("Cannot call {name} of {object}."))
            }
            _ => match built_in::member(&object, name) {
                Some(callee) => self.call_value(&callee, floor, place, None),
                None if place.code.about(place.at).is_none() => fail(format!(
                    "{name} is not a function of this, which is {}.",
                    object.kind()
                )),
                None => self.call_value(&Value::Undefined, floor, place, Some(object.kind())),
            },
        }
    }

    fn call_ability(&mut self, ability: u32, function: &str, floor: usize) -> Result<()> {
        let Some(ability) = self.abilities.get(ability as usize) else {
            return fail("This ability is not there.");
        };
        let arguments = &self.stack[floor + 1..];
        let result = self.host.call(ability, function, arguments);
        let is_strict = self.host.is_strict();
        let result = result.map_err(if is_strict { Stop::End } else { Stop::Fail })?;
        let result = adopt(&mut self.limits, &result)?;
        self.stack.truncate(floor);
        self.stack.push(result);
        Ok(())
    }

    /// Replaces a list on the stack by its items, and returns their number.
    pub(super) fn spread(&mut self) -> Result<usize> {
        let Some(Value::List(list)) = self.stack.pop() else {
            return Ok(0);
        };
        let count = list.len();
        self.limits.charge(count / 8)?;
        if self.stack.len() + count > MOST_VALUES {
            return Err(TOO_LARGE);
        }
        list.0
            .with_list(|items| self.stack.extend_from_slice(items));
        Ok(count)
    }

    /// The function and the line that run right now, for the author. Leaves
    /// out the prelude.
    pub(super) fn here(&self) -> (String, u32) {
        // A program may catch many mistakes while thousands wait.
        let mut frames = self.frames.iter().rev().take(MOST_LOOKED_AT);
        let Some(frame) = frames.find(|frame| !frame.module.is_hidden) else {
            return (String::new(), 1);
        };
        let code = &frame.module.codes[frame.code as usize];
        let at = (frame.at as usize).saturating_sub(1);
        let line = code.lines.get(at).copied().unwrap_or(1);
        if !code.name.is_empty() || frame.closure.is_none() {
            return ((*code.name).into(), line);
        }
        // A function without a name says where it was called.
        let mut same = frames.filter(|other| Rc::ptr_eq(&other.module, &frame.module));
        let named = same.find_map(|frame| {
            let name = &frame.module.codes[frame.code as usize].name;
            (!name.is_empty() || frame.closure.is_none()).then(|| (**name).into())
        });
        (named.unwrap_or_else(|| "a function".into()), line)
    }
}

fn is_callable(value: &Value) -> bool {
    let is_closure = matches!(value, Value::Function(Function(Callable::Closure(_))));
    is_closure || built_in::called(value).is_some()
}
