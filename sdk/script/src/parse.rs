//! Makes a tree out of a source text.

use alloc::{format, rc::Rc, string::String, vec::Vec};

use crate::{
    Problem,
    syntax::{Node, Statement},
    tokens::{self, Kind, Token},
};

mod patterns;
mod statements;
mod values;

/// How deep things can be nested. Reading is recursive, and the stack of a
/// cell is small. `inline(never)` in this folder saves stack as well.
const DEPTH: usize = 40;

pub type Read<T> = Result<T, Problem>;

pub fn statements(source: &str) -> Read<Vec<Statement>> {
    let mut parser = Parser::new(source)?;
    let mut statements = Vec::new();
    while parser.kind() != &Kind::End {
        statements.push(parser.statement()?);
    }
    Ok(statements)
}

pub fn value(source: &str) -> Read<Node> {
    let mut parser = Parser::new(source)?;
    if parser.kind() == &Kind::End {
        return Err(parser.problem("There is no calculation."));
    }
    let node = parser.value()?;
    parser.skip(";");
    if parser.kind() != &Kind::End {
        return Err(parser.unexpected("the end"));
    }
    Ok(node)
}

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    /// Whether `in` belongs to the head of a loop.
    without_in: bool,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Read<Self> {
        Ok(Parser {
            source,
            tokens: tokens::cut(source)?,
            at: 0,
            depth: 0,
            without_in: false,
        })
    }

    fn token(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn kind(&self) -> &Kind {
        &self.token().kind
    }

    /// A token further on, or the end.
    fn ahead(&self, count: usize) -> &Token {
        &self.tokens[(self.at + count).min(self.tokens.len() - 1)]
    }

    fn written(&self, token: &Token) -> &'a str {
        &self.source[token.start..token.end]
    }

    fn step(&mut self) {
        self.at = (self.at + 1).min(self.tokens.len() - 1);
    }

    /// Where the last token ended.
    fn end(&self) -> usize {
        match self.at {
            0 => 0,
            at => self.tokens[at - 1].end,
        }
    }

    fn is_sign(&self, sign: &str) -> bool {
        matches!(self.kind(), Kind::Sign(known) if *known == sign)
    }

    fn is_word(&self, word: &str) -> bool {
        is_word(self.source, self.token(), word)
    }

    fn skip(&mut self, sign: &str) -> bool {
        let is_next = self.is_sign(sign);
        if is_next {
            self.step();
        }
        is_next
    }

    fn skip_word(&mut self, word: &str) -> bool {
        let is_next = self.is_word(word);
        if is_next {
            self.step();
        }
        is_next
    }

    fn expect(&mut self, sign: &str) -> Read<()> {
        if self.skip(sign) {
            return Ok(());
        }
        Err(self.unexpected(sign))
    }

    /// A problem at the token that is next.
    fn problem(&self, text: impl Into<String>) -> Problem {
        self.problem_at(self.token().start, text)
    }

    fn problem_at(&self, at: usize, text: impl Into<String>) -> Problem {
        tokens::problem(self.source, at, text)
    }

    fn unexpected(&self, expected: &str) -> Problem {
        let token = self.token();
        if token.kind == Kind::End {
            return self.problem(format!("Expected {expected}, but the text ends here."));
        }
        let found: String = self.written(token).chars().take(30).collect();
        self.problem(format!("Expected {expected} before {found}."))
    }

    /// Reads something that can contain itself.
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        if self.depth == DEPTH {
            return Err(self.problem("This is nested too deeply. Split it into functions."));
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// A name that the program chose.
    fn name(&mut self) -> Read<Rc<str>> {
        let token = self.token();
        if token.kind != Kind::Name {
            return Err(self.unexpected("a name"));
        }
        let name = self.written(token);
        if is_reserved(name) {
            return Err(self.problem(format!("{name} cannot be a name. Take another one.")));
        }
        self.step();
        Ok(name.into())
    }
}

fn is_word(source: &str, token: &Token, word: &str) -> bool {
    token.kind == Kind::Name && &source[token.start..token.end] == word
}

fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "let"
            | "new"
            | "null"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "undefined"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "await"
    )
}
