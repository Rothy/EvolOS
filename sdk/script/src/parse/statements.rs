//! Reads statements.

use alloc::{boxed::Box, format, rc::Rc, string::ToString, vec::Vec};

use super::{Parser, Read, is_word};
use crate::{
    syntax::{Body, Declare, Do, Function, Node, Pattern, Statement},
    tokens::Kind,
};

impl Parser<'_> {
    pub(super) fn statement(&mut self) -> Read<Statement> {
        self.deeper(|parser| {
            let at = parser.token().start;
            let what = parser.what_to_do()?;
            let end = parser.end();
            Ok(Statement { at, end, what })
        })
    }

    #[inline(never)]
    fn what_to_do(&mut self) -> Read<Do> {
        if self.is_sign("{") {
            return self.block().map(Do::Block);
        }
        if self.skip(";") {
            return Ok(Do::Nothing);
        }
        if self.kind() != &Kind::Name {
            return self.value_line();
        }
        let next = self.ahead(1);
        match self.written(self.token()) {
            "const" => self.declare(Declare::Const),
            "let" => self.declare(Declare::Let),
            "var" => self.declare(Declare::Var),
            "function" if next.kind != Kind::Sign("*") => {
                self.step();
                self.function_line().map(Do::Function)
            }
            "function" => Err(self.problem("Generators are not there. Fill a list and return it.")),
            "return" => {
                self.step();
                let has_value =
                    !self.token().begins_line && !self.is_sign(";") && !self.is_sign("}");
                let value = if has_value && self.kind() != &Kind::End {
                    Some(self.value()?)
                } else {
                    None
                };
                self.end_line()?;
                Ok(Do::Return(value))
            }
            "if" => self.choice(),
            "for" => self.repeat(),
            "while" => {
                self.step();
                let check = self.condition()?;
                Ok(Do::While(check, Box::new(self.statement()?)))
            }
            "do" => {
                self.step();
                let body = self.statement()?;
                if !self.skip_word("while") {
                    return Err(self.unexpected("while"));
                }
                let check = self.condition()?;
                self.skip(";");
                Ok(Do::Repeat(Box::new(body), check))
            }
            "switch" => self.switch(),
            "try" => self.attempt(),
            "throw" => {
                self.step();
                let value = self.value()?;
                self.end_line()?;
                Ok(Do::Throw(value))
            }
            word @ ("break" | "continue") => {
                self.step();
                let has_name = self.kind() == &Kind::Name && !self.token().begins_line;
                let name = if has_name { Some(self.name()?) } else { None };
                self.end_line()?;
                Ok(match word {
                    "break" => Do::Break(name),
                    _ => Do::Continue(name),
                })
            }
            "export" => {
                self.step();
                self.skip_word("default");
                self.what_to_do()
            }
            "class" => {
                Err(self
                    .problem("Classes are not there. Use objects, and functions that take them."))
            }
            "import" => Err(self.problem("import is not there. Everything is in one program.")),
            "async" if is_word(self.source, next, "function") => {
                Err(self.problem("async is not there. Use a plain function."))
            }
            "with" | "debugger" => {
                let word = self.written(self.token()).to_string();
                Err(self.problem(format!("{word} is not there.")))
            }
            _ if next.kind == Kind::Sign(":") => {
                let name = self.name()?;
                self.step();
                Ok(Do::Labeled(name, Box::new(self.statement()?)))
            }
            _ => self.value_line(),
        }
    }

    #[inline(never)]
    fn value_line(&mut self) -> Read<Do> {
        let value = self.value()?;
        self.end_line()?;
        Ok(Do::Value(value))
    }

    /// A semicolon, or something that makes one unnecessary.
    fn end_line(&mut self) -> Read<()> {
        let is_end = self.skip(";")
            || self.is_sign("}")
            || self.kind() == &Kind::End
            || self.token().begins_line;
        if is_end {
            return Ok(());
        }
        Err(self.unexpected("; or a new line"))
    }

    pub(super) fn block(&mut self) -> Read<Vec<Statement>> {
        self.expect("{")?;
        let mut statements = Vec::new();
        while !self.skip("}") {
            if self.kind() == &Kind::End {
                return Err(self.unexpected("}"));
            }
            statements.push(self.statement()?);
        }
        Ok(statements)
    }

    fn condition(&mut self) -> Read<Node> {
        self.expect("(")?;
        let value = self.value()?;
        self.expect(")")?;
        Ok(value)
    }

    fn declare(&mut self, kind: Declare) -> Read<Do> {
        let declared = self.declarations(kind)?;
        self.end_line()?;
        Ok(declared)
    }

    #[inline(never)]
    fn declarations(&mut self, kind: Declare) -> Read<Do> {
        self.step();
        let mut items = Vec::new();
        loop {
            let pattern = self.pattern()?;
            let value = if self.skip("=") {
                Some(self.one_value()?)
            } else {
                None
            };
            // The head of a loop has its value behind "of".
            let is_loop = self.is_word("of") || self.is_word("in");
            let needs_value = kind == Declare::Const || !matches!(pattern, Pattern::Name(..));
            if value.is_none() && needs_value && !is_loop {
                return Err(self.unexpected("= and a value"));
            }
            items.push((pattern, value));
            if !self.skip(",") {
                return Ok(Do::Declare(kind, items));
            }
        }
    }

    /// Everything after the word `function`.
    #[inline(never)]
    fn function_line(&mut self) -> Read<Rc<Function>> {
        let at = self.token().start;
        let name = self.name()?;
        self.function_rest(at, name, false)
    }

    /// The parameters and the body.
    pub(super) fn function_rest(
        &mut self,
        at: usize,
        name: Rc<str>,
        is_own_name: bool,
    ) -> Read<Rc<Function>> {
        self.expect("(")?;
        let (parameters, rest) = self.parameters()?;
        let before = core::mem::take(&mut self.without_in);
        let body = self.block()?;
        self.without_in = before;
        Ok(Rc::new(Function {
            at,
            name,
            is_own_name,
            parameters,
            rest,
            body: Body::Statements(body),
        }))
    }

    #[inline(never)]
    fn choice(&mut self) -> Read<Do> {
        let mut branches = Vec::new();
        let mut otherwise = None;
        while self.skip_word("if") {
            let check = self.condition()?;
            branches.push((check, self.statement()?));
            if !self.skip_word("else") {
                break;
            }
            if !self.is_word("if") {
                otherwise = Some(Box::new(self.statement()?));
                break;
            }
        }
        Ok(Do::If {
            branches,
            otherwise,
        })
    }

    #[inline(never)]
    fn repeat(&mut self) -> Read<Do> {
        self.step();
        if self.is_word("await") {
            return Err(self.problem("await is not there. Use a plain for."));
        }
        self.expect("(")?;
        let at = self.token().start;
        self.without_in = true;
        let first = self.loop_head();
        self.without_in = false;
        let first = first?;
        let names = self.is_word("in");
        if names || self.is_word("of") {
            self.step();
            return self.each(first, names);
        }
        let end = self.end();
        let first = first.map(|what| Box::new(Statement { at, end, what }));
        self.expect(";")?;
        let check = if self.is_sign(";") {
            None
        } else {
            Some(self.value()?)
        };
        self.expect(";")?;
        let step = if self.is_sign(")") {
            None
        } else {
            Some(self.value()?)
        };
        self.expect(")")?;
        Ok(Do::For {
            first,
            check,
            step,
            body: Box::new(self.statement()?),
        })
    }

    #[inline(never)]
    fn loop_head(&mut self) -> Read<Option<Do>> {
        for (word, kind) in [
            ("let", Declare::Let),
            ("const", Declare::Const),
            ("var", Declare::Var),
        ] {
            if self.is_word(word) {
                return self.declarations(kind).map(Some);
            }
        }
        if self.is_sign(";") {
            return Ok(None);
        }
        self.value().map(|value| Some(Do::Value(value)))
    }

    /// Everything after `of` or `in`.
    #[inline(never)]
    fn each(&mut self, first: Option<Do>, names: bool) -> Read<Do> {
        let (declare, pattern) = match first {
            Some(Do::Declare(kind, mut items)) if items.len() == 1 && items[0].1.is_none() => {
                (Some(kind), items.remove(0).0)
            }
            Some(Do::Value(node)) => (None, self.places(node, true)?),
            _ => return Err(self.problem("Expected one name before of.")),
        };
        let what = self.value()?;
        self.expect(")")?;
        Ok(Do::Each {
            declare,
            pattern,
            names,
            what,
            body: Box::new(self.statement()?),
        })
    }

    #[inline(never)]
    fn switch(&mut self) -> Read<Do> {
        self.step();
        let value = self.condition()?;
        self.expect("{")?;
        let mut cases: Vec<(Option<Node>, Vec<Statement>)> = Vec::new();
        while !self.skip("}") {
            if self.skip_word("case") {
                let value = self.value()?;
                cases.push((Some(value), Vec::new()));
            } else if self.skip_word("default") {
                if cases.iter().any(|(value, _)| value.is_none()) {
                    return Err(self.problem("There can only be one default."));
                }
                cases.push((None, Vec::new()));
            } else {
                return Err(self.unexpected("case, default or }"));
            }
            self.expect(":")?;
            while !self.is_word("case") && !self.is_word("default") && !self.is_sign("}") {
                let statement = self.statement()?;
                if let Some((_, statements)) = cases.last_mut() {
                    statements.push(statement);
                }
            }
        }
        Ok(Do::Switch { value, cases })
    }

    #[inline(never)]
    fn attempt(&mut self) -> Read<Do> {
        self.step();
        let body = self.block()?;
        let catch = if self.skip_word("catch") {
            let pattern = if self.skip("(") {
                let pattern = self.pattern()?;
                self.expect(")")?;
                Some(pattern)
            } else {
                None
            };
            Some((pattern, self.block()?))
        } else {
            None
        };
        let finally = if self.skip_word("finally") {
            Some(self.block()?.into())
        } else {
            None
        };
        if catch.is_none() && finally.is_none() {
            return Err(self.unexpected("catch or finally"));
        }
        Ok(Do::Try {
            body,
            catch,
            finally,
        })
    }
}
