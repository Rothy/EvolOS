//! Runs programs and keeps their values.

use alloc::{
    borrow::ToOwned,
    boxed::Box,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};
use core::{
    mem,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    Expression, Fault, MEMORY, Program, Statements, built_in,
    code::Module,
    heap::Heap,
    limits::{Limits, Stop},
    prelude,
    value::{Callable, Function, Value},
};

mod access;
mod calls;
mod names;
mod operators;
mod run;

use calls::Frame;
use names::{Kind, Name, adopt};
pub use names::{Snapshot, copied};
use run::Handler;

/// How long something may still run.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub steps: u32,
}

impl Budget {
    pub fn new(steps: u32) -> Self {
        Budget { steps }
    }
}

/// What a program can reach outside of itself.
pub trait Host {
    /// The abilities that the view named, such as `time`.
    fn abilities(&self) -> &[&str];

    /// `Err` holds a sentence for the author of the program.
    fn call(&mut self, ability: &str, function: &str, arguments: &[Value])
    -> Result<Value, String>;

    /// Begins the random numbers.
    fn seed(&mut self) -> u64;

    /// How many bytes the values may use.
    fn memory(&self) -> usize {
        MEMORY
    }

    /// Whether a mistake in `call` ends the program, even inside of `try`.
    fn is_strict(&self) -> bool {
        false
    }
}

/// For a view that uses nothing from outside. Holds the seed.
pub struct NoAbilities(pub u64);

impl Host for NoAbilities {
    fn abilities(&self) -> &[&str] {
        &[]
    }

    fn call(&mut self, _: &str, _: &str, _: &[Value]) -> Result<Value, String> {
        Err("There are no abilities.".into())
    }

    fn seed(&mut self) -> u64 {
        self.0
    }
}

pub struct Machine {
    limits: Limits,
    /// The functions of the prelude in their order, then everything else.
    names: Vec<Name>,
    prelude: Rc<Module>,
    abilities: Vec<String>,
    host: Box<dyn Host>,
    /// Modules remember the machine that they are linked to.
    id: u64,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    handlers: Vec<Handler>,
    /// Where the last error that was caught came from.
    origin: (String, u32),
    /// Whether `finally` throws such an error again.
    is_again: bool,
}

/// What the prelude may use to begin.
const PRELUDE_STEPS: u32 = 10_000;
/// Larger stacks are given back after a run.
const KEPT: usize = 1024;

static LAST_ID: AtomicU64 = AtomicU64::new(0);

impl Machine {
    /// Runs the constants and other lines outside of functions once.
    pub fn new(
        program: &Program,
        values: Vec<(String, Value)>,
        host: Box<dyn Host>,
        budget: &mut Budget,
    ) -> Result<Self, Fault> {
        let mut host = host;
        let hidden = prelude::read().map_err(|problem| Fault {
            function: String::new(),
            line: problem.line,
            text: problem.text,
            limit: false,
        })?;
        let abilities = host.abilities().iter().map(|name| (*name).to_owned());
        let abilities: Vec<String> = abilities.collect();
        let mut machine = Machine {
            limits: Limits {
                heap: Heap::new(host.memory()),
                steps: 0,
                random: host.seed(),
            },
            names: Vec::new(),
            prelude: Rc::clone(&hidden),
            abilities,
            host,
            id: LAST_ID.fetch_add(1, Ordering::Relaxed) + 1,
            stack: Vec::new(),
            frames: Vec::new(),
            handlers: Vec::new(),
            origin: (String::new(), 1),
            is_again: false,
        };
        for name in prelude::NAMES {
            machine.add_name(name, Value::Undefined, Kind::Hidden);
        }
        machine.start(&hidden, &[], None, &mut Budget::new(PRELUDE_STEPS))?;
        machine.limits.steps = budget.steps;
        let added = machine.add_names(program, values);
        budget.steps = machine.limits.steps;
        added?;
        machine.start(&program.module, &[], None, budget)?;
        Ok(machine)
    }

    fn add_name(&mut self, name: &str, value: Value, kind: Kind) {
        let name = name.into();
        self.names.push(Name { name, value, kind });
    }

    fn add_names(&mut self, program: &Program, values: Vec<(String, Value)>) -> Result<(), Fault> {
        for (name, value) in values {
            let part = program.parts().iter().find(|part| part.name == name);
            let is_taken = program.defined.get(&*name) == Some(&true);
            if is_taken || built_in::global(&name).is_some() {
                let owner = if is_taken {
                    "a part of the program"
                } else {
                    "the language"
                };
                return Err(Fault {
                    function: String::new(),
                    line: part.map_or(1, |part| part.line),
                    text: format!("The value {name} has the name of {owner}. Rename one of them."),
                    limit: false,
                });
            }
            let value = adopt(&mut self.limits, &value).map_err(|stop| fault(&stop))?;
            self.add_name(&name, value, Kind::Value);
        }
        for (name, is_constant) in &*program.defined {
            if self.find_name(name).is_none() {
                let kind = if *is_constant {
                    Kind::Constant
                } else {
                    Kind::Variable
                };
                self.add_name(name, Value::Undefined, kind);
            }
        }
        for index in 0..self.abilities.len() {
            let name = self.abilities[index].clone();
            if self.find_name(&name).is_none() {
                let ability = Value::Function(Function(Callable::Ability(index as u32)));
                self.add_name(&name, ability, Kind::Constant);
            }
        }
        Ok(())
    }

    /// `locals` in the order of their names in [`Expression::read`].
    pub fn value(
        &mut self,
        what: &Expression,
        locals: &[Value],
        budget: &mut Budget,
    ) -> Result<Value, Fault> {
        self.start(&what.module, locals, None, budget)
    }

    pub fn run(
        &mut self,
        what: &Statements,
        locals: &[Value],
        budget: &mut Budget,
    ) -> Result<(), Fault> {
        self.start(&what.module, locals, None, budget)?;
        Ok(())
    }

    /// Writes to a place such as `task.done`.
    pub fn set(
        &mut self,
        place: &Expression,
        locals: &[Value],
        value: Value,
        budget: &mut Budget,
    ) -> Result<(), Fault> {
        let Some(module) = &place.set else {
            return Err(fault(&Stop::Fail(
                "Nothing can be written to this place.".to_string(),
            )));
        };
        self.start(module, locals, Some(value), budget)?;
        Ok(())
    }

    fn start(
        &mut self,
        module: &Rc<Module>,
        locals: &[Value],
        last: Option<Value>,
        budget: &mut Budget,
    ) -> Result<Value, Fault> {
        self.limits.steps = budget.steps;
        let result = self.begin_with(module, locals, last);
        let result = result.map_err(|stop| fault(&stop)).and_then(|()| self.go());
        budget.steps = self.limits.steps;
        self.frames.clear();
        self.stack.clear();
        self.handlers.clear();
        self.frames.shrink_to(KEPT);
        self.stack.shrink_to(KEPT);
        self.origin = (String::new(), 1);
        result
    }

    fn begin_with(
        &mut self,
        module: &Rc<Module>,
        locals: &[Value],
        last: Option<Value>,
    ) -> Result<(), Stop> {
        for local in locals {
            let local = adopt(&mut self.limits, local)?;
            self.stack.push(local);
        }
        if let Some(value) = last {
            let place = module.codes[0].parameters as usize - 1;
            self.stack.resize(place, Value::Undefined);
            let value = adopt(&mut self.limits, &value)?;
            self.stack.push(value);
        }
        self.begin(module)
    }
}

impl Drop for Machine {
    /// Closures and lists that hold each other would stay otherwise.
    fn drop(&mut self) {
        self.stack.clear();
        self.frames.clear();
        let names = mem::take(&mut self.names);
        drop(names);
        self.limits.heap.free();
    }
}

/// Before anything ran.
fn fault(stop: &Stop) -> Fault {
    Fault {
        function: String::new(),
        line: 1,
        text: built_in::message(stop),
        limit: matches!(stop, Stop::Limit(_)),
    }
}
