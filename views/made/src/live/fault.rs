//! Why a program of a view stopped, for the model that wrote it.

use alloc::{format, string::String};
use evolos_script::Fault;
use evolos_view_parts::Problem;

const LONGEST: usize = 160;

/// `line` and `source` belong to the calculation or to the statements that ran.
pub fn at_fault(fault: &Fault, part: &str, line: u32, source: &str) -> Problem {
    let source = quoted(source);
    let text = fault.text.trim();
    if fault.function.is_empty() {
        let text = format!("{text} This was: {source}.");
        return Problem::new(part, Some(line), text);
    }
    let function = &fault.function;
    let text =
        format!("{text} This was in {function}(), which began in {part}, line {line}: {source}.");
    Problem::new("processes", Some(fault.line), text)
}

pub fn quoted(source: &str) -> String {
    if source.len() <= LONGEST {
        return format!("`{source}`");
    }
    format!("`{}…`", &source[..source.floor_char_boundary(LONGEST)])
}
