//! Reads calculations.

use alloc::{boxed::Box, format, rc::Rc, vec::Vec};
use core::mem;

use super::{Parser, Read, is_reserved, is_word};
use crate::{
    program,
    syntax::{
        Binary, Body, Entry, Function, Item, Key, Link, Logic, Node, Step, Unary, What, With,
    },
    tokens::Kind,
};

/// `&&`, `||` and `??`, or an operator that needs both sides.
#[derive(Clone, Copy, PartialEq)]
enum Operator {
    Logic(Logic),
    Binary(Binary),
}

impl Parser<'_> {
    /// A calculation, or several with commas.
    pub(super) fn value(&mut self) -> Read<Node> {
        let first = self.one_value()?;
        if !self.is_sign(",") {
            return Ok(first);
        }
        let at = first.at;
        let mut all = alloc::vec![first];
        while self.skip(",") {
            all.push(self.one_value()?);
        }
        let what = What::Comma(all);
        Ok(Node { at, what })
    }

    pub(super) fn one_value(&mut self) -> Read<Node> {
        self.deeper(Self::assignment)
    }

    fn assignment(&mut self) -> Read<Node> {
        if let Some(function) = self.arrow()? {
            return Ok(function);
        }
        let left = self.choices()?;
        let Kind::Sign(sign) = self.kind() else {
            return Ok(left);
        };
        let with = match *sign {
            "=" => With::Nothing,
            "+=" => With::Binary(Binary::Add),
            "-=" => With::Binary(Binary::Subtract),
            "*=" => With::Binary(Binary::Multiply),
            "/=" => With::Binary(Binary::Divide),
            "%=" => With::Binary(Binary::Remainder),
            "**=" => With::Binary(Binary::Power),
            "&=" => With::Binary(Binary::And),
            "|=" => With::Binary(Binary::Or),
            "^=" => With::Binary(Binary::Xor),
            "<<=" => With::Binary(Binary::Left),
            ">>=" => With::Binary(Binary::Right),
            ">>>=" => With::Binary(Binary::RightUnsigned),
            "&&=" => With::Logic(Logic::And),
            "||=" => With::Logic(Logic::Or),
            "??=" => With::Logic(Logic::Else),
            _ => return Ok(left),
        };
        let at = left.at;
        let place = Box::new(self.places(left, with == With::Nothing)?);
        self.step();
        let value = Box::new(self.one_value()?);
        let what = What::Assign { place, with, value };
        Ok(Node { at, what })
    }

    /// `x => …` or `(a, b) => …`, if this is one.
    fn arrow(&mut self) -> Read<Option<Node>> {
        let token = self.token();
        let at = token.start;
        let is_name = token.kind == Kind::Name && self.ahead(1).kind == Kind::Sign("=>");
        if !is_name && !(self.is_sign("(") && self.has_arrow()) {
            let is_async = self.is_word("async")
                && !self.ahead(1).begins_line
                && (self.ahead(1).kind == Kind::Name || self.ahead(1).kind == Kind::Sign("("));
            if is_async {
                return Err(self.problem("async is not there. Use a plain function."));
            }
            return Ok(None);
        }
        let (parameters, rest) = if is_name {
            let pattern = self.pattern()?;
            (alloc::vec![(pattern, None)], None)
        } else {
            self.step();
            self.parameters()?
        };
        self.expect("=>")?;
        let body = if self.is_sign("{") {
            let before = mem::take(&mut self.without_in);
            let body = self.block()?;
            self.without_in = before;
            Body::Statements(body)
        } else {
            Body::Value(self.one_value()?)
        };
        let what = What::Function(Rc::new(Function {
            at,
            name: "".into(),
            is_own_name: false,
            parameters,
            rest,
            body,
        }));
        Ok(Some(Node { at, what }))
    }

    /// Whether an arrow follows after the closing bracket.
    fn has_arrow(&self) -> bool {
        let mut depth = 0_usize;
        for (index, token) in self.tokens[self.at..].iter().enumerate() {
            match token.kind {
                Kind::Sign("(" | "[" | "{") => depth += 1,
                Kind::Sign(")" | "]" | "}") => {
                    depth -= 1;
                    if depth == 0 {
                        return self.ahead(index + 1).kind == Kind::Sign("=>");
                    }
                }
                // The brace that ends a calculation in a template text is
                // part of the next piece, so nothing is counted here.
                _ => {}
            }
        }
        false
    }

    fn choices(&mut self) -> Read<Node> {
        let mut check = self.operators(0)?;
        let at = check.at;
        let mut branches = Vec::new();
        while self.skip("?") {
            let before = mem::take(&mut self.without_in);
            let value = self.one_value()?;
            self.without_in = before;
            self.expect(":")?;
            branches.push((check, value));
            if let Some(function) = self.arrow()? {
                check = function;
                break;
            }
            check = self.operators(0)?;
            // The last value can be an assignment.
            let is_assignment = matches!(self.kind(), Kind::Sign(sign) if sign.ends_with('=')
                && !matches!(*sign, "==" | "===" | "!=" | "!==" | "<=" | ">="));
            if is_assignment {
                return Err(self.problem("Put the assignment into brackets."));
            }
        }
        if branches.is_empty() {
            return Ok(check);
        }
        let what = What::Choice {
            branches,
            otherwise: Box::new(check),
        };
        Ok(Node { at, what })
    }

    /// Operators of this rank and higher ones.
    fn operators(&mut self, least: u8) -> Read<Node> {
        let mut left = self.unary()?;
        let mut left_rank = u8::MAX;
        while let Some((operator, rank)) = self.operator() {
            if rank < least {
                break;
            }
            self.step();
            // Powers group from the right.
            let is_power = operator == Operator::Binary(Binary::Power);
            let right = if is_power {
                if matches!(left.what, What::Unary(..)) {
                    return Err(self.problem_at(left.at, "Put the value before ** into brackets."));
                }
                self.deeper(|parser| parser.operators(rank))?
            } else {
                self.operators(rank + 1)?
            };
            let at = left.at;
            match (operator, &mut left.what) {
                (Operator::Binary(binary), What::Chain { rest, .. }) if rank == left_rank => {
                    rest.push((binary, right));
                }
                (Operator::Logic(_), What::Logic(_, all)) if rank == left_rank => all.push(right),
                (Operator::Binary(binary), _) => {
                    let what = What::Chain {
                        first: Box::new(left),
                        rest: alloc::vec![(binary, right)],
                    };
                    left = Node { at, what };
                }
                (Operator::Logic(logic), _) => {
                    let what = What::Logic(logic, alloc::vec![left, right]);
                    left = Node { at, what };
                }
            }
            left_rank = rank;
        }
        Ok(left)
    }

    fn operator(&self) -> Option<(Operator, u8)> {
        let binary = |binary, rank| Some((Operator::Binary(binary), rank));
        if self.is_word("in") && !self.without_in {
            return binary(Binary::In, 8);
        }
        if self.is_word("instanceof") {
            return binary(Binary::InstanceOf, 8);
        }
        let Kind::Sign(sign) = self.kind() else {
            return None;
        };
        match *sign {
            "??" => Some((Operator::Logic(Logic::Else), 1)),
            "||" => Some((Operator::Logic(Logic::Or), 2)),
            "&&" => Some((Operator::Logic(Logic::And), 3)),
            "|" => binary(Binary::Or, 4),
            "^" => binary(Binary::Xor, 5),
            "&" => binary(Binary::And, 6),
            "===" => binary(Binary::Same, 7),
            "!==" => binary(Binary::NotSame, 7),
            "==" => binary(Binary::Equal, 7),
            "!=" => binary(Binary::NotEqual, 7),
            "<" => binary(Binary::Less, 8),
            "<=" => binary(Binary::LessOrSame, 8),
            ">" => binary(Binary::More, 8),
            ">=" => binary(Binary::MoreOrSame, 8),
            "<<" => binary(Binary::Left, 9),
            ">>" => binary(Binary::Right, 9),
            ">>>" => binary(Binary::RightUnsigned, 9),
            "+" => binary(Binary::Add, 10),
            "-" => binary(Binary::Subtract, 10),
            "*" => binary(Binary::Multiply, 11),
            "/" => binary(Binary::Divide, 11),
            "%" => binary(Binary::Remainder, 11),
            "**" => binary(Binary::Power, 12),
            _ => None,
        }
    }

    fn unary(&mut self) -> Read<Node> {
        let token = self.token();
        let at = token.start;
        let unary = match &token.kind {
            Kind::Sign("!") => Unary::Not,
            Kind::Sign("-") => Unary::Minus,
            Kind::Sign("+") => Unary::Plus,
            Kind::Sign("~") => Unary::Invert,
            Kind::Sign(sign @ ("++" | "--")) => {
                let up = *sign == "++";
                self.step();
                let node = self.deeper(Self::unary)?;
                return self.step_of(at, node, up, false);
            }
            Kind::Name => match self.written(token) {
                "typeof" => Unary::TypeOf,
                "void" => Unary::Void,
                "delete" => {
                    self.step();
                    let place = self.deeper(Self::unary)?;
                    if !matches!(place.what, What::Links { .. }) {
                        return Err(self.problem_at(at, "Only entries of objects can be deleted."));
                    }
                    let what = What::Delete(Box::new(place));
                    return Ok(Node { at, what });
                }
                "await" => {
                    return Err(self.problem("await is not there. Every call answers at once."));
                }
                _ => return self.after(),
            },
            _ => return self.after(),
        };
        self.step();
        let value = self.deeper(Self::unary)?;
        let what = match (unary, value.what) {
            (Unary::Minus, What::Number(number)) => What::Number(-number),
            (_, what) => {
                let value = Node { at: value.at, what };
                What::Unary(unary, Box::new(value))
            }
        };
        Ok(Node { at, what })
    }

    /// A value with `++` or `--` behind it.
    fn after(&mut self) -> Read<Node> {
        let node = self.links()?;
        let up = self.is_sign("++");
        if (up || self.is_sign("--")) && !self.token().begins_line {
            self.step();
            let at = node.at;
            return self.step_of(at, node, up, true);
        }
        Ok(node)
    }

    #[inline(never)]
    fn step_of(&self, at: usize, node: Node, up: bool, is_after: bool) -> Read<Node> {
        let is_place = match &node.what {
            What::Name(_) => true,
            What::Links { links, .. } => {
                links.iter().all(|link| !link.is_optional)
                    && !matches!(links.last(), Some(link) if matches!(link.what, Step::Call(_)))
            }
            _ => false,
        };
        if !is_place {
            return Err(self.problem_at(at, "Only a name or an entry can be counted up or down."));
        }
        let what = What::Step {
            place: Box::new(node),
            up,
            is_after,
        };
        Ok(Node { at, what })
    }

    fn links(&mut self) -> Read<Node> {
        let first = self.single()?;
        let mut links = Vec::new();
        loop {
            let at = self.token().start;
            let is_optional = self.skip("?.");
            let what = if self.skip("(") {
                Step::Call(self.arguments()?)
            } else if self.skip("[") {
                let before = mem::take(&mut self.without_in);
                let index = self.value()?;
                self.without_in = before;
                self.expect("]")?;
                Step::Index(index)
            } else if is_optional || self.skip(".") {
                let token = self.token();
                if token.kind != Kind::Name {
                    return Err(self.unexpected("a name"));
                }
                let name = self.written(token).into();
                self.step();
                Step::Name(name)
            } else if matches!(self.kind(), Kind::Piece { .. }) && self.begins_template() {
                return Err(self.problem("Call the function with brackets."));
            } else {
                break;
            };
            links.push(Link {
                at,
                is_optional,
                what,
            });
        }
        if links.is_empty() {
            return Ok(first);
        }
        let at = first.at;
        let what = What::Links {
            first: Box::new(first),
            links,
        };
        Ok(Node { at, what })
    }

    /// Whether the piece is the first of its text, not one behind a
    /// calculation.
    fn begins_template(&self) -> bool {
        self.source[self.token().start..].starts_with('`')
    }

    /// Everything after the opening bracket.
    fn arguments(&mut self) -> Read<Vec<Item>> {
        let before = mem::take(&mut self.without_in);
        let mut arguments = Vec::new();
        while !self.skip(")") {
            arguments.push(if self.skip("...") {
                Item::Spread(self.one_value()?)
            } else {
                Item::One(self.one_value()?)
            });
            if !self.is_sign(")") && !self.skip(",") {
                return Err(self.unexpected(", or )"));
            }
        }
        self.without_in = before;
        Ok(arguments)
    }

    fn single(&mut self) -> Read<Node> {
        let token = self.token();
        let at = token.start;
        let what = match token.kind.clone() {
            Kind::Number(number) => What::Number(number),
            Kind::Text(text) => What::Text(text),
            Kind::Name => return self.word(),
            Kind::Piece { text, is_last } if self.begins_template() => {
                self.step();
                return self.template(at, text, is_last);
            }
            Kind::Sign("(") => {
                self.step();
                let before = mem::take(&mut self.without_in);
                let node = self.value()?;
                self.without_in = before;
                self.expect(")")?;
                // A chain in brackets ends there.
                return Ok(match node.what {
                    What::Links { .. } | What::Chain { .. } | What::Logic(..) => Node {
                        at,
                        what: What::Comma(alloc::vec![node]),
                    },
                    what => Node { at, what },
                });
            }
            Kind::Sign("[") => {
                self.step();
                return self.list(at);
            }
            Kind::Sign("{") => {
                self.step();
                return self.object(at);
            }
            _ => return Err(self.unexpected("a value")),
        };
        self.step();
        Ok(Node { at, what })
    }

    fn word(&mut self) -> Read<Node> {
        let token = self.token();
        let at = token.start;
        let name = self.written(token);
        let what = match name {
            "undefined" => What::Undefined,
            "null" => What::Null,
            "true" => What::Flag(true),
            "false" => What::Flag(false),
            "NaN" => What::Number(f64::NAN),
            "Infinity" => What::Number(f64::INFINITY),
            "function" => {
                self.step();
                if self.is_sign("*") {
                    return Err(
                        self.problem("Generators are not there. Fill a list and return it.")
                    );
                }
                let name = if self.is_sign("(") {
                    "".into()
                } else {
                    self.name()?
                };
                let is_own_name = !name.is_empty();
                What::Function(self.function_rest(at, name, is_own_name)?)
            }
            "new" => return self.new_value(),
            "this" => {
                return Err(self.problem("this is not there. Use the name of the object."));
            }
            "arguments" => {
                return Err(self.problem("arguments is not there. Use ...rest as a parameter."));
            }
            "class" => {
                return Err(self
                    .problem("Classes are not there. Use objects, and functions that take them."));
            }
            "import" => {
                return Err(self.problem("import is not there. Everything is in one program."));
            }
            _ if is_reserved(name) => return Err(self.unexpected("a value")),
            _ => {
                self.step();
                What::Name(name.into())
            }
        };
        if matches!(
            what,
            What::Undefined | What::Null | What::Flag(_) | What::Number(_)
        ) {
            self.step();
        }
        Ok(Node { at, what })
    }

    /// `new Set(…)` is the same as a call.
    #[inline(never)]
    fn new_value(&mut self) -> Read<Node> {
        let at = self.token().start;
        self.step();
        let token = self.token();
        let name = self.written(token);
        if !matches!(
            name,
            "Set" | "Map" | "Array" | "Error" | "TypeError" | "RangeError"
        ) {
            let instead = program::instead_of(name)
                .unwrap_or("new only knows Set, Map, Array and Error. Use a plain object.");
            return Err(self.problem(instead));
        }
        let first = Box::new(Node {
            at: token.start,
            what: What::Name(name.into()),
        });
        self.step();
        let arguments = if self.skip("(") {
            self.arguments()?
        } else {
            Vec::new()
        };
        let links = alloc::vec![Link {
            at,
            is_optional: false,
            what: Step::Call(arguments),
        }];
        Ok(Node {
            at,
            what: What::Comma(alloc::vec![Node {
                at,
                what: What::Links { first, links },
            }]),
        })
    }

    #[inline(never)]
    fn template(&mut self, at: usize, first: Rc<str>, is_last: bool) -> Read<Node> {
        let mut goes_on = !is_last;
        let mut rest = Vec::new();
        let before = mem::take(&mut self.without_in);
        while goes_on {
            let value = self.value()?;
            let Kind::Piece { text, is_last } = self.kind().clone() else {
                return Err(self.unexpected("}"));
            };
            if self.begins_template() {
                return Err(self.unexpected("}"));
            }
            self.step();
            goes_on = !is_last;
            rest.push((value, text));
        }
        self.without_in = before;
        let what = What::Template { first, rest };
        Ok(Node { at, what })
    }

    fn list(&mut self, at: usize) -> Read<Node> {
        let before = mem::take(&mut self.without_in);
        let mut items = Vec::new();
        while !self.skip("]") {
            if self.skip(",") {
                items.push(Item::Gap);
                continue;
            }
            items.push(if self.skip("...") {
                Item::Spread(self.one_value()?)
            } else {
                Item::One(self.one_value()?)
            });
            if !self.is_sign("]") && !self.skip(",") {
                return Err(self.unexpected(", or ]"));
            }
        }
        self.without_in = before;
        let what = What::List(items);
        Ok(Node { at, what })
    }

    fn object(&mut self, at: usize) -> Read<Node> {
        let before = mem::take(&mut self.without_in);
        let mut entries = Vec::new();
        while !self.skip("}") {
            entries.push(self.entry()?);
            if !self.is_sign("}") && !self.skip(",") {
                return Err(self.unexpected(", or }"));
            }
        }
        self.without_in = before;
        let what = What::Object(entries);
        Ok(Node { at, what })
    }

    fn entry(&mut self) -> Read<Entry> {
        if self.skip("...") {
            return self.one_value().map(Entry::Spread);
        }
        let token = self.token();
        let (at, is_name) = (token.start, token.kind == Kind::Name);
        let has_getter = (is_word(self.source, token, "get") || is_word(self.source, token, "set"))
            && matches!(self.ahead(1).kind, Kind::Name | Kind::Text(_));
        if has_getter {
            return Err(self.problem("get and set are not there. Use a function."));
        }
        if is_word(self.source, token, "async") && self.ahead(1).kind == Kind::Name {
            return Err(self.problem("async is not there. Use a plain function."));
        }
        let key = self.key()?;
        if self.is_sign("(") {
            let name = match &key {
                Key::Name(name) => Rc::clone(name),
                Key::Computed(_) => "".into(),
            };
            let what = What::Function(self.function_rest(at, name, false)?);
            return Ok(Entry::One(key, Node { at, what }));
        }
        if self.skip(":") {
            return Ok(Entry::One(key, self.one_value()?));
        }
        match key {
            Key::Name(name) if is_name && !is_reserved(&name) => {
                if self.is_sign("=") {
                    return Err(self.problem(format!("Write a colon after {name}.")));
                }
                let what = What::Name(Rc::clone(&name));
                Ok(Entry::One(Key::Name(name), Node { at, what }))
            }
            _ => Err(self.unexpected(":")),
        }
    }
}
