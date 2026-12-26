//! Compiles statements. Between two of them the stack of a function is empty.

use alloc::{format, rc::Rc, vec::Vec};

use super::{Block, Compiler, Done, declared};
use crate::{
    Problem,
    code::Op,
    syntax::{Binary, Declare, Do, Node, Pattern, Statement, What},
};

impl Compiler<'_> {
    /// Statements with names of their own.
    pub(super) fn block(&mut self, statements: &[Statement]) -> Done {
        self.making().scopes.push(Vec::new());
        self.statements(statements)?;
        self.making().scopes.pop();
        Ok(())
    }

    pub(super) fn statements(&mut self, statements: &[Statement]) -> Done {
        self.declare_all(statements)?;
        for statement in statements {
            self.statement(statement)?;
        }
        Ok(())
    }

    /// Names can be used before their line, functions also called.
    fn declare_all(&mut self, statements: &[Statement]) -> Done {
        let mut result = Ok(());
        declared(statements, false, &mut |at, name, kind| {
            if result.is_ok() {
                result = self.declare(at, name, kind);
            }
        });
        result?;
        for statement in statements {
            if let Do::Function(function) = &statement.what {
                self.function(function, None, statement.at)?;
                self.assign_name(statement.at, &function.name, true)?;
            }
        }
        Ok(())
    }

    pub(super) fn statement(&mut self, statement: &Statement) -> Done {
        let at = statement.at;
        match &statement.what {
            Do::Nothing | Do::Function(_) => Ok(()),
            Do::Value(node) => self.run(node),
            Do::Declare(kind, items) => {
                for (pattern, value) in items {
                    if value.is_none() && *kind == Declare::Var {
                        continue;
                    }
                    self.write(pattern, true, &mut |compiler| match (value, pattern) {
                        (Some(value), Pattern::Name(_, name)) => compiler.named_value(value, name),
                        (Some(value), _) => compiler.value(value),
                        (None, _) => compiler.emit(at, Op::Undefined),
                    })?;
                }
                Ok(())
            }
            Do::Return(value) => {
                if self.is_program && self.makings.len() == 1 {
                    return Err(self.problem(at, "return is only there inside of functions."));
                }
                match value {
                    Some(value) => self.value(value)?,
                    None => self.emit(at, Op::Undefined)?,
                }
                self.leave(at, 0)?;
                self.emit(at, Op::Return)
            }
            Do::If {
                branches,
                otherwise,
            } => {
                let mut ends = Vec::new();
                for (index, (check, body)) in branches.iter().enumerate() {
                    let mut skips = Vec::new();
                    self.unless(check, &mut skips)?;
                    self.alone(body)?;
                    if index + 1 < branches.len() || otherwise.is_some() {
                        ends.push(self.jump(body.end, Op::Jump(0))?);
                    }
                    self.land_all(skips);
                }
                if let Some(otherwise) = otherwise {
                    self.alone(otherwise)?;
                }
                self.land_all(ends);
                Ok(())
            }
            Do::Labeled(name, body) => {
                let is_loop = matches!(
                    body.what,
                    Do::For { .. }
                        | Do::Each { .. }
                        | Do::While(..)
                        | Do::Repeat(..)
                        | Do::Labeled(..)
                );
                self.labels.push(Rc::clone(name));
                if is_loop {
                    return self.statement(body);
                }
                self.enter(false, false);
                self.alone(body)?;
                self.end_loop();
                Ok(())
            }
            Do::While(check, body) => {
                let start = self.here();
                self.enter(true, true);
                let mut ends = Vec::new();
                self.unless(check, &mut ends)?;
                self.alone(body)?;
                self.land_continues();
                self.emit(body.end, Op::Jump(start))?;
                self.land_all(ends);
                self.end_loop();
                Ok(())
            }
            Do::Repeat(body, check) => {
                let start = self.here();
                self.enter(true, true);
                self.alone(body)?;
                self.land_continues();
                let mut ends = Vec::new();
                self.unless(check, &mut ends)?;
                self.emit(check.at, Op::Jump(start))?;
                self.land_all(ends);
                self.end_loop();
                Ok(())
            }
            Do::For {
                first,
                check,
                step,
                body,
            } => self.count_loop(at, first.as_deref(), check.as_ref(), step.as_ref(), body),
            Do::Each {
                declare,
                pattern,
                names,
                what,
                body,
            } => self.each(at, *declare, pattern, *names, what, body),
            Do::Switch { value, cases } => self.switch(at, value, cases),
            Do::Try {
                body,
                catch,
                finally,
            } => self.attempt(at, body, catch.as_ref(), finally.as_ref()),
            Do::Throw(value) => {
                self.value(value)?;
                self.emit(at, Op::Throw)
            }
            Do::Break(label) => self.exit(at, label.as_ref(), true),
            Do::Continue(label) => self.exit(at, label.as_ref(), false),
            Do::Block(statements) => self.block(statements),
        }
    }

    /// The body of a loop or a branch.
    fn alone(&mut self, statement: &Statement) -> Done {
        match &statement.what {
            Do::Block(statements) => self.block(statements),
            _ => self.block(core::slice::from_ref(statement)),
        }
    }

    pub(super) fn land_all(&mut self, jumps: Vec<usize>) {
        for jump in jumps {
            self.land(jump);
        }
    }

    fn enter(&mut self, can_continue: bool, is_plain: bool) {
        let labels = core::mem::take(&mut self.labels);
        self.making().blocks.push(Block::Loop {
            labels,
            can_continue,
            is_plain,
            breaks: Vec::new(),
            continues: Vec::new(),
        });
    }

    fn land_continues(&mut self) {
        if let Some(Block::Loop { continues, .. }) = self.making().blocks.last_mut() {
            let jumps = core::mem::take(continues);
            self.land_all(jumps);
        }
    }

    fn end_loop(&mut self) {
        if let Some(Block::Loop { breaks, .. }) = self.making().blocks.pop() {
            self.land_all(breaks);
        }
    }

    /// `break` or `continue`
    fn exit(&mut self, at: usize, label: Option<&Rc<str>>, is_break: bool) -> Done {
        let is_wanted = |block: &Block| match block {
            Block::Loop {
                labels,
                can_continue,
                is_plain,
                ..
            } => {
                let is_right = match label {
                    Some(label) => labels.contains(label),
                    None => *is_plain,
                };
                is_right && (is_break || *can_continue)
            }
            _ => false,
        };
        let Some(index) = self.making().blocks.iter().rposition(is_wanted) else {
            let word = if is_break { "break" } else { "continue" };
            return Err(self.problem(at, format!("There is no loop that {word} belongs to.")));
        };
        self.leave(at, index + 1)?;
        let jump = self.jump(at, Op::Jump(0))?;
        if let Block::Loop {
            breaks, continues, ..
        } = &mut self.making().blocks[index]
        {
            if is_break {
                breaks.push(jump);
            } else {
                continues.push(jump);
            }
        }
        Ok(())
    }

    /// Leaves all blocks above the first `count` ones.
    fn leave(&mut self, at: usize, count: usize) -> Done {
        let mut left = Vec::new();
        while self.making().blocks.len() > count {
            let Some(block) = self.making().blocks.pop() else {
                break;
            };
            match &block {
                Block::Loop { .. } => {}
                Block::Try => self.emit(at, Op::EndTry)?,
                Block::Finally(statements, scopes) => {
                    self.emit(at, Op::EndTry)?;
                    let inner = self.making().scopes.split_off(*scopes);
                    self.block(statements)?;
                    self.making().scopes.extend(inner);
                }
            }
            left.push(block);
        }
        self.making().blocks.extend(left.into_iter().rev());
        Ok(())
    }

    fn count_loop(
        &mut self,
        at: usize,
        first: Option<&Statement>,
        check: Option<&Node>,
        step: Option<&Node>,
        body: &Statement,
    ) -> Done {
        self.making().scopes.push(Vec::new());
        if let Some(first) = first {
            self.declare_all(core::slice::from_ref(first))?;
            self.statement(first)?;
        }
        let start = self.here();
        self.enter(true, true);
        let mut ends = Vec::new();
        if let Some(check) = check {
            self.unless(check, &mut ends)?;
        }
        self.alone(body)?;
        self.land_continues();
        // Closures of each turn keep their own variables.
        let locals = self.making().scopes.last().map(|scope| {
            let slots = scope.iter().map(|local| local.slot);
            slots.collect::<Vec<_>>()
        });
        for slot in locals.into_iter().flatten() {
            self.emit(at, Op::Renew(slot))?;
        }
        if let Some(step) = step {
            self.run(step)?;
        }
        self.emit(at, Op::Jump(start))?;
        self.land_all(ends);
        self.end_loop();
        self.making().scopes.pop();
        Ok(())
    }

    fn each(
        &mut self,
        at: usize,
        declare: Option<Declare>,
        pattern: &Pattern,
        names: bool,
        what: &Node,
        body: &Statement,
    ) -> Done {
        self.value(what)?;
        let slot = self.hidden_slot(at)?;
        self.hidden_slot(at)?;
        if let What::Name(name) = &what.what {
            self.about(what.at, what.at + name.len());
        }
        self.emit(what.at, Op::Each { names, slot })?;
        let start = self.here();
        self.enter(true, true);
        let next = Op::Next {
            slot: slot as u16,
            to: 0,
        };
        let end = self.jump(at, next)?;
        self.making().scopes.push(Vec::new());
        if let Some(kind) = declare
            && kind != Declare::Var
        {
            self.declare_pattern(pattern, kind)?;
        }
        if let Pattern::Name(name_at, name) = pattern {
            self.assign_name(*name_at, name, declare.is_some())?;
        } else {
            let value = self.hidden_slot(at)?;
            self.emit(at, Op::Set(value))?;
            self.write(pattern, declare.is_some(), &mut |compiler| {
                compiler.emit(at, Op::Get(value))
            })?;
        }
        self.alone(body)?;
        self.making().scopes.pop();
        self.land_continues();
        self.emit(at, Op::Jump(start))?;
        self.land(end);
        self.end_loop();
        Ok(())
    }

    fn switch(
        &mut self,
        at: usize,
        value: &Node,
        cases: &[(Option<Node>, Vec<Statement>)],
    ) -> Done {
        self.value(value)?;
        let slot = self.hidden_slot(at)?;
        self.emit(at, Op::Set(slot))?;
        self.enter(false, true);
        self.making().scopes.push(Vec::new());
        for (_, statements) in cases {
            self.declare_all(statements)?;
        }
        let mut starts = Vec::new();
        for (check, _) in cases {
            let Some(check) = check else {
                continue;
            };
            self.emit(check.at, Op::Get(slot))?;
            self.value(check)?;
            self.emit(check.at, Op::Binary(Binary::Same))?;
            starts.push(self.jump(check.at, Op::JumpIf(0))?);
        }
        let otherwise = self.jump(at, Op::Jump(0))?;
        let mut starts = starts.into_iter();
        let mut has_default = false;
        for (check, statements) in cases {
            if check.is_none() {
                self.land(otherwise);
                has_default = true;
            } else if let Some(start) = starts.next() {
                self.land(start);
            }
            for statement in statements {
                self.statement(statement)?;
            }
        }
        if !has_default {
            self.land(otherwise);
        }
        self.making().scopes.pop();
        self.end_loop();
        Ok(())
    }

    fn attempt(
        &mut self,
        at: usize,
        body: &[Statement],
        catch: Option<&(Option<Pattern>, Vec<Statement>)>,
        finally: Option<&Rc<[Statement]>>,
    ) -> Done {
        let guard = match finally {
            Some(statements) => {
                let scopes = self.making().scopes.len();
                let block = Block::Finally(Rc::clone(statements), scopes);
                let guard = self.jump(at, Op::Try(0))?;
                self.making().blocks.push(block);
                Some((guard, statements))
            }
            None => None,
        };
        if let Some((pattern, statements)) = catch {
            let guard = self.jump(at, Op::Try(0))?;
            self.making().blocks.push(Block::Try);
            self.block(body)?;
            self.making().blocks.pop();
            self.emit(at, Op::EndTry)?;
            let end = self.jump(at, Op::Jump(0))?;
            self.land(guard);
            self.catch(at, pattern.as_ref(), statements)?;
            self.land(end);
        } else {
            self.block(body)?;
        }
        if let Some((guard, statements)) = guard {
            self.making().blocks.pop();
            self.emit(at, Op::EndTry)?;
            self.block(statements)?;
            let end = self.jump(at, Op::Jump(0))?;
            self.land(guard);
            let error = self.hidden_slot(at)?;
            self.emit(at, Op::Set(error))?;
            self.block(statements)?;
            self.emit(at, Op::Get(error))?;
            self.emit(at, Op::ThrowAgain)?;
            self.land(end);
        }
        Ok(())
    }

    /// The error is on the stack.
    fn catch(
        &mut self,
        at: usize,
        pattern: Option<&Pattern>,
        statements: &[Statement],
    ) -> Result<(), Problem> {
        let error = self.hidden_slot(at)?;
        self.emit(at, Op::Set(error))?;
        self.making().scopes.push(Vec::new());
        if let Some(pattern) = pattern {
            self.declare_pattern(pattern, Declare::Let)?;
            self.write(pattern, true, &mut |compiler| {
                compiler.emit(at, Op::Get(error))
            })?;
        }
        self.block(statements)?;
        self.making().scopes.pop();
        Ok(())
    }
}
