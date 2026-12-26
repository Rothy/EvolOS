//! Runs programs and keeps their values.

use alloc::{boxed::Box, string::String, vec::Vec};

use crate::{Expression, Fault, Program, Statements, Value};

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

/// The values at one moment. Independent of everything that happens later.
pub struct Snapshot {}

pub struct Machine {}

impl Machine {
    /// Runs the constants and other lines outside of functions once.
    pub fn new(
        _program: &Program,
        _values: Vec<(String, Value)>,
        _host: Box<dyn Host>,
        _budget: &mut Budget,
    ) -> Result<Self, Fault> {
        todo!()
    }

    /// `locals` in the order of their names in [`Expression::read`].
    pub fn value(
        &mut self,
        _what: &Expression,
        _locals: &[Value],
        _budget: &mut Budget,
    ) -> Result<Value, Fault> {
        todo!()
    }

    pub fn run(
        &mut self,
        _what: &Statements,
        _locals: &[Value],
        _budget: &mut Budget,
    ) -> Result<(), Fault> {
        todo!()
    }

    /// Writes to a place such as `task.done`.
    pub fn set(
        &mut self,
        _place: &Expression,
        _locals: &[Value],
        _value: Value,
        _budget: &mut Budget,
    ) -> Result<(), Fault> {
        todo!()
    }

    /// The values the machine began with, as they are now.
    pub fn values(&self) -> Vec<(String, Value)> {
        todo!()
    }

    /// Also holds the constants of the program, because lists in them change.
    pub fn snapshot(&self) -> Snapshot {
        todo!()
    }

    pub fn restore(&mut self, _to: &Snapshot) {
        todo!()
    }

    /// Whether anything is different from the snapshot, also deep inside.
    pub fn changed(&self, _since: &Snapshot) -> bool {
        todo!()
    }
}
