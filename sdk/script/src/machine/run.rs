//! Runs the instructions one after the other.

use alloc::{format, rc::Rc, string::String, vec::Vec};
use core::mem;

use super::{
    Machine,
    access::{self, Place},
    operators,
};
use crate::{
    Fault,
    built_in::{error_of, listed, message, put_all},
    code::{Capture, Op},
    heap::{Body, Shared},
    limits::{Result, Stop, TOO_LONG, fail},
    table::Table,
    value::{Callable, Function, List, Value},
};

/// Where a `try` goes on if something goes wrong.
pub struct Handler {
    frames: usize,
    height: usize,
    to: u32,
}

impl Machine {
    /// Runs until the first function is done.
    pub(super) fn go(&mut self) -> Result<Value, Fault> {
        loop {
            if let Some(result) = self.run_frame()? {
                return Ok(result);
            }
        }
    }

    /// Runs the last function until it calls another one or returns.
    fn run_frame(&mut self) -> Result<Option<Value>, Fault> {
        let Some(frame) = self.frames.last() else {
            return Ok(Some(Value::Undefined));
        };
        let module = Rc::clone(&frame.module);
        let closure = frame.closure.clone();
        let code = &module.codes[frame.code as usize];
        let base = frame.base as usize;
        let mut at = frame.at as usize;

        let stop = loop {
            /// Leaves the loop if something goes wrong.
            macro_rules! done {
                ($result:expr) => {
                    match $result {
                        Ok(value) => value,
                        Err(stop) => break stop,
                    }
                };
            }
            /// Calls something, and leaves this function if another one runs.
            macro_rules! call {
                ($result:expr) => {{
                    self.wait(at);
                    if done!($result) {
                        return Ok(None);
                    }
                }};
            }
            if self.limits.steps == 0 {
                at += 1;
                break TOO_LONG;
            }
            self.limits.steps -= 1;
            let op = code.ops[at];
            let place = Place { code, at };
            at += 1;
            match op {
                Op::Constant(index) => {
                    let value = module.constants[index as usize].value.clone();
                    self.stack.push(value);
                }
                Op::Small(number) => self.stack.push(Value::Number(number.into())),
                Op::Undefined => self.stack.push(Value::Undefined),
                Op::Null => self.stack.push(Value::Null),
                Op::Flag(flag) => self.stack.push(Value::Flag(flag)),
                Op::Get(slot) => {
                    let value = self.slot(base + slot as usize);
                    self.stack.push(value);
                }
                Op::Set(slot) => {
                    let value = self.pop();
                    match &mut self.stack[base + slot as usize] {
                        Value::Function(Function(Callable::Variable(shared))) => {
                            write_variable(shared, value);
                        }
                        slot => *slot = value,
                    }
                }
                Op::Fresh(slot) => {
                    self.stack[base + slot as usize] = self.variable(Value::Undefined);
                }
                Op::Renew(slot) => {
                    let value = self.slot(base + slot as usize);
                    self.stack[base + slot as usize] = self.variable(value);
                }
                Op::GetOuter(index) => {
                    let variable = outer(closure.as_ref(), index);
                    let value = variable.map_or(Value::Undefined, |shared| read_variable(&shared));
                    self.stack.push(value);
                }
                Op::SetOuter(index) => {
                    let value = self.pop();
                    if let Some(shared) = outer(closure.as_ref(), index) {
                        write_variable(&shared, value);
                    }
                }
                Op::GetGlobal(index) => {
                    let global = &module.globals[index as usize];
                    match self.names.get(global.place.get() as usize) {
                        Some(name) => self.stack.push(name.value.clone()),
                        None => done!(fail(format!("{} is not defined.", global.name))),
                    }
                }
                Op::FindGlobal(index) => {
                    let place = module.globals[index as usize].place.get() as usize;
                    let known = self.names.get(place);
                    let value = known.map_or(Value::Undefined, |name| name.value.clone());
                    self.stack.push(value);
                }
                Op::SetGlobal(index) => {
                    let value = self.pop();
                    done!(self.set_global(&module, index as usize, value));
                }
                Op::FirstGlobal(index) => {
                    let value = self.pop();
                    self.first_global(&module, index as usize, value);
                }
                Op::Count { up, slot } => {
                    let step = if up { 1.0 } else { -1.0 };
                    match &mut self.stack[base + slot as usize] {
                        Value::Number(number) => *number += step,
                        Value::Function(Function(Callable::Variable(shared))) => {
                            let number = done!(self.limits.number(&read_variable(shared)));
                            write_variable(shared, Value::Number(number + step));
                        }
                        other => *other = Value::Number(done!(self.limits.number(other)) + step),
                    }
                }
                Op::Pop => drop(self.pop()),
                Op::Double => {
                    let value = self.top().clone();
                    self.stack.push(value);
                }
                Op::DoubleTwo => {
                    let from = self.stack.len() - 2;
                    self.stack.extend_from_within(from..);
                }
                Op::Unary(unary) => {
                    let value = self.pop();
                    let result = done!(operators::unary(&mut self.limits, unary, &value));
                    self.stack.push(result);
                }
                Op::Binary(binary) => {
                    if let [.., left, Value::Number(b)] = &mut self.stack[..]
                        && let Value::Number(a) = left
                        && let Some(result) = operators::numbers(binary, *a, *b)
                    {
                        *left = result;
                        self.stack.pop();
                        continue;
                    }
                    let (b, a) = (self.pop(), self.pop());
                    let result = done!(operators::binary(&mut self.limits, binary, &a, &b));
                    self.stack.push(result);
                }
                Op::Number => {
                    if !matches!(self.top(), Value::Number(_)) {
                        let value = self.pop();
                        let number = done!(self.limits.number(&value));
                        self.stack.push(Value::Number(number));
                    }
                }
                Op::Join(count) => {
                    let from = self.stack.len() - count as usize;
                    let mut text = String::new();
                    done!(
                        self.stack[from..]
                            .iter()
                            .try_for_each(|value| { self.limits.write(value, &mut text) })
                    );
                    done!(self.limits.letters(text.len()));
                    self.stack.truncate(from);
                    self.stack.push(self.limits.text(text));
                }
                Op::Jump(to) => {
                    if (to as usize) < at && self.limits.heap.needs_search() {
                        done!(self.limits.collect());
                    }
                    at = to as usize;
                }
                Op::JumpIf(to) => {
                    if self.pop().truthy() {
                        at = to as usize;
                    }
                }
                Op::JumpUnless(to) => {
                    if !self.pop().truthy() {
                        at = to as usize;
                    }
                }
                Op::JumpUnlessBinary { binary, to } => {
                    let (b, a) = (self.pop(), self.pop());
                    let is_true = match (&a, &b) {
                        (Value::Number(a), Value::Number(b)) => {
                            operators::compare_numbers(binary, *a, *b)
                        }
                        _ => done!(operators::binary(&mut self.limits, binary, &a, &b)).truthy(),
                    };
                    if !is_true {
                        at = to as usize;
                    }
                }
                Op::AndJump(to) => {
                    if self.top().truthy() {
                        self.pop();
                    } else {
                        at = to as usize;
                    }
                }
                Op::OrJump(to) => {
                    if self.top().truthy() {
                        at = to as usize;
                    } else {
                        self.pop();
                    }
                }
                Op::ElseJump(to) => {
                    if self.top().is_nothing() {
                        self.pop();
                    } else {
                        at = to as usize;
                    }
                }
                Op::GivenJump(to) => {
                    if matches!(self.top(), Value::Undefined) {
                        self.pop();
                    } else {
                        at = to as usize;
                    }
                }
                Op::ChainJump(to) => {
                    let value = self.top();
                    if value.is_nothing() {
                        *value = Value::Undefined;
                        at = to as usize;
                    }
                }
                Op::Member(name) => {
                    let object = self.pop();
                    let name = &module.constants[name as usize].value;
                    let value = done!(access::member(&mut self.limits, &object, name, place));
                    self.stack.push(value);
                }
                Op::Index => {
                    let (key, object) = (self.pop(), self.pop());
                    let value = done!(access::index(&mut self.limits, &object, &key, place));
                    self.stack.push(value);
                }
                Op::SetMember { keep, name } => {
                    let (value, object) = (self.pop(), self.pop());
                    if keep {
                        self.stack.push(value.clone());
                    }
                    let name = &module.constants[name as usize].value;
                    done!(access::set(&mut self.limits, &object, name, value, place));
                }
                Op::SetIndex { keep } => {
                    let (value, key, object) = (self.pop(), self.pop(), self.pop());
                    if keep {
                        self.stack.push(value.clone());
                    }
                    done!(access::set(&mut self.limits, &object, &key, value, place));
                }
                Op::Delete => {
                    let (key, object) = (self.pop(), self.pop());
                    let result = done!(access::delete(&mut self.limits, &object, &key, place));
                    self.stack.push(result);
                }
                Op::Call(count) => call!(self.call(count as usize, place)),
                Op::CallMember { count, name } => {
                    call!(self.call_member(count.into(), name, &module, place));
                }
                Op::CallBuiltIn { count, function } => {
                    let function = &module.constants[function as usize].value;
                    let Value::Function(Function(Callable::BuiltIn(function))) = function else {
                        continue;
                    };
                    let base = self.stack.len() - count as usize;
                    call!(self.call_built_in(*function, None, base, base));
                }
                Op::CallList => {
                    let count = done!(self.spread());
                    call!(self.call(count, place));
                }
                Op::CallMemberList(name) => {
                    let count = done!(self.spread());
                    call!(self.call_member(count, name, &module, place));
                }
                Op::List(count) => {
                    let from = self.stack.len() - count as usize;
                    let items: Vec<Value> = self.stack.drain(from..).collect();
                    self.stack.push(self.limits.list(items));
                }
                Op::Push => {
                    let from = self.stack.len() - 2;
                    if let Value::List(list) = &self.stack[from] {
                        done!(self.limits.grow(&list.0));
                    }
                    let value = self.pop();
                    if let Value::List(list) = self.top() {
                        list.0.change_list(|items| items.push(value));
                    }
                }
                Op::PushAll => {
                    let value = self.pop();
                    let more = done!(listed(&mut self.limits, &value, None));
                    if let (Value::List(more), Value::List(list)) = (more, self.top().clone()) {
                        done!(self.limits.extend(&list.0, more.len()));
                        let more = more.items();
                        list.0.change_list(|items| items.extend(more));
                    }
                }
                Op::Object => {
                    let object = self.limits.object(Table::default());
                    self.stack.push(object);
                }
                Op::Put(name) => {
                    let value = self.pop();
                    let name = module.constants[name as usize].value.clone();
                    if let Value::Object(object) = self.top().clone() {
                        done!(access::put(&mut self.limits, &object, name, value));
                    }
                }
                Op::PutKey => {
                    let (value, key) = (self.pop(), self.pop());
                    let object = self.top().clone();
                    done!(access::set(&mut self.limits, &object, &key, value, place));
                }
                Op::PutAll => {
                    let value = self.pop();
                    let object = self.top().clone();
                    done!(put_all(&mut self.limits, &object, &value));
                }
                Op::Closure(index) => {
                    let captures = module.codes[index as usize].captures.iter();
                    let captured = captures.map(|capture| {
                        let known = match capture {
                            Capture::Slot(slot) => match &self.stack[base + *slot as usize] {
                                Value::Function(Function(Callable::Variable(shared))) => {
                                    Some(Rc::clone(shared))
                                }
                                _ => None,
                            },
                            Capture::Outer(index) => outer(closure.as_ref(), *index),
                        };
                        let empty = || {
                            let body = Body::Variable(Value::Undefined);
                            Shared::new(Some(&self.limits.heap), body)
                        };
                        known.unwrap_or_else(empty)
                    });
                    let body = Body::Closure {
                        module: Rc::clone(&module),
                        code: index,
                        captured: captured.collect(),
                    };
                    let shared = Shared::new(Some(&self.limits.heap), body);
                    self.stack
                        .push(Value::Function(Function(Callable::Closure(shared))));
                }
                Op::Return => {
                    let result = self.pop();
                    let floor = self.frames.pop().map_or(0, |frame| frame.floor);
                    self.stack.truncate(floor as usize);
                    if self.frames.is_empty() {
                        return Ok(Some(result));
                    }
                    self.stack.push(result);
                    return Ok(None);
                }
                Op::Throw => break Stop::Throw(self.pop()),
                Op::ThrowAgain => {
                    self.is_again = true;
                    break Stop::Throw(self.pop());
                }
                Op::Try(to) => self.handlers.push(Handler {
                    frames: self.frames.len(),
                    height: self.stack.len(),
                    to,
                }),
                Op::EndTry => drop(self.handlers.pop()),
                Op::Each { names, slot } => {
                    let value = self.pop();
                    let value = done!(access::each(&mut self.limits, value, names, place));
                    let slot = base + slot as usize;
                    self.stack[slot] = value;
                    self.stack[slot + 1] = Value::Number(0.0);
                }
                Op::Next { slot, to } => {
                    let slot = base + slot as usize;
                    let from = self.stack[slot + 1].as_number().unwrap_or(0.0) as usize;
                    match done!(access::next(&mut self.limits, &self.stack[slot], from)) {
                        Some((value, next)) => {
                            self.stack[slot + 1] = Value::Number(next as f64);
                            self.stack.push(value);
                        }
                        None => {
                            self.stack[slot] = Value::Undefined;
                            at = to as usize;
                        }
                    }
                }
                Op::Listed => {
                    let value = self.pop();
                    let list = done!(listed(&mut self.limits, &value, None));
                    self.stack.push(list);
                }
                Op::Item(index) => {
                    let list = self.pop();
                    let list = list.as_list();
                    let item = list.and_then(|list| list.get(index as usize));
                    self.stack.push(item.unwrap_or(Value::Undefined));
                }
                Op::Rest(from) => {
                    let list = self.pop();
                    let from = from as usize;
                    let len = list.as_list().map_or(0, |list| list.len());
                    done!(self.limits.items(len.saturating_sub(from)));
                    let rest = |list: &List| {
                        let rest = |items: &[Value]| items.get(from..).map(<[Value]>::to_vec);
                        list.0.with_list(rest)
                    };
                    let items = list.as_list().and_then(rest).unwrap_or_default();
                    self.stack.push(self.limits.list(items));
                }
                Op::RestObject(count) => {
                    let names = self.stack.split_off(self.stack.len() - count as usize);
                    let object = self.pop();
                    let rest = done!(access::without(&mut self.limits, &object, &names));
                    self.stack.push(rest);
                }
                Op::Something => {
                    let kind = self.top().kind();
                    if self.top().is_nothing() {
                        done!(fail(format!("Cannot take anything out of {kind}.")));
                    }
                }
            }
        };
        self.wait(at);
        self.catch(stop)?;
        Ok(None)
    }

    /// Notes where the last function goes on.
    fn wait(&mut self, at: usize) {
        if let Some(frame) = self.frames.last_mut() {
            frame.at = at as u32;
        }
    }

    /// Goes on at the last `try`, or ends everything.
    fn catch(&mut self, stop: Stop) -> Result<(), Fault> {
        let is_limit = matches!(stop, Stop::Limit(_));
        let is_end = is_limit || matches!(stop, Stop::End(_));
        let place = match mem::take(&mut self.is_again) {
            true => mem::take(&mut self.origin),
            false => self.here(),
        };
        let handler = if is_end { None } else { self.handlers.pop() };
        let Some(handler) = handler else {
            return Err(Fault {
                function: place.0,
                line: place.1,
                text: message(&stop),
                limit: is_limit,
            });
        };
        self.origin = place;
        self.frames.truncate(handler.frames);
        self.stack.truncate(handler.height);
        self.wait(handler.to as usize);
        let error = match stop {
            Stop::Throw(value) => value,
            stop => {
                self.limits.steps = self.limits.steps.saturating_sub(MISTAKE_STEPS);
                let text = self.limits.text(message(&stop));
                error_of(&self.limits, "Error", text)
            }
        };
        self.stack.push(error);
        Ok(())
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Undefined)
    }

    fn top(&mut self) -> &mut Value {
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    fn slot(&self, place: usize) -> Value {
        match &self.stack[place] {
            Value::Function(Function(Callable::Variable(shared))) => read_variable(shared),
            value => value.clone(),
        }
    }

    fn variable(&self, value: Value) -> Value {
        let shared = Shared::new(Some(&self.limits.heap), Body::Variable(value));
        Value::Function(Function(Callable::Variable(shared)))
    }
}

/// Describing a mistake takes much longer than one step.
const MISTAKE_STEPS: u32 = 50;

/// A variable that the running function got when it was made.
fn outer(closure: Option<&Rc<Shared>>, index: u32) -> Option<Rc<Shared>> {
    match &*closure?.body.borrow() {
        Body::Closure { captured, .. } => captured.get(index as usize).cloned(),
        _ => None,
    }
}

fn read_variable(shared: &Shared) -> Value {
    match &*shared.body.borrow() {
        Body::Variable(value) => value.clone(),
        _ => Value::Undefined,
    }
}

fn write_variable(shared: &Shared, value: Value) {
    let before = mem::replace(&mut *shared.body.borrow_mut(), Body::Variable(value));
    drop(before);
}
