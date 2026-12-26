//! Turns the tree of a program into instructions.

use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use core::{cell::Cell, mem};

use crate::{
    Problem, built_in,
    code::{Capture, Code, Constant, Global, Module, Op, UNKNOWN},
    syntax::{Body, Declare, Do, Function, Node, Pattern, Statement},
    tokens,
    value::Value,
};

mod patterns;
mod statements;
mod values;

/// The code of a `finally` is there once for each way out, so nested ones
/// could grow without an end.
const MOST_OPS: usize = 200_000;
/// Functions with more variables than this are not read.
const MOST_SLOTS: u32 = 10_000;
const LONGEST_WORDS: usize = 40;

type Done = Result<(), Problem>;

/// What a part of a program uses from outside of itself.
pub struct Used {
    pub module: Rc<Module>,
    /// For each statement of the program, or for everything.
    pub names: Vec<Vec<Rc<str>>>,
    /// What a program declares, and whether it is a constant.
    pub defined: BTreeMap<Rc<str>, bool>,
}

/// A program: what it declares outside of functions can be seen everywhere.
pub fn program(source: &str, statements: &[Statement], is_hidden: bool) -> Result<Used, Problem> {
    let mut compiler = Compiler::new(source);
    let mut defined = BTreeMap::new();
    let mut result = Ok(());
    declared(statements, true, &mut |at, name, kind| {
        let is_constant = !matches!(kind, Some(Declare::Let | Declare::Var));
        let before = defined.insert(Rc::clone(name), is_constant);
        if before.is_some() && kind != Some(Declare::Var) && result.is_ok() {
            result = Err(tokens::problem(source, at, twice(name)));
        }
        if !is_hidden && built_in::global(name).is_some() && result.is_ok() {
            result = Err(tokens::problem(source, at, of_language(name)));
        }
    });
    result?;
    compiler.defined = defined;
    compiler.is_program = true;
    compiler.makings.push(Making::new("".into()));
    let mut names = alloc::vec![Vec::new(); statements.len()];
    for (statement, names) in statements.iter().zip(&mut names) {
        if let Do::Function(function) = &statement.what {
            compiler.function(function, None, statement.at)?;
            compiler.assign_name(statement.at, &function.name, true)?;
            *names = mem::take(&mut compiler.used);
        }
    }
    for (statement, names) in statements.iter().zip(&mut names) {
        if !matches!(statement.what, Do::Function(_)) {
            compiler.statement(statement)?;
            *names = mem::take(&mut compiler.used);
        }
    }
    let end = source.len();
    compiler.emit(end, Op::Undefined)?;
    compiler.emit(end, Op::Return)?;
    Ok(compiler.done(names, is_hidden))
}

pub fn value(source: &str, node: &Node, locals: &[&str]) -> Result<Used, Problem> {
    let mut compiler = Compiler::with_locals(source, locals);
    compiler.value(node)?;
    compiler.emit(node.at, Op::Return)?;
    Ok(compiler.done_with_locals())
}

pub fn statements(source: &str, all: &[Statement], locals: &[&str]) -> Result<Used, Problem> {
    let mut compiler = Compiler::with_locals(source, locals);
    compiler.block(all)?;
    let end = source.len();
    compiler.emit(end, Op::Undefined)?;
    compiler.emit(end, Op::Return)?;
    Ok(compiler.done_with_locals())
}

/// Writes one more local to a place.
pub fn set(source: &str, place: &Pattern, locals: &[&str]) -> Result<Used, Problem> {
    let mut all = locals.to_vec();
    // No program can use a name with a space.
    all.push("the value");
    let mut compiler = Compiler::with_locals(source, &all);
    let slot = locals.len() as u32;
    compiler.write(place, false, &mut |compiler| {
        compiler.emit(place.at(), Op::Get(slot))
    })?;
    compiler.emit(place.at(), Op::Undefined)?;
    compiler.emit(place.at(), Op::Return)?;
    Ok(compiler.done_with_locals())
}

struct Compiler<'a> {
    source: &'a str,
    /// Where each line begins.
    lines: Vec<usize>,
    constants: Vec<Constant>,
    texts: BTreeMap<Rc<str>, u32>,
    codes: Vec<Option<Code>>,
    globals: Vec<Global>,
    /// What the program declares, and whether it is a constant.
    defined: BTreeMap<Rc<str>, bool>,
    is_program: bool,
    used: Vec<Rc<str>>,
    /// The functions that are compiled right now, the inner one last.
    makings: Vec<Making>,
    /// The names of the statement that comes next.
    labels: Vec<Rc<str>>,
    count: usize,
}

/// A function that is not complete yet.
struct Making {
    name: Rc<str>,
    ops: Vec<Op>,
    lines: Vec<u32>,
    about: Vec<(u32, Rc<str>)>,
    scopes: Vec<Vec<Local>>,
    /// For each slot whether a closure uses it.
    slots: Vec<bool>,
    captures: Vec<(Rc<str>, Capture, bool)>,
    blocks: Vec<Block>,
}

struct Local {
    name: Rc<str>,
    slot: u32,
    is_constant: bool,
}

/// Something that `break`, `continue` or `return` has to leave.
enum Block {
    Loop {
        labels: Vec<Rc<str>>,
        /// A `switch` or a block only knows `break`.
        can_continue: bool,
        /// Whether `break` without a label means this one.
        is_plain: bool,
        breaks: Vec<usize>,
        continues: Vec<usize>,
    },
    Try,
    /// With the number of scopes that it can see.
    Finally(Rc<[Statement]>, usize),
}

enum Place {
    Slot(u32),
    Outer(u32),
    Global,
}

impl Making {
    fn new(name: Rc<str>) -> Self {
        Making {
            name,
            ops: Vec::new(),
            lines: Vec::new(),
            about: Vec::new(),
            scopes: alloc::vec![Vec::new()],
            slots: Vec::new(),
            captures: Vec::new(),
            blocks: Vec::new(),
        }
    }

    fn find(&self, name: &str) -> Option<(u32, bool)> {
        let locals = self
            .scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev());
        let mut found = locals.filter(|local| &*local.name == name);
        found.next().map(|local| (local.slot, local.is_constant))
    }
}

impl<'a> Compiler<'a> {
    fn new(source: &'a str) -> Self {
        let ends = source.match_indices('\n').map(|(end, _)| end + 1);
        Compiler {
            source,
            lines: core::iter::once(0).chain(ends).collect(),
            constants: Vec::new(),
            texts: BTreeMap::new(),
            // The place of the lines outside of functions.
            codes: alloc::vec![None],
            globals: Vec::new(),
            defined: BTreeMap::new(),
            is_program: false,
            used: Vec::new(),
            makings: Vec::new(),
            labels: Vec::new(),
            count: 0,
        }
    }

    fn with_locals(source: &'a str, locals: &[&str]) -> Self {
        let mut compiler = Self::new(source);
        let mut making = Making::new("".into());
        for (index, name) in locals.iter().enumerate() {
            making.slots.push(false);
            making.scopes[0].push(Local {
                name: (*name).into(),
                slot: index as u32,
                is_constant: false,
            });
            making.ops.push(Op::Renew(index as u32));
            making.lines.push(1);
        }
        compiler.makings.push(making);
        compiler
    }

    fn done_with_locals(mut self) -> Used {
        let names = alloc::vec![mem::take(&mut self.used)];
        self.done(names, false)
    }

    fn done(mut self, names: Vec<Vec<Rc<str>>>, is_hidden: bool) -> Used {
        if let Some(main) = self.makings.pop() {
            let parameters = main.scopes[0].len() as u32;
            self.codes[0] = Some(finish(main, parameters, false));
        }
        let module = Module {
            constants: self.constants.into(),
            codes: self.codes.into_iter().flatten().collect(),
            globals: self.globals.into(),
            machine: Cell::new(0),
            is_hidden,
        };
        Used {
            module: Rc::new(module),
            names,
            defined: self.defined,
        }
    }

    fn making(&mut self) -> &mut Making {
        let last = self.makings.len() - 1;
        &mut self.makings[last]
    }

    fn problem(&self, at: usize, text: impl Into<String>) -> Problem {
        tokens::problem(self.source, at, text)
    }

    fn line(&self, at: usize) -> u32 {
        self.lines.partition_point(|start| *start <= at) as u32
    }

    fn emit(&mut self, at: usize, op: Op) -> Done {
        if self.count == MOST_OPS {
            return Err(self.problem(at, "This program is too long."));
        }
        self.count += 1;
        let line = self.line(at);
        let making = self.making();
        making.ops.push(op);
        making.lines.push(line);
        Ok(())
    }

    /// Notes how the author wrote what the next instruction works on, if this
    /// is short.
    fn about(&mut self, start: usize, end: usize) {
        let source = self.source;
        let words = source.get(start..end).unwrap_or_default().trim();
        if words.is_empty() || words.len() > LONGEST_WORDS || words.contains('\n') {
            return;
        }
        let making = self.making();
        making.about.push((making.ops.len() as u32, words.into()));
    }

    /// The place of the next instruction.
    fn here(&mut self) -> u32 {
        self.making().ops.len() as u32
    }

    /// Adds a jump whose target is not known yet.
    fn jump(&mut self, at: usize, op: Op) -> Result<usize, Problem> {
        self.emit(at, op)?;
        Ok(self.making().ops.len() - 1)
    }

    /// Lets a jump end here.
    fn land(&mut self, jump: usize) {
        let here = self.here();
        if let Some(target) = self.making().ops[jump].target() {
            *target = here;
        }
    }

    fn text(&mut self, text: &str) -> u32 {
        if let Some(place) = self.texts.get(text) {
            return *place;
        }
        let place = self.constant(Value::new_text(text));
        self.constants[place as usize].methods = built_in::methods(text);
        self.texts.insert(text.into(), place);
        place
    }

    fn constant(&mut self, value: Value) -> u32 {
        self.constants.push(Constant {
            value,
            methods: None,
        });
        self.constants.len() as u32 - 1
    }

    fn global(&mut self, name: &Rc<str>) -> u32 {
        if !self.used.contains(name) {
            self.used.push(Rc::clone(name));
        }
        let known = self.globals.iter().position(|global| global.name == *name);
        known.unwrap_or_else(|| {
            self.globals.push(Global {
                name: Rc::clone(name),
                place: Cell::new(UNKNOWN),
            });
            self.globals.len() - 1
        }) as u32
    }

    /// Whether only the language knows this name here.
    fn is_built_in(&self, name: &str) -> bool {
        !self.defined.contains_key(name)
            && self
                .makings
                .iter()
                .all(|making| making.find(name).is_none())
    }

    fn find(&mut self, name: &Rc<str>) -> (Place, bool) {
        let inner = self.makings.len() - 1;
        let found = self
            .makings
            .iter()
            .enumerate()
            .rev()
            .find_map(|(level, making)| Some((level, making.find(name)?)));
        let Some((level, (slot, is_constant))) = found else {
            let is_constant = self.defined.get(name).copied().unwrap_or(false);
            return (Place::Global, is_constant);
        };
        if level == inner {
            return (Place::Slot(slot), is_constant);
        }
        self.makings[level].slots[slot as usize] = true;
        let mut capture = Capture::Slot(slot);
        // An inner scope can hide a name, so the place counts as well.
        for making in &mut self.makings[level + 1..] {
            let known = making
                .captures
                .iter()
                .position(|(known, from, _)| known == name && *from == capture);
            let index = known.unwrap_or_else(|| {
                making
                    .captures
                    .push((Rc::clone(name), capture, is_constant));
                making.captures.len() - 1
            });
            capture = Capture::Outer(index as u32);
        }
        match capture {
            Capture::Outer(index) => (Place::Outer(index), is_constant),
            Capture::Slot(slot) => (Place::Slot(slot), is_constant),
        }
    }

    fn read_name(&mut self, at: usize, name: &Rc<str>) -> Done {
        if self.is_built_in(name)
            && let Some(value) = built_in::global(name)
        {
            let place = self.constant(value);
            return self.emit(at, Op::Constant(place));
        }
        let op = match self.find(name).0 {
            Place::Slot(slot) => Op::Get(slot),
            Place::Outer(index) => Op::GetOuter(index),
            Place::Global => Op::GetGlobal(self.global(name)),
        };
        self.emit(at, op)
    }

    /// Takes the value from the stack. `is_first` gives a constant its value.
    fn assign_name(&mut self, at: usize, name: &Rc<str>, is_first: bool) -> Done {
        let (place, is_constant) = self.find(name);
        if is_constant && !is_first {
            return Err(self.problem(
                at,
                format!("{name} cannot be changed. Declare it with let to change it."),
            ));
        }
        let op = match place {
            Place::Slot(slot) => Op::Set(slot),
            Place::Outer(index) => Op::SetOuter(index),
            Place::Global => {
                if self.is_built_in(name) && built_in::global(name).is_some() {
                    return Err(self.problem(at, of_language(name)));
                }
                let index = self.global(name);
                if is_first {
                    Op::FirstGlobal(index)
                } else {
                    Op::SetGlobal(index)
                }
            }
        };
        self.emit(at, op)
    }

    /// A slot that no program can see.
    fn hidden_slot(&mut self, at: usize) -> Result<u32, Problem> {
        let count = self.making().slots.len() as u32;
        if count == MOST_SLOTS {
            return Err(self.problem(at, "This function has too many variables."));
        }
        self.making().slots.push(false);
        Ok(count)
    }

    fn declare(&mut self, at: usize, name: &Rc<str>, kind: Option<Declare>) -> Done {
        let making = self.making();
        let scope = &making.scopes[making.scopes.len() - 1];
        let is_known = scope.iter().any(|local| local.name == *name);
        if is_known {
            if matches!(kind, None | Some(Declare::Var)) {
                return Ok(());
            }
            return Err(self.problem(at, twice(name)));
        }
        let slot = self.hidden_slot(at)?;
        let local = Local {
            name: Rc::clone(name),
            slot,
            is_constant: kind == Some(Declare::Const),
        };
        if let Some(scope) = self.making().scopes.last_mut() {
            scope.push(local);
        }
        self.emit(at, Op::Fresh(slot))
    }

    /// Leaves a closure on the stack.
    fn function(&mut self, function: &Rc<Function>, name: Option<&str>, at: usize) -> Done {
        let name = match name {
            Some(name) if function.name.is_empty() => name.into(),
            _ => Rc::clone(&function.name),
        };
        let labels = mem::take(&mut self.labels);
        let index = self.codes.len();
        self.codes.push(None);
        if function.is_own_name {
            self.making().scopes.push(Vec::new());
            self.declare(at, &name, Some(Declare::Const))?;
        }
        self.makings.push(Making::new(name));
        self.parameters(function)?;
        match &function.body {
            Body::Value(node) => {
                self.value(node)?;
                self.emit(node.at, Op::Return)?;
            }
            Body::Statements(statements) => {
                let mut result = Ok(());
                hoisted(statements, &mut |at, name| {
                    if result.is_ok() {
                        result = self.declare(at, name, Some(Declare::Var));
                    }
                });
                result?;
                self.statements(statements)?;
                let end = statements.last().map_or(function.at, |last| last.end);
                self.emit(end, Op::Undefined)?;
                self.emit(end, Op::Return)?;
            }
        }
        if let Some(making) = self.makings.pop() {
            let count = function.parameters.len() + usize::from(function.rest.is_some());
            let code = finish(making, count as u32, function.rest.is_some());
            self.codes[index] = Some(code);
        }
        self.labels = labels;
        self.emit(at, Op::Closure(index as u32))?;
        if function.is_own_name {
            let name = Rc::clone(&function.name);
            self.emit(at, Op::Double)?;
            self.assign_name(at, &name, true)?;
            self.making().scopes.pop();
        }
        Ok(())
    }

    fn parameters(&mut self, function: &Function) -> Done {
        let patterns = function
            .parameters
            .iter()
            .map(|(pattern, default)| (pattern, default.as_ref()))
            .chain(function.rest.iter().map(|rest| (rest, None)));
        let patterns: Vec<_> = patterns.collect();
        // The arguments are in the first slots.
        for (pattern, _) in &patterns {
            let at = pattern.at();
            match pattern {
                Pattern::Name(_, name) => {
                    self.declare(at, name, Some(Declare::Let))?;
                    if let Some(last) = self.making().ops.last_mut()
                        && let Op::Fresh(slot) = *last
                    {
                        *last = Op::Renew(slot);
                    }
                }
                _ => {
                    self.hidden_slot(at)?;
                }
            }
        }
        for (pattern, _) in &patterns {
            if !matches!(pattern, Pattern::Name(..)) {
                self.declare_pattern(pattern, Declare::Let)?;
            }
        }
        for (slot, (pattern, default)) in patterns.into_iter().enumerate() {
            let slot = slot as u32;
            if matches!(pattern, Pattern::Name(..)) && default.is_none() {
                continue;
            }
            self.write(pattern, true, &mut |compiler| {
                compiler.emit(pattern.at(), Op::Get(slot))?;
                compiler.or_default(default)
            })?;
        }
        Ok(())
    }
}

fn twice(name: &str) -> String {
    format!("{name} is already declared here. Take another name.")
}

fn of_language(name: &str) -> String {
    format!("{name} belongs to the language. Take another name.")
}

/// Removes what only closures would have needed, and lets the jumps lead to
/// the new places.
fn finish(making: Making, parameters: u32, has_rest: bool) -> Code {
    let slots = making.slots;
    let is_needed = |op: &Op| match op {
        Op::Fresh(slot) | Op::Renew(slot) => slots[*slot as usize],
        _ => true,
    };
    let mut places = Vec::with_capacity(making.ops.len() + 1);
    let mut count = 0;
    for op in &making.ops {
        places.push(count);
        count += u32::from(is_needed(op));
    }
    places.push(count);
    let mut ops = Vec::with_capacity(count as usize);
    let mut lines = Vec::with_capacity(count as usize);
    for (mut op, line) in making.ops.into_iter().zip(making.lines) {
        if !is_needed(&op) {
            continue;
        }
        if let Some(target) = op.target() {
            *target = places[*target as usize];
        }
        ops.push(op);
        lines.push(line);
    }
    let about = making.about.into_iter();
    Code {
        name: making.name,
        ops: ops.into(),
        lines: lines.into(),
        about: about
            .map(|(place, words)| (places[place as usize], words))
            .collect(),
        parameters,
        has_rest,
        slots: slots.len() as u32,
        captures: making
            .captures
            .into_iter()
            .map(|(_, capture, _)| capture)
            .collect(),
    }
}

/// Takes the place, the name and how it is declared, nothing for a function.
type Found<'a> = dyn FnMut(usize, &Rc<str>, Option<Declare>) + 'a;

/// Everything that statements declare for the block they are in. With
/// `with_var` also what `var` declares in blocks inside.
pub fn declared(statements: &[Statement], with_var: bool, found: &mut Found) {
    for statement in statements {
        match &statement.what {
            Do::Function(function) => found(statement.at, &function.name, None),
            Do::Declare(kind @ (Declare::Let | Declare::Const), items) => {
                for (pattern, _) in items {
                    pattern.names(&mut |at, name| found(at, name, Some(*kind)));
                }
            }
            _ => {}
        }
    }
    if with_var {
        hoisted(statements, &mut |at, name| {
            found(at, name, Some(Declare::Var))
        });
    }
}

/// Everything that `var` declares, also inside of blocks.
fn hoisted(statements: &[Statement], found: &mut dyn FnMut(usize, &Rc<str>)) {
    for statement in statements {
        hoisted_in(statement, found);
    }
}

fn hoisted_in(statement: &Statement, found: &mut dyn FnMut(usize, &Rc<str>)) {
    match &statement.what {
        Do::Declare(Declare::Var, items) => {
            for (pattern, _) in items {
                pattern.names(found);
            }
        }
        Do::If {
            branches,
            otherwise,
        } => {
            for (_, statement) in branches {
                hoisted_in(statement, found);
            }
            if let Some(otherwise) = otherwise {
                hoisted_in(otherwise, found);
            }
        }
        Do::For { first, body, .. } => {
            if let Some(first) = first {
                hoisted_in(first, found);
            }
            hoisted_in(body, found);
        }
        Do::Each {
            declare,
            pattern,
            body,
            ..
        } => {
            if *declare == Some(Declare::Var) {
                pattern.names(found);
            }
            hoisted_in(body, found);
        }
        Do::While(_, body) | Do::Repeat(body, _) | Do::Labeled(_, body) => {
            hoisted_in(body, found);
        }
        Do::Switch { cases, .. } => {
            for (_, statements) in cases {
                hoisted(statements, found);
            }
        }
        Do::Try {
            body,
            catch,
            finally,
        } => {
            hoisted(body, found);
            if let Some((_, statements)) = catch {
                hoisted(statements, found);
            }
            if let Some(statements) = finally {
                hoisted(statements, found);
            }
        }
        Do::Block(statements) => hoisted(statements, found),
        _ => {}
    }
}
