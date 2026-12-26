//! Copies values with everything inside, from one heap to another.

use alloc::{collections::BTreeMap, rc::Rc, vec::Vec};
use core::mem;

use crate::{
    heap::{Body, Heap, Shared},
    limits::ALLOCATED,
    table::Table,
    value::{COPIED, Callable, Function, List, Object, Text, Value},
};

/// The steps for one more list or object.
const COPY: usize = 8;

pub struct Copier<'a> {
    heap: &'a Rc<Heap>,
    /// Whether values that already are in this heap stay what they are.
    keep: bool,
    /// Whether copies of frozen things can be changed.
    thaws: bool,
    known: BTreeMap<usize, Value>,
    waiting: Vec<(Rc<Shared>, Rc<Shared>)>,
    /// The steps that it may still take.
    pub left: usize,
}

impl Copier<'_> {
    pub fn new(heap: &Rc<Heap>, keep: bool) -> Copier<'_> {
        Copier {
            heap,
            keep,
            thaws: false,
            known: BTreeMap::new(),
            waiting: Vec::new(),
            left: usize::MAX,
        }
    }

    pub fn thawing(heap: &Rc<Heap>) -> Copier<'_> {
        Copier {
            thaws: true,
            ..Copier::new(heap, false)
        }
    }

    /// The same list twice in what was copied stays the same list. `None` if
    /// the heap is too small, or if nothing is left of the steps.
    pub fn copy(&mut self, value: &Value) -> Option<Value> {
        self.copied(value, |heap, bytes| heap.has_room(bytes))
    }

    /// The same for something that was in this heap before.
    pub fn copy_all(&mut self, value: &Value) -> Value {
        self.copied(value, |_, _| true).unwrap_or(Value::Undefined)
    }

    fn copied(&mut self, value: &Value, fits: fn(&Heap, usize) -> bool) -> Option<Value> {
        if let Value::Text(text) = value
            && !fits(self.heap, text.as_str().len())
        {
            return None;
        }
        let copied = self.shallow(value);
        while let Some((from, to)) = self.waiting.pop() {
            let steps = match &*from.body.borrow() {
                Body::List(items) => items.len() / 2 + COPY,
                Body::Table(table) => table.len() * ALLOCATED + COPY,
                _ => 0,
            };
            self.left = self.left.saturating_sub(steps);
            if self.left == 0 {
                return None;
            }
            let body = match &*from.body.borrow() {
                Body::List(items) => {
                    if !fits(self.heap, items.len() * mem::size_of::<Value>()) {
                        return None;
                    }
                    Body::List(items.iter().map(|item| self.shallow(item)).collect())
                }
                Body::Table(table) => {
                    if !fits(self.heap, table.bytes()) {
                        return None;
                    }
                    let mut copied = Table::default();
                    for (key, value) in table.entries() {
                        copied.set(self.shallow(key), self.shallow(value));
                    }
                    Body::Table(copied)
                }
                _ => continue,
            };
            to.change(|empty| *empty = body);
            // Texts are only counted now.
            if !fits(self.heap, 0) {
                return None;
            }
            to.frozen.set(from.frozen.get() && !self.thaws);
        }
        Some(copied)
    }

    /// Copies one level and notes the rest.
    fn shallow(&mut self, value: &Value) -> Value {
        let make: fn(Rc<Shared>) -> Value = match value {
            Value::List(_) => |shared| Value::List(List(shared)),
            Value::Object(_) => |shared| Value::Object(Object(shared)),
            Value::Function(Function(Callable::Set(_))) => {
                |shared| Value::Function(Function(Callable::Set(shared)))
            }
            Value::Function(Function(Callable::Map(_))) => {
                |shared| Value::Function(Function(Callable::Map(shared)))
            }
            // Texts never change, but one from outside has to be counted.
            Value::Text(text) if self.keep && !text.is_of(self.heap) => {
                self.left = self.left.saturating_sub(text.as_str().len() / COPIED);
                return Value::Text(Text::new(Some(self.heap), text.as_str()));
            }
            // Functions have no content to copy.
            _ => return value.clone(),
        };
        let Some(from) = value.shared() else {
            return value.clone();
        };
        if self.keep && from.is_of(self.heap) {
            return value.clone();
        }
        if let Some(known) = self.known.get(&value.address()) {
            return known.clone();
        }
        let to = Shared::new(Some(self.heap), Body::Nothing);
        self.waiting.push((Rc::clone(from), Rc::clone(&to)));
        let copied = make(to);
        self.known.insert(value.address(), copied.clone());
        copied
    }
}
