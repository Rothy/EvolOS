//! Runs the programs of a view, a part of JavaScript with hard limits.
//!
//! ```text
//! let program = Program::read(source)?;             // Problem: line, column, text
//! let deal = Statements::read("deal(n)", &["n"])?;  // the names of the locals
//! let mut machine = Machine::new(&program, values, host, &mut Budget::new(EVENT_STEPS))?;
//! machine.run(&deal, &[Value::Number(3.0)], &mut Budget::new(EVENT_STEPS))?;
//! ```
#![no_std]

extern crate alloc;

mod built_in;
mod code;
mod compile;
mod copy;
mod heap;
pub mod json;
mod limits;
mod machine;
mod number;
mod parse;
mod prelude;
mod problem;
mod program;
mod syntax;
mod table;
mod tokens;
mod value;

pub use machine::{Budget, Host, Machine, NoAbilities, Snapshot};
pub use problem::{Fault, Problem};
pub use program::{Expression, Kind, Part, Program, Statements, instead_of, is_built_in};
pub use value::{Function, List, Object, Text, Value};

/// Enough steps for what a click or a tick starts, such as a search for the
/// next move in chess.
pub const EVENT_STEPS: u32 = 30_000_000;
/// Enough steps for everything that is calculated to draw a view once.
pub const LOOK_STEPS: u32 = 5_000_000;
/// The bytes that the values of one machine may use. Four open views, the
/// snapshot of an event and the letters have to fit into the 48 MiB of the
/// chat.
pub const MEMORY: usize = 6 << 20;
