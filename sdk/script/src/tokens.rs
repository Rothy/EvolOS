//! Cuts a program into its words, signs and texts.

use alloc::{format, rc::Rc, string::String, vec::Vec};

use crate::{Problem, number};

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// Whether it is the first in its line, which can end a statement.
    pub begins_line: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Also the words of the language.
    Name,
    Number(f64),
    Text(Rc<str>),
    /// A part of a template text. If it is not the last one, a calculation
    /// and another part follow.
    Piece {
        text: Rc<str>,
        is_last: bool,
    },
    Sign(&'static str),
    End,
}

/// Longer ones first, because the first that fits is taken.
const SIGNS: [&str; 57] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "<<", ">>", "**", "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%",
    "&", "|", "^", "!", "~", "?", ":", "=", ".",
];

/// Longer programs are not read.
const LONGEST: usize = 1 << 20;

/// The place of something in the text as people count it.
pub fn problem(source: &str, at: usize, text: impl Into<String>) -> Problem {
    let before = &source[..at];
    let start = before.rfind('\n').map_or(0, |end| end + 1);
    Problem {
        line: before.matches('\n').count() as u32 + 1,
        column: before[start..].chars().count() as u32 + 1,
        text: text.into(),
    }
}

pub fn cut(source: &str) -> Result<Vec<Token>, Problem> {
    if source.len() > LONGEST {
        return Err(problem(source, 0, "This program is too long."));
    }
    let mut cutter = Cutter {
        source,
        at: 0,
        line: 1,
        tokens: Vec::new(),
        open: Vec::new(),
    };
    while cutter.next()? {}
    Ok(cutter.tokens)
}

struct Cutter<'a> {
    source: &'a str,
    at: usize,
    line: u32,
    tokens: Vec<Token>,
    /// For each open brace whether it belongs to a template text.
    open: Vec<bool>,
}

impl Cutter<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn step(&mut self) -> Option<char> {
        let letter = self.peek()?;
        self.at += letter.len_utf8();
        if letter == '\n' {
            self.line += 1;
        }
        Some(letter)
    }

    fn problem(&self, at: usize, text: impl Into<String>) -> Problem {
        problem(self.source, at, text)
    }

    /// Whether there was another one.
    fn next(&mut self) -> Result<bool, Problem> {
        let before = self.line;
        self.space()?;
        let start = self.at;
        let kind = match self.peek() {
            None => Kind::End,
            Some(letter) if is_name_start(letter) => {
                while self.peek().is_some_and(is_name) {
                    self.step();
                }
                Kind::Name
            }
            Some('0'..='9') => self.number()?,
            Some('.') if self.rest()[1..].starts_with(|next: char| next.is_ascii_digit()) => {
                self.number()?
            }
            Some(quote @ ('"' | '\'')) => {
                self.step();
                self.text(start, quote)?
            }
            Some('`') => {
                self.step();
                self.piece(start)?
            }
            Some('}') if self.open.last() == Some(&true) => {
                self.open.pop();
                self.step();
                self.piece(start)?
            }
            Some(letter) => self.sign(letter)?,
        };
        let goes_on = kind != Kind::End;
        self.tokens.push(Token {
            kind,
            start,
            end: self.at,
            begins_line: self.line != before || self.tokens.is_empty(),
        });
        Ok(goes_on)
    }

    fn space(&mut self) -> Result<(), Problem> {
        loop {
            if self.rest().starts_with("//") {
                let end = self.rest().find('\n').unwrap_or(self.rest().len());
                self.at += end;
            } else if self.rest().starts_with("/*") {
                let start = self.at;
                self.at += 2;
                while !self.rest().starts_with("*/") {
                    if self.step().is_none() {
                        return Err(
                            self.problem(start, "The comment has no end. Close it with */.")
                        );
                    }
                }
                self.at += 2;
            } else if self
                .peek()
                .is_some_and(|letter| letter.is_whitespace() || letter == '\u{feff}')
            {
                self.step();
            } else {
                return Ok(());
            }
        }
    }

    fn number(&mut self) -> Result<Kind, Problem> {
        let start = self.at;
        let bytes = self.source.as_bytes();
        let base = match bytes.get(start + 1) {
            Some(letter) if bytes[start] == b'0' => number::base(*letter),
            _ => None,
        };
        let mut before = 0;
        while let Some(&byte) = bytes.get(self.at) {
            let is_sign =
                matches!(byte, b'+' | b'-') && base.is_none() && matches!(before, b'e' | b'E');
            if !is_sign && !byte.is_ascii_alphanumeric() && byte != b'.' && byte != b'_' {
                break;
            }
            // In 1..toFixed() the second point begins a call.
            if byte == b'.'
                && (base.is_some() || self.source[start..self.at].contains(['.', 'e', 'E']))
            {
                break;
            }
            before = byte;
            self.at += 1;
        }
        let written = &self.source[start..self.at];
        if written.ends_with('n') {
            return Err(self.problem(
                start,
                "Big numbers with n are not there. Use a plain number.",
            ));
        }
        let plain: String = written.chars().filter(|letter| *letter != '_').collect();
        let number = match base {
            Some(base) => number::whole(&plain[2..], base),
            None => plain.parse().ok(),
        };
        let is_old = base.is_none()
            && plain.len() > 1
            && plain.starts_with('0')
            && plain.as_bytes()[1].is_ascii_digit();
        number
            .filter(|_| !is_old && !written.ends_with('_'))
            .map(Kind::Number)
            .ok_or_else(|| self.problem(start, format!("{written} is no number.")))
    }

    fn text(&mut self, start: usize, quote: char) -> Result<Kind, Problem> {
        let mut text = String::new();
        loop {
            match self.step() {
                Some(letter) if letter == quote => return Ok(Kind::Text(text.into())),
                Some('\\') => self.escape(&mut text)?,
                None | Some('\n') => {
                    return Err(self.problem(
                        start,
                        format!("The text has no end in its line. Close it with {quote}."),
                    ));
                }
                Some(letter) => text.push(letter),
            }
        }
    }

    fn piece(&mut self, start: usize) -> Result<Kind, Problem> {
        let mut text = String::new();
        let is_last = loop {
            if self.rest().starts_with("${") {
                self.at += 2;
                self.open.push(true);
                break false;
            }
            match self.step() {
                Some('`') => break true,
                Some('\\') => self.escape(&mut text)?,
                Some('\r') if self.peek() == Some('\n') => {}
                Some(letter) => text.push(letter),
                None => {
                    return Err(self.problem(start, "The text has no end. Close it with `."));
                }
            }
        };
        Ok(Kind::Piece {
            text: text.into(),
            is_last,
        })
    }

    fn escape(&mut self, text: &mut String) -> Result<(), Problem> {
        let start = self.at - 1;
        let letter = match self.step() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('v') => '\u{b}',
            Some('0') if !self.peek().is_some_and(|next| next.is_ascii_digit()) => '\0',
            Some('\r') => {
                if self.peek() == Some('\n') {
                    self.step();
                }
                return Ok(());
            }
            Some('\n') => return Ok(()),
            Some(kind @ ('u' | 'x')) => {
                let first = self.code(kind);
                let mut code = first;
                if let Some(front @ 0xD800..0xDC00) = first
                    && self.rest().starts_with("\\u")
                {
                    let back = self.at;
                    self.at += 2;
                    if let Some(second @ 0xDC00..0xE000) = self.code('u') {
                        code = Some(0x10000 + ((front - 0xD800) << 10) + (second - 0xDC00));
                    } else {
                        self.at = back;
                    }
                }
                let Some(code) = code else {
                    return Err(self.problem(start, "Write a character as \\u and four digits."));
                };
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            Some(letter) => letter,
            None => return Ok(()),
        };
        text.push(letter);
        Ok(())
    }

    fn code(&mut self, kind: char) -> Option<u32> {
        let rest = self.rest();
        let (digits, len) = if kind == 'u' && rest.starts_with('{') {
            let end = rest.find('}')?;
            (&rest[1..end], end + 1)
        } else {
            let len = if kind == 'u' { 4 } else { 2 };
            (rest.get(..len)?, len)
        };
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let code = u32::from_str_radix(digits, 16).ok()?;
        self.at += len;
        Some(code)
    }

    fn sign(&mut self, letter: char) -> Result<Kind, Problem> {
        let start = self.at;
        if letter == '/' && !self.is_after_value() {
            return Err(self.problem(
                start,
                "Regular expressions are not there. Use includes, startsWith, split or replaceAll with a text.",
            ));
        }
        let mut signs = SIGNS.iter();
        let found = signs.find(|sign| self.rest().starts_with(**sign));
        let Some(mut sign) = found.copied() else {
            return Err(self.problem(start, format!("Unexpected {letter}.")));
        };
        // In a?.5:1 this is no chain.
        if sign == "?." && self.rest()[2..].starts_with(|next: char| next.is_ascii_digit()) {
            sign = "?";
        }
        self.at += sign.len();
        match sign {
            "{" => self.open.push(false),
            "}" => {
                self.open.pop();
            }
            _ => {}
        }
        Ok(Kind::Sign(sign))
    }

    /// Whether a value ended here, so that a slash divides it.
    fn is_after_value(&self) -> bool {
        let Some(last) = self.tokens.last() else {
            return false;
        };
        match &last.kind {
            Kind::Name => !matches!(
                &self.source[last.start..last.end],
                "return" | "typeof" | "case" | "in" | "of" | "else" | "do" | "throw" | "delete"
            ),
            Kind::Number(_) | Kind::Text(_) | Kind::Piece { is_last: true, .. } => true,
            Kind::Sign(sign) => matches!(*sign, ")" | "]" | "}" | "++" | "--"),
            _ => false,
        }
    }
}

pub fn is_name_start(letter: char) -> bool {
    letter.is_alphabetic() || letter == '_' || letter == '$'
}

pub fn is_name(letter: char) -> bool {
    is_name_start(letter) || letter.is_numeric()
}
