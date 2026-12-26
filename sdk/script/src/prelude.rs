//! The part of the language that is written in the language itself.

use alloc::rc::Rc;

use crate::{Problem, code::Module, compile, parse};

const SOURCE: &str = include_str!("prelude.js");

/// Its functions in their order. A machine knows them by their place.
pub const NAMES: &[&str] = &[
    "arrayFrom",
    "forEach",
    "map",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "some",
    "every",
    "reduce",
    "reduceRight",
    "flatMap",
    "sort",
    "toSorted",
    "replace",
    "replaceAll",
    "filled",
    "forEachIn",
    "groupBy",
    "groupInMap",
];

/// Only used while this crate is compiled, so a wrong name is found there.
pub const fn place(name: &str) -> usize {
    let mut place = 0;
    while place < NAMES.len() {
        if is_same(NAMES[place].as_bytes(), name.as_bytes()) {
            return place;
        }
        place += 1;
    }
    panic!("the prelude has no such function")
}

const fn is_same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

pub fn read() -> Result<Rc<Module>, Problem> {
    let statements = parse::statements(SOURCE)?;
    Ok(compile::program(SOURCE, &statements, true)?.module)
}
