//! Programs, calculations and statements that were read and can run.

use alloc::{
    collections::BTreeMap,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use crate::{
    Problem, built_in,
    code::Module,
    compile, parse,
    syntax::{Body, Do, Function, Node, Pattern, Statement, What},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Constant,
}

/// One function or constant of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// A constant that holds a function counts as a function.
    pub kind: Kind,
    pub name: String,
    /// As they were written, with their default values.
    pub parameters: Vec<String>,
    /// The comment right before it, without the slashes.
    pub comment: String,
    pub line: u32,
    /// Exactly as it was written, without the comment.
    pub text: String,
    /// What it uses from outside: other parts, values and abilities.
    pub names: Vec<String>,
}

/// The processes of a view.
#[derive(Clone, Debug)]
pub struct Program {
    pub(crate) module: Rc<Module>,
    /// What it declares, and whether that is a function or a constant.
    pub(crate) defined: Rc<BTreeMap<Rc<str>, bool>>,
    parts: Rc<[Part]>,
    names: Rc<[String]>,
}

impl Program {
    pub fn read(source: &str) -> Result<Self, Problem> {
        let statements = parse::statements(source)?;
        let used = compile::program(source, &statements, false)?;
        let mut parts = Vec::new();
        let mut end = 0;
        for (statement, names) in statements.iter().zip(&used.names) {
            let comment = comment(&source[end..statement.at], end == 0);
            add_parts(source, statement, &comment, names, &mut parts);
            end = statement.end;
        }
        let outside = used
            .names
            .iter()
            .flatten()
            .filter(|name| !used.defined.contains_key(*name));
        Ok(Program {
            module: used.module,
            names: unique(outside).into(),
            defined: Rc::new(used.defined),
            parts: parts.into(),
        })
    }

    /// The functions and constants in their order.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// What the program uses and does not define: values and abilities.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

fn unique<'a>(names: impl Iterator<Item = &'a Rc<str>>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for name in names {
        if !all.iter().any(|known| **known == **name) {
            all.push(name.to_string());
        }
    }
    all
}

fn add_parts(
    source: &str,
    statement: &Statement,
    comment: &str,
    names: &[Rc<str>],
    parts: &mut Vec<Part>,
) {
    let mut add = |name: &Rc<str>, function: Option<&Function>| {
        parts.push(Part {
            kind: match function {
                Some(_) => Kind::Function,
                None => Kind::Constant,
            },
            name: name.to_string(),
            parameters: function.map_or(Vec::new(), |function| parameters(source, function)),
            comment: comment.into(),
            line: crate::tokens::problem(source, statement.at, "").line,
            text: source[statement.at..statement.end].into(),
            names: unique(names.iter().filter(|used| *used != name)),
        });
    };
    match &statement.what {
        Do::Function(function) => add(&function.name, Some(function)),
        Do::Declare(_, items) => {
            for (pattern, value) in items {
                let function = value.as_ref().and_then(|value| match &value.what {
                    What::Function(function) => Some(&**function),
                    _ => None,
                });
                pattern.names(&mut |_, name| add(name, function));
            }
        }
        _ => {}
    }
}

fn parameters(source: &str, function: &Function) -> Vec<String> {
    // The text between two of them is only a comma.
    let first = function.parameters.iter().map(|(pattern, _)| pattern);
    let mut starts: Vec<usize> = first.map(Pattern::at).collect();
    if let Some(rest) = &function.rest {
        starts.push(rest.at());
    }
    let body = match &function.body {
        Body::Statements(_) => None,
        Body::Value(node) => Some(node.at),
    };
    let mut all = Vec::new();
    for (index, start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied();
        let written = &source[*start..end.or(body).unwrap_or(source.len())];
        let written = written[..value_end(written)].trim_end();
        let is_rest = function.rest.is_some() && index + 1 == starts.len();
        all.push(alloc::format!(
            "{}{written}",
            if is_rest { "..." } else { "" }
        ));
    }
    all
}

/// Where a comma, a bracket or an arrow ends what was written.
fn value_end(written: &str) -> usize {
    let mut open = 0_usize;
    let mut quote = None;
    let mut before = ' ';
    for (at, letter) in written.char_indices() {
        match (quote, letter) {
            (Some(known), _) if letter == known && before != '\\' => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(letter),
            (None, '(' | '[' | '{') => open += 1,
            (None, ')' | ']' | '}') if open > 0 => open -= 1,
            (None, ')' | ',') if open == 0 => return at,
            (None, '>') if open == 0 && before == '=' => return at - 1,
            _ => {}
        }
        before = letter;
    }
    written.len()
}

/// The comment in the gap before a statement, up to the last empty line.
fn comment(gap: &str, is_first: bool) -> String {
    // A comment on the line of the statement before belongs to that one.
    let gap = match gap.split_once('\n') {
        Some((_, rest)) if !is_first => rest,
        None if !is_first => return String::new(),
        _ => gap,
    };
    let mut lines: Vec<&str> = Vec::new();
    // What comes after the last line break is on the line of the statement.
    for line in gap.lines() {
        let line = line.trim();
        if line.is_empty() {
            lines.clear();
            continue;
        }
        let line = line.trim_start_matches(['/', '*']).trim_end_matches("*/");
        lines.push(line.trim());
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/// A calculation.
#[derive(Clone, Debug)]
pub struct Expression {
    pub(crate) module: Rc<Module>,
    /// Writes to it.
    pub(crate) set: Option<Rc<Module>>,
    names: Rc<[String]>,
}

impl Expression {
    /// `locals` are the names for the values that come with each run, such as
    /// the row of a repetition. The last one wins if a name is there twice.
    pub fn read(text: &str, locals: &[&str]) -> Result<Self, Problem> {
        let node = parse::value(text)?;
        let used = compile::value(text, &node, locals)?;
        let names = unique(used.names.iter().flatten());
        let set = place(node).and_then(|place| compile::set(text, &place, locals).ok());
        Ok(Expression {
            module: used.module,
            set: set.map(|used| used.module),
            names: names.into(),
        })
    }

    /// What it uses from outside, without the locals.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether [`crate::Machine::set`] can write to it, as to `task.done`.
    pub fn is_place(&self) -> bool {
        self.set.is_some()
    }
}

fn place(node: Node) -> Option<Pattern> {
    match &node.what {
        What::Name(name) => Some(Pattern::Name(node.at, Rc::clone(name))),
        What::Links { links, .. } if links.iter().all(|link| !link.is_optional) => {
            Some(Pattern::Place(node))
        }
        _ => None,
    }
}

/// Code that changes something.
#[derive(Clone, Debug)]
pub struct Statements {
    pub(crate) module: Rc<Module>,
    names: Rc<[String]>,
}

impl Statements {
    /// `locals` as in [`Expression::read`].
    pub fn read(text: &str, locals: &[&str]) -> Result<Self, Problem> {
        let statements = parse::statements(text)?;
        let used = compile::statements(text, &statements, locals)?;
        Ok(Statements {
            module: used.module,
            names: unique(used.names.iter().flatten()).into(),
        })
    }

    /// What they use from outside, without the locals.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// Whether the name belongs to the language, such as `Math`.
pub fn is_built_in(name: &str) -> bool {
    matches!(name, "undefined" | "NaN" | "Infinity") || built_in::global(name).is_some()
}

/// What to use instead of something that browsers have and EvolOS has not,
/// such as `setTimeout`.
pub fn instead_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "setTimeout"
        | "setInterval"
        | "requestAnimationFrame"
        | "clearTimeout"
        | "clearInterval"
        | "cancelAnimationFrame" => "Timers are not there. Use \"every\" in the view.",
        "Date" | "performance" => {
            "Dates are not there. Name the ability \"time\" and call time.now()."
        }
        "document" | "window" | "globalThis" | "self" | "navigator" | "location" | "event"
        | "addEventListener" => {
            "There is no web page. Change the values, and the view draws itself."
        }
        "alert" | "confirm" | "prompt" => "There are no dialogs. Show a text in the view.",
        "fetch" | "XMLHttpRequest" | "WebSocket" => {
            "Programs cannot reach the network. Use an ability."
        }
        "localStorage" | "sessionStorage" | "indexedDB" => {
            "There is no storage. The values of the view are kept."
        }
        "Promise" | "queueMicrotask" => "Promises are not there. Everything runs at once.",
        "RegExp" => "Regular expressions are not there. Use split, indexOf and replaceAll.",
        "Symbol" | "Proxy" | "Reflect" | "WeakMap" | "WeakSet" | "WeakRef" => {
            "This is not there. Use objects, Map or Set."
        }
        "BigInt" => "Big numbers are not there. Whole numbers are exact up to 2 ** 53.",
        "Intl" => "Intl is not there. Use toLocaleString or toFixed.",
        "Int8Array" | "Uint8Array" | "Uint8ClampedArray" | "Int16Array" | "Uint16Array"
        | "Int32Array" | "Uint32Array" | "Float32Array" | "Float64Array" | "ArrayBuffer" => {
            "Typed arrays are not there. Use a list."
        }
        "Function" | "eval" => "Code cannot be made of texts. Use a function.",
        "require" | "module" | "exports" => "Modules are not there. Everything is in one program.",
        "Image" | "Audio" | "Canvas" => "This is not there. Draw with the elements of the view.",
        "crypto" => "crypto is not there. Use Math.random.",
        _ => return None,
    })
}
