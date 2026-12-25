//! Reads calculations and statements.

use alloc::{
    borrow::ToOwned,
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::{cell::Cell, mem};

use crate::{
    description::{Expression, Function, Operator, Piece, Single, Statement, Target, Text},
    format::{
        CALCULATIONS, LIST_ACTIONS, METHODS, OTHER_NAMES, RESERVED, SUMMARIES, is_name_byte,
        is_name_start, most,
    },
};

/// What is wrong, in a sentence for the model.
pub type Problem = String;

/// A name that calculations can use.
#[derive(Clone, Debug)]
pub struct Named {
    pub name: String,
    /// The names of the fields if it is a list.
    pub fields: Option<Vec<String>>,
}

#[derive(Default)]
pub struct Names {
    pub values: Vec<Named>,
    pub computed: Vec<String>,
    /// Whether any calculation asked for the time.
    pub uses_time: Cell<bool>,
}

enum Found {
    Value(usize),
    List(usize),
    Computed(usize),
    Item(usize),
}

impl Names {
    /// The fields of a list.
    pub fn fields(&self, list: usize) -> &[String] {
        self.values[list].fields.as_deref().unwrap_or_default()
    }

    pub fn list(&self, name: &str) -> Result<usize, Problem> {
        match self.find(name, None)? {
            Found::List(list) => Ok(list),
            _ => Err(format!("`{name}` is not a list")),
        }
    }

    fn find(&self, name: &str, row_of: Option<usize>) -> Result<Found, Problem> {
        let look = |fits: &dyn Fn(&str) -> bool| {
            if let Some(at) = self.values.iter().position(|value| fits(&value.name)) {
                let is_list = self.values[at].fields.is_some();
                return Some(if is_list {
                    Found::List(at)
                } else {
                    Found::Value(at)
                });
            }
            if let Some(at) = self.computed.iter().position(|computed| fits(computed)) {
                return Some(Found::Computed(at));
            }
            let mut fields = self.fields(row_of?).iter();
            fields.position(|field| fits(field)).map(Found::Item)
        };
        if let Some(found) = look(&|one| one == name).or_else(|| look(&|one| is_alike(one, name))) {
            return Ok(found);
        }
        let known: Vec<&str> = (self.values.iter().map(|value| &value.name))
            .chain(&self.computed)
            .map(String::as_str)
            .collect();
        Err(format!(
            "there is no value `{name}`, the values are: {}",
            known.join(", ")
        ))
    }

    fn field(&self, list: usize, name: &str) -> Result<usize, Problem> {
        position(self.fields(list), name).ok_or_else(|| {
            format!(
                "the rows of `{}` have no field `{name}`, the fields are: {}",
                self.values[list].name,
                self.fields(list).join(", ")
            )
        })
    }
}

fn position(names: &[String], name: &str) -> Option<usize> {
    let same = names.iter().position(|one| one == name);
    same.or_else(|| names.iter().position(|one| is_alike(one, name)))
}

/// Whether two names only differ in how their words are joined, such as
/// `some_name`, `someName` and `Some name`.
pub fn is_alike(one: &str, other: &str) -> bool {
    fn letters(name: &str) -> impl Iterator<Item = char> {
        let letters = name.chars();
        letters
            .filter(|letter| !matches!(letter, '_' | '-' | ' '))
            .flat_map(char::to_lowercase)
    }
    letters(one).eq(letters(other))
}

/// Where a text stands.
#[derive(Clone, Copy, Default)]
pub struct Place {
    /// The list whose row is `item`.
    pub row_of: Option<usize>,
    /// Whether a name is a field of this row before it is a value.
    pub fields_first: bool,
    /// How deep it is in brackets, blocks and texts.
    pub depth: usize,
    /// Whether it happens once and not every time the view is drawn.
    pub is_action: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Sign(&'static str),
}

const SIGNS: [&str; 30] = [
    "===", "!==", "**", "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "=", "<", ">",
    "!", "?", ":", ";", ",", ".", "(", ")", "{", "}", "[", "]", "^",
];

fn tokens(text: &str) -> Result<Vec<Token>, Problem> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let bytes = rest.as_bytes();
        let count = |is_part: fn(u8) -> bool| {
            let end = bytes.iter().position(|byte| !is_part(*byte));
            end.unwrap_or(bytes.len())
        };
        let length = if letter.is_whitespace() {
            letter.len_utf8()
        } else if letter.is_ascii_digit() {
            let mut end = count(|byte| byte.is_ascii_digit());
            let has_decimals =
                bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit);
            if has_decimals {
                end += 1;
                let decimals = bytes[end..].iter().take_while(|byte| byte.is_ascii_digit());
                end += decimals.count();
            }
            let number: f64 = rest[..end].parse().map_err(|_| "a number is wrong")?;
            if !number.is_finite() {
                return Err("a number is too large".into());
            }
            tokens.push(Token::Number(number));
            end
        } else if is_name_start(bytes[0]) {
            let end = count(is_name_byte);
            let name = &rest[..end];
            tokens.push(match name {
                "and" => Token::Sign("&&"),
                "or" => Token::Sign("||"),
                "not" => Token::Sign("not"),
                _ => Token::Name(name.to_owned()),
            });
            end
        } else if let Some(quote @ ('\'' | '"')) = Some(letter) {
            let (inside, length) = quoted(rest, quote)
                .ok_or_else(|| format!("a text in quotes has no end: {}", start_of(rest)))?;
            tokens.push(Token::Text(inside));
            length
        } else if let Some(sign) = SIGNS.into_iter().find(|sign| rest.starts_with(sign)) {
            tokens.push(Token::Sign(sign));
            sign.len()
        } else {
            return Err(format!("`{letter}` does not belong into a calculation"));
        };
        rest = &rest[length..];
    }
    Ok(tokens)
}

/// The inside of a text in quotes and its length with them.
fn quoted(text: &str, quote: char) -> Option<(String, usize)> {
    let mut inside = String::new();
    let mut letters = text.char_indices().skip(1);
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' => inside.push(letters.next()?.1),
            _ if letter == quote => return Some((inside, at + 1)),
            _ => inside.push(letter),
        }
    }
    None
}

fn start_of(text: &str) -> String {
    text.chars().take(30).collect()
}

/// Reads text with calculations in braces.
pub fn text(source: &str, names: &Names, place: Place) -> Result<Text, Problem> {
    let mut pieces = Vec::new();
    let mut rest = source;
    while let Some(start) = rest.find('{') {
        if start > 0 {
            pieces.push(Piece::Plain(rest[..start].to_owned()));
        }
        let inside = &rest[start + 1..];
        let end = end_of_braces(inside)
            .ok_or_else(|| format!("a brace has no end in \"{}\"", start_of(source)))?;
        let calculated = expression(&inside[..end], names, place)?;
        pieces.push(Piece::Calculated(calculated));
        rest = &inside[end + 1..];
    }
    if !rest.is_empty() {
        pieces.push(Piece::Plain(rest.to_owned()));
    }
    Ok(Text(pieces))
}

fn end_of_braces(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut letters = text.char_indices();
    while let Some((at, letter)) = letters.next() {
        match (quote, letter) {
            (Some(_), '\\') => {
                letters.next();
            }
            (Some(open), _) if open == letter => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(letter),
            (None, '{') => depth += 1,
            (None, '}') if depth == 0 => return Some(at),
            (None, '}') => depth -= 1,
            _ => {}
        }
    }
    None
}

pub fn expression(source: &str, names: &Names, place: Place) -> Result<Expression, Problem> {
    let mut reader = Reader::new(source, names, place)?;
    let expression = reader.expression()?;
    reader.end()?;
    Ok(expression)
}

pub fn statements(source: &str, names: &Names, place: Place) -> Result<Vec<Statement>, Problem> {
    let place = Place {
        is_action: true,
        ..place
    };
    let mut reader = Reader::new(source, names, place)?;
    let statements = reader.statements()?;
    reader.end()?;
    Ok(statements)
}

/// The value that an element changes: `name` or `item.name`.
pub fn target(source: &str, names: &Names, place: Place) -> Result<Target, Problem> {
    let mut reader = Reader::new(source, names, place)?;
    if names.find(source, place.row_of).is_ok() {
        return reader.target(source);
    }
    let name = reader.name()?;
    let target = reader.target(&name)?;
    reader.end()?;
    Ok(target)
}

/// The names of the fields that statements give to the rows of a list.
pub fn pushed_fields(source: &str, list: &str) -> Vec<String> {
    let Ok(tokens) = tokens(source) else {
        return Vec::new();
    };
    let start = [
        Token::Name(list.to_owned()),
        Token::Sign("."),
        Token::Name("push".into()),
        Token::Sign("("),
        Token::Sign("{"),
    ];
    let mut fields = Vec::new();
    for (at, _) in (tokens.windows(start.len()).enumerate()).filter(|(_, part)| *part == start) {
        let mut depth = 0;
        let mut is_field = true;
        for token in &tokens[at + start.len()..] {
            match token {
                Token::Name(name) if is_field && !fields.contains(name) => {
                    fields.push(name.clone());
                }
                Token::Sign("(" | "[" | "{") => depth += 1,
                Token::Sign("}") if depth == 0 => break,
                Token::Sign(")" | "]" | "}") => depth -= 1,
                _ => {}
            }
            is_field = depth == 0 && *token == Token::Sign(",");
        }
    }
    fields
}

struct Reader<'a> {
    tokens: Vec<Token>,
    at: usize,
    names: &'a Names,
    place: Place,
    statements: usize,
}

type Step<T> = Result<T, Problem>;

impl<'a> Reader<'a> {
    fn new(source: &str, names: &'a Names, place: Place) -> Step<Self> {
        if source.len() > most::TEXT {
            return Err("a text is too long".into());
        }
        Ok(Reader {
            tokens: tokens(source)?,
            at: 0,
            names,
            place,
            statements: 0,
        })
    }

    fn sees(&self, sign: &str) -> bool {
        self.sees_after(0, sign)
    }

    fn sees_after(&self, count: usize, sign: &str) -> bool {
        matches!(self.tokens.get(self.at + count), Some(Token::Sign(found)) if *found == sign)
    }

    fn takes(&mut self, sign: &str) -> bool {
        let found = self.sees(sign);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, sign: &str) -> Step<()> {
        if self.takes(sign) {
            return Ok(());
        }
        Err(format!("expected `{sign}` {}", self.position()))
    }

    fn end(&self) -> Step<()> {
        match self.tokens.get(self.at) {
            None => Ok(()),
            Some(_) => Err(format!("this is not understood: {}", self.position())),
        }
    }

    /// Where the reader is, in words.
    fn position(&self) -> String {
        let show = |token: &Token| match token {
            Token::Number(number) => number.to_string(),
            Token::Text(text) => format!("'{text}'"),
            Token::Name(name) => name.clone(),
            Token::Sign(sign) => (*sign).to_owned(),
        };
        let before = &self.tokens[self.at.saturating_sub(4)..self.at.min(self.tokens.len())];
        let before: Vec<String> = before.iter().map(show).collect();
        match self.tokens.get(self.at) {
            Some(token) => format!("before `{}`, after `{}`", show(token), before.join(" ")),
            None => format!("at the end, after `{}`", before.join(" ")),
        }
    }

    fn name(&mut self) -> Step<String> {
        let Some(Token::Name(name)) = self.tokens.get(self.at) else {
            return Err(format!("expected a name {}", self.position()));
        };
        self.at += 1;
        Ok(name.clone())
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Step<T>) -> Step<T> {
        const DEEPEST: usize = 24;
        self.place.depth += 1;
        if self.place.depth > DEEPEST {
            return Err("a calculation has too many brackets".into());
        }
        let result = read(self);
        self.place.depth -= 1;
        result
    }

    fn expression(&mut self) -> Step<Expression> {
        self.deeper(Self::choice).and_then(limited)
    }

    fn choice(&mut self) -> Step<Expression> {
        let condition = self.operators(0)?;
        if !self.takes("?") {
            return Ok(condition);
        }
        let then = self.expression()?;
        self.expect(":")?;
        let otherwise = self.expression()?;
        Ok(Expression::Choose(
            Box::new(condition),
            Box::new(then),
            Box::new(otherwise),
        ))
    }

    fn operators(&mut self, level: usize) -> Step<Expression> {
        use Operator::*;
        const LEVELS: [&[(&str, Operator)]; 6] = [
            &[("||", Or)],
            &[("&&", And)],
            &[
                ("===", Equal),
                ("!==", Unequal),
                ("==", Equal),
                ("!=", Unequal),
            ],
            &[
                ("<=", LessOrEqual),
                (">=", MoreOrEqual),
                ("<", Less),
                (">", More),
            ],
            &[("+", Plus), ("-", Minus)],
            &[("*", Times), ("/", Divide), ("%", Rest)],
        ];
        let Some(signs) = LEVELS.get(level) else {
            return self.operand();
        };
        // `not a == b` means the whole comparison.
        const COMPARISON: usize = 2;
        if level == COMPARISON && self.takes("not") {
            let comparison = self.deeper(|reader| reader.operators(COMPARISON))?;
            return Ok(Expression::Not(Box::new(comparison)));
        }
        let mut left = self.operators(level + 1)?;
        while let Some((sign, operator)) = signs.iter().find(|(sign, _)| self.sees(sign)) {
            let needs_numbers = matches!(operator, Minus | Times | Divide | Rest);
            let is_text = |at: usize| matches!(self.tokens.get(at), Some(Token::Text(_)));
            if needs_numbers && (is_text(self.at.wrapping_sub(1)) || is_text(self.at + 1)) {
                return Err(format!("`{sign}` cannot calculate with a text"));
            }
            self.at += 1;
            let right = self.operators(level + 1)?;
            left = limited(Expression::Two(*operator, Box::new(left), Box::new(right)))?;
        }
        Ok(left)
    }

    fn operand(&mut self) -> Step<Expression> {
        if self.takes("!") || self.takes("not") {
            return self.deeper(|reader| Ok(Expression::Not(Box::new(reader.operand()?))));
        }
        if self.takes("-") {
            if matches!(self.tokens.get(self.at), Some(Token::Text(_))) {
                return Err("`-` cannot calculate with a text".into());
            }
            return self.deeper(|reader| Ok(Expression::Negative(Box::new(reader.operand()?))));
        }
        let mut operand = self.single()?;
        while self.takes(".") {
            let name = self.name()?;
            let Some((_, function, arguments)) =
                METHODS.into_iter().find(|(method, ..)| *method == name)
            else {
                return Err(format!("`.{name}` does not exist"));
            };
            let mut all = vec![operand];
            if let Some(count) = arguments {
                self.expect("(")?;
                for _ in 0..count {
                    all.push(self.expression()?);
                }
                self.expect(")")?;
            }
            operand = limited(Expression::Call(function, all))?;
        }
        let is_text = |at: usize| matches!(self.tokens.get(at), Some(Token::Text(_)));
        if let Some(sign) = ["**", "^"].into_iter().find(|sign| self.sees(sign)) {
            if is_text(self.at - 1) || is_text(self.at + 1) {
                return Err(format!("`{sign}` cannot calculate with a text"));
            }
            self.at += 1;
            let power = self.deeper(Self::operand)?;
            operand = Expression::Call(Function::Pow, vec![operand, power]);
        }
        Ok(operand)
    }

    fn single(&mut self) -> Step<Expression> {
        for (open, close) in [("(", ")"), ("{", "}")] {
            if self.takes(open) {
                let inside = self.expression()?;
                self.expect(close)?;
                return Ok(inside);
            }
        }
        let token = self.tokens.get(self.at).cloned();
        let name = match token {
            Some(Token::Number(number)) => {
                self.at += 1;
                return Ok(Expression::Single(Single::Number(number)));
            }
            Some(Token::Text(inside)) => {
                self.at += 1;
                if inside.contains('{')
                    && let Ok(text) = text(&inside, self.names, self.place)
                {
                    return Ok(Expression::Text(text));
                }
                return Ok(Expression::Single(Single::Text(inside)));
            }
            Some(Token::Name(name)) => name,
            _ => return Err(format!("expected a value {}", self.position())),
        };
        self.at += 1;
        if name == "Math" && self.takes(".") {
            let name = self.name()?;
            return self.function(&name);
        }
        if self.sees("(") {
            return self.function(&name);
        }
        match name.as_str() {
            "true" => return Ok(Expression::Single(Single::Flag(true))),
            "false" => return Ok(Expression::Single(Single::Flag(false))),
            "now" => {
                self.names.uses_time.set(true);
                return Ok(Expression::Now);
            }
            "null" | "undefined" => return Ok(Expression::Single(Single::Text(String::new()))),
            "item" => return Ok(Expression::Item(self.field_of_item()?)),
            _ => {}
        }
        let found = self.names.find(&name, self.place.row_of)?;
        if let Some(list) = self.place.row_of
            && self.place.fields_first
            && !matches!(found, Found::List(_))
            && let Some(field) = self.names.fields(list).iter().position(|one| *one == name)
        {
            return Ok(Expression::Item(field));
        }
        match found {
            Found::Value(at) => Ok(Expression::Value(at)),
            Found::Computed(at) => Ok(Expression::Computed(at)),
            Found::Item(field) => Ok(Expression::Item(field)),
            Found::List(list) => self.part_of_list(list, &name),
        }
    }

    fn field_of_item(&mut self) -> Step<usize> {
        let Some(list) = self.place.row_of else {
            return Err("`item` only exists for the rows of a list".into());
        };
        self.expect(".")?;
        let name = self.name()?;
        self.names.field(list, &name)
    }

    /// `list.length` or `list[0].field`.
    fn part_of_list(&mut self, list: usize, name: &str) -> Step<Expression> {
        if self.takes("[") {
            let row = Box::new(self.expression()?);
            self.expect("]")?;
            self.expect(".")?;
            let field = self.name()?;
            let field = self.names.field(list, &field)?;
            return Ok(Expression::Cell { list, row, field });
        }
        let is_length = matches!(
            self.tokens.get(self.at + 1),
            Some(Token::Name(name)) if name == "length"
        );
        if self.sees(".") && is_length {
            self.at += 2;
            return Ok(count(list));
        }
        Err(format!(
            "`{name}` is a list, so use a function such as count({name}) or show it with an element"
        ))
    }

    /// Goes into a function about the rows of a list and returns the place
    /// outside. A name is a field first, unless `item.` marks the fields.
    fn enter_rows(&mut self, list: usize) -> Place {
        let mut depth = 1;
        let mut inside = self.tokens[self.at..].iter().take_while(|token| {
            match token {
                Token::Sign("(") => depth += 1,
                Token::Sign(")") => depth -= 1,
                _ => {}
            }
            depth > 0
        });
        let place = Place {
            row_of: Some(list),
            fields_first: !inside.any(|token| *token == Token::Name("item".into())),
            ..self.place
        };
        mem::replace(&mut self.place, place)
    }

    fn function(&mut self, name: &str) -> Step<Expression> {
        let usual = OTHER_NAMES.into_iter().find(|(other, _)| *other == name);
        let name = usual.map_or(name, |(_, usual)| usual);
        self.expect("(")?;
        let first_list = match self.tokens.get(self.at) {
            Some(Token::Name(first)) if self.sees_after(1, ",") || self.sees_after(1, ")") => {
                self.names.list(first).ok()
            }
            _ => None,
        };
        let summary = SUMMARIES.iter().find(|summary| summary.name == name);
        if let Some(summary) = summary
            && (first_list.is_some() || !CALCULATIONS.iter().any(|other| other.name == name))
        {
            let list = first_list.ok_or_else(|| format!("`{name}` needs a list first"))?;
            self.at += 1;
            let outside = self.enter_rows(list);
            let value = if summary.takes_value {
                self.expect(",")?;
                Some(Box::new(self.expression()?))
            } else {
                None
            };
            let condition = if self.takes(",") {
                Some(Box::new(self.expression()?))
            } else {
                None
            };
            self.place = outside;
            self.expect(")")?;
            return Ok(Expression::Rows {
                function: summary.function,
                list,
                value,
                condition,
            });
        }
        if name == "length"
            && let Some(list) = first_list
        {
            self.at += 1;
            self.expect(")")?;
            return Ok(count(list));
        }
        let Some(calculation) = CALCULATIONS.iter().find(|one| one.name == name) else {
            if name == "if" {
                return Err(
                    "`if` is a statement, a calculation is written as CONDITION ? A : B".into(),
                );
            }
            let known: Vec<&str> = (SUMMARIES.iter().map(|one| one.name))
                .chain(CALCULATIONS.iter().map(|one| one.name))
                .collect();
            let known = known.join(", ");
            return Err(format!(
                "there is no function `{name}`, the functions are: {known}"
            ));
        };
        if calculation.function == Function::Random && !self.place.is_action {
            return Err("`random` only works in \"do\" and in \"every second\"".into());
        }
        // `number('name')` is meant as the value with this name.
        if calculation.function == Function::Number
            && self.sees_after(1, ")")
            && let Some(Token::Text(quoted)) = self.tokens.get(self.at)
            && let Ok(Found::Value(at)) = self.names.find(quoted, None)
        {
            self.at += 2;
            let value = Expression::Value(at);
            return Ok(Expression::Call(Function::Number, vec![value]));
        }
        let mut arguments = Vec::new();
        while !self.sees(")") && (arguments.is_empty() || self.takes(",")) {
            arguments.push(self.expression()?);
        }
        self.expect(")")?;
        if !(calculation.least..=calculation.most).contains(&arguments.len()) {
            return Err(format!("`{name}` has a wrong number of arguments"));
        }
        Ok(Expression::Call(calculation.function, arguments))
    }

    fn statements(&mut self) -> Step<Vec<Statement>> {
        let mut statements = Vec::new();
        loop {
            while self.takes(";") || self.takes(",") {}
            if self.at == self.tokens.len() || self.sees("}") {
                return Ok(statements);
            }
            let after_block = matches!(statements.last(), Some(Statement::If { .. }));
            let is_apart = self.at > 0
                && matches!(self.tokens[self.at - 1], Token::Sign(";" | "," | "{" | "}"));
            if !statements.is_empty() && !after_block && !is_apart {
                return Err(format!("expected `;` {}", self.position()));
            }
            statements.push(self.statement()?);
        }
    }

    fn block(&mut self) -> Step<Vec<Statement>> {
        if self.place.depth > most::BLOCKS_DEEP {
            return Err("there are too many blocks inside of each other".into());
        }
        if !self.takes("{") {
            return Ok(vec![self.deeper(Self::statement)?]);
        }
        let statements = self.deeper(Self::statements)?;
        self.expect("}")?;
        Ok(statements)
    }

    fn statement(&mut self) -> Step<Statement> {
        self.statements += 1;
        if self.statements > most::STATEMENTS {
            return Err("there are too many statements".into());
        }
        let name = self.name()?;
        match name.as_str() {
            "return" => return Ok(Statement::Return),
            "if" => {
                self.expect("(")?;
                let condition = self.expression()?;
                self.expect(")")?;
                let then = self.block()?;
                let is_else = |token: Option<&Token>| matches!(token, Some(Token::Name(name)) if name == "else");
                let after_semicolon = self.sees(";") && is_else(self.tokens.get(self.at + 1));
                self.at += usize::from(after_semicolon);
                let otherwise = if is_else(self.tokens.get(self.at)) {
                    self.at += 1;
                    self.block()?
                } else {
                    Vec::new()
                };
                return Ok(Statement::If {
                    condition,
                    then,
                    otherwise,
                });
            }
            "let" | "const" | "var" => {
                return Err(format!(
                    "`{name}` does not exist, put every value into \"values\""
                ));
            }
            _ => {}
        }
        if name != "item"
            && let Ok(list) = self.names.list(&name)
        {
            return self.change_list(list, &name);
        }
        let target = self.target(&name)?;
        let now = match target {
            Target::Value(at) => Expression::Value(at),
            Target::Item(field) => Expression::Item(field),
        };
        for (sign, operator) in [
            ("+", Operator::Plus),
            ("-", Operator::Minus),
            ("*", Operator::Times),
            ("/", Operator::Divide),
        ] {
            if !self.takes(sign) {
                continue;
            }
            let by = if matches!(sign, "+" | "-") && self.takes(sign) {
                Expression::Single(Single::Number(1.0))
            } else {
                self.expect("=")?;
                self.expression()?
            };
            let changed = Expression::Two(operator, Box::new(now), Box::new(by));
            return Ok(Statement::Set(target, changed));
        }
        self.expect("=")?;
        Ok(Statement::Set(target, self.expression()?))
    }

    fn target(&mut self, name: &str) -> Step<Target> {
        if name == "item" {
            return Ok(Target::Item(self.field_of_item()?));
        }
        match self.names.find(name, self.place.row_of)? {
            Found::Value(at) => Ok(Target::Value(at)),
            Found::Item(field) => Ok(Target::Item(field)),
            Found::Computed(_) => Err(format!("`{name}` is computed, so nothing else can set it")),
            Found::List(_) => Err(format!("`{name}` is a list and not a single value")),
        }
    }

    fn change_list(&mut self, list: usize, name: &str) -> Step<Statement> {
        if self.takes("=") {
            self.expect("[")?;
            self.expect("]")?;
            return Ok(Statement::Clear { list });
        }
        self.expect(".")?;
        let action = self.name()?;
        self.expect("(")?;
        let statement = match action.as_str() {
            "clear" => Statement::Clear { list },
            "push" => Statement::Push {
                list,
                fields: self.fields(list)?,
            },
            "setAll" => {
                let outside = self.place.row_of.replace(list);
                let fields = self.fields(list)?;
                self.place.row_of = outside;
                Statement::SetAll { list, fields }
            }
            "remove" => {
                let is_item =
                    matches!(self.tokens.get(self.at), Some(Token::Name(name)) if name == "item");
                if is_item && self.sees_after(1, ")") {
                    if self.place.row_of != Some(list) {
                        return Err(format!(
                            "`{name}.remove(item)` only works in the rows of `{name}`"
                        ));
                    }
                    self.at += 1;
                    Statement::RemoveItem { list }
                } else {
                    let outside = self.enter_rows(list);
                    let condition = self.expression()?;
                    self.place = outside;
                    Statement::Remove { list, condition }
                }
            }
            _ => {
                return Err(format!(
                    "`{name}.{action}` does not exist, use one of: {}",
                    LIST_ACTIONS.join(", ")
                ));
            }
        };
        self.expect(")")?;
        Ok(statement)
    }

    /// `{name: value, name: value}`, also with only a name.
    fn fields(&mut self, list: usize) -> Step<Vec<(usize, Expression)>> {
        self.expect("{")?;
        let mut fields = Vec::new();
        while !self.sees("}") && (fields.is_empty() || self.takes(",")) {
            if self.sees("}") {
                break;
            }
            let Some(Token::Name(name) | Token::Text(name)) = self.tokens.get(self.at).cloned()
            else {
                return Err(format!("expected a field {}", self.position()));
            };
            self.at += 1;
            let field = self.names.field(list, &name)?;
            let value = if self.takes(":") {
                self.expression()?
            } else {
                self.at -= 1;
                self.single()?
            };
            fields.push((field, value));
        }
        self.expect("}")?;
        Ok(fields)
    }
}

fn count(list: usize) -> Expression {
    Expression::Rows {
        function: crate::description::Rows::Count,
        list,
        value: None,
        condition: None,
    }
}

fn limited(expression: Expression) -> Step<Expression> {
    if steps_deep(&expression) > most::STEPS_DEEP {
        return Err("a calculation is too long".into());
    }
    Ok(expression)
}

fn steps_deep(expression: &Expression) -> usize {
    use Expression::*;
    let inside = match expression {
        Single(_) | Now | Value(_) | Computed(_) | Item(_) => 0,
        Cell { row: one, .. } | Not(one) | Negative(one) => steps_deep(one),
        Two(_, left, right) => steps_deep(left).max(steps_deep(right)),
        Choose(condition, then, otherwise) => steps_deep(condition)
            .max(steps_deep(then))
            .max(steps_deep(otherwise)),
        Call(_, arguments) => arguments.iter().map(steps_deep).max().unwrap_or(0),
        Rows {
            value, condition, ..
        } => {
            let deep = |one: &Option<Box<Expression>>| one.as_deref().map_or(0, steps_deep);
            deep(value).max(deep(condition))
        }
        Text(text) => (text.0.iter())
            .map(|piece| match piece {
                Piece::Plain(_) => 0,
                Piece::Calculated(expression) => steps_deep(expression),
            })
            .max()
            .unwrap_or(0),
    };
    inside + 1
}

/// Whether an expression is about the row of the list it stands in.
pub fn is_about_item(expression: &Expression) -> bool {
    use Expression::*;
    match expression {
        Item(_) => true,
        // Their own rows are meant inside.
        Single(_) | Now | Value(_) | Computed(_) | Rows { .. } => false,
        Cell { row: one, .. } | Not(one) | Negative(one) => is_about_item(one),
        Two(_, left, right) => is_about_item(left) || is_about_item(right),
        Choose(condition, then, otherwise) => {
            is_about_item(condition) || is_about_item(then) || is_about_item(otherwise)
        }
        Call(_, arguments) => arguments.iter().any(is_about_item),
        Text(text) => text.0.iter().any(
            |piece| matches!(piece, Piece::Calculated(expression) if is_about_item(expression)),
        ),
    }
}

/// Shows an expression and then everything inside of it.
pub fn walk(expression: &Expression, see: &mut dyn FnMut(&Expression)) {
    use Expression::*;
    see(expression);
    match expression {
        Single(_) | Now | Value(_) | Computed(_) | Item(_) => {}
        Cell { row: one, .. } | Not(one) | Negative(one) => walk(one, see),
        Two(_, left, right) => {
            walk(left, see);
            walk(right, see);
        }
        Choose(condition, then, otherwise) => {
            walk(condition, see);
            walk(then, see);
            walk(otherwise, see);
        }
        Call(_, arguments) => arguments.iter().for_each(|one| walk(one, see)),
        Rows {
            value, condition, ..
        } => {
            for one in value.iter().chain(condition) {
                walk(one, see);
            }
        }
        Text(text) => {
            for piece in &text.0 {
                if let Piece::Calculated(expression) = piece {
                    walk(expression, see);
                }
            }
        }
    }
}

/// Computed values that this one needs.
pub fn needs(expression: &Expression, found: &mut Vec<usize>) {
    walk(expression, &mut |one| {
        if let Expression::Computed(at) = one {
            found.push(*at);
        }
    });
}

/// Why this cannot be the name of a value, or `None`.
pub fn problem_with_name(name: &str) -> Option<Problem> {
    let is_plain = name.bytes().all(is_name_byte) && name.bytes().next().is_some_and(is_name_start);
    if !is_plain || name.len() > most::NAME {
        return Some(format!(
            "`{name}` cannot be a name, use only letters from a to z, digits and _"
        ));
    }
    RESERVED
        .contains(&name)
        .then(|| format!("`{name}` has another meaning, use another name"))
}
