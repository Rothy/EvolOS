//! Reads where values go: names, lists and objects of names, parameters.

use alloc::{boxed::Box, rc::Rc, vec::Vec};

use super::{Parser, Read};
use crate::{
    syntax::{Entry, Item, Key, Node, Pattern, Step, What, With},
    tokens::Kind,
};

/// Parameters, and the one that takes all others.
pub(super) type Parameters = (Vec<(Pattern, Option<Node>)>, Option<Pattern>);

impl Parser<'_> {
    /// Names for a declaration.
    pub(super) fn pattern(&mut self) -> Read<Pattern> {
        self.deeper(|parser| {
            let at = parser.token().start;
            if parser.skip("[") {
                return parser.list_pattern(at);
            }
            if parser.skip("{") {
                return parser.object_pattern(at);
            }
            Ok(Pattern::Name(at, parser.name()?))
        })
    }

    #[inline(never)]
    fn list_pattern(&mut self, at: usize) -> Read<Pattern> {
        let mut items = Vec::new();
        let mut rest = None;
        while !self.skip("]") {
            if self.skip(",") {
                items.push(None);
                continue;
            }
            if self.skip("...") {
                rest = Some(Box::new(self.pattern()?));
                self.expect("]")?;
                break;
            }
            let pattern = self.pattern()?;
            items.push(Some((pattern, self.default()?)));
            if !self.is_sign("]") {
                self.expect(",")?;
            }
        }
        Ok(Pattern::List { at, items, rest })
    }

    #[inline(never)]
    fn object_pattern(&mut self, at: usize) -> Read<Pattern> {
        let mut entries = Vec::new();
        let mut rest = None;
        while !self.skip("}") {
            if self.skip("...") {
                rest = Some(Box::new(self.pattern()?));
                self.expect("}")?;
                break;
            }
            let start = self.token().start;
            let is_name = self.kind() == &Kind::Name;
            let back = self.at;
            let key = self.key()?;
            let pattern = if self.skip(":") {
                self.pattern()?
            } else if is_name {
                self.at = back;
                Pattern::Name(start, self.name()?)
            } else {
                return Err(self.unexpected(":"));
            };
            entries.push((key, pattern, self.default()?));
            if !self.is_sign("}") {
                self.expect(",")?;
            }
        }
        Ok(Pattern::Object { at, entries, rest })
    }

    fn default(&mut self) -> Read<Option<Node>> {
        if self.skip("=") {
            return self.one_value().map(Some);
        }
        Ok(None)
    }

    /// Everything after the opening bracket.
    #[inline(never)]
    pub(super) fn parameters(&mut self) -> Read<Parameters> {
        let mut parameters = Vec::new();
        let mut rest = None;
        while !self.skip(")") {
            if self.skip("...") {
                rest = Some(self.pattern()?);
                self.expect(")")?;
                break;
            }
            let pattern = self.pattern()?;
            parameters.push((pattern, self.default()?));
            if !self.is_sign(")") {
                self.expect(",")?;
            }
        }
        Ok((parameters, rest))
    }

    /// Turns the left side of an assignment into places.
    #[inline(never)]
    pub(super) fn places(&self, node: Node, is_plain: bool) -> Read<Pattern> {
        let at = node.at;
        match node.what {
            What::Name(name) => Ok(Pattern::Name(at, name)),
            What::Links { first, links } => {
                let is_call =
                    matches!(links.last(), Some(link) if matches!(link.what, Step::Call(_)));
                if is_call || links.iter().any(|link| link.is_optional) {
                    return Err(self.problem_at(at, "Nothing can be written to this place."));
                }
                let what = What::Links { first, links };
                Ok(Pattern::Place(Node { at, what }))
            }
            What::List(list) if is_plain => {
                let mut items = Vec::new();
                let mut rest = None;
                for item in list {
                    match item {
                        _ if rest.is_some() => {
                            return Err(self.problem_at(at, "Nothing can follow after the rest."));
                        }
                        Item::Gap => items.push(None),
                        Item::One(node) => items.push(Some(self.place_or_default(node)?)),
                        Item::Spread(node) => rest = Some(Box::new(self.places(node, true)?)),
                    }
                }
                Ok(Pattern::List { at, items, rest })
            }
            What::Object(list) if is_plain => {
                let mut entries: Vec<(Key, Pattern, Option<Node>)> = Vec::new();
                let mut rest = None;
                for entry in list {
                    match entry {
                        _ if rest.is_some() => {
                            return Err(self.problem_at(at, "Nothing can follow after the rest."));
                        }
                        Entry::One(key, node) => {
                            let (pattern, default) = self.place_or_default(node)?;
                            entries.push((key, pattern, default));
                        }
                        Entry::Spread(node) => rest = Some(Box::new(self.places(node, true)?)),
                    }
                }
                Ok(Pattern::Object { at, entries, rest })
            }
            _ => Err(self.problem_at(
                at,
                "Nothing can be written to this place. Use == or === to compare.",
            )),
        }
    }

    fn place_or_default(&self, node: Node) -> Read<(Pattern, Option<Node>)> {
        if let What::Assign {
            place,
            with: With::Nothing,
            value,
        } = node.what
        {
            return Ok((*place, Some(*value)));
        }
        Ok((self.places(node, true)?, None))
    }

    /// The name before a colon.
    pub(super) fn key(&mut self) -> Read<Key> {
        let token = self.token();
        let key = match &token.kind {
            Kind::Name => Key::Name(self.written(token).into()),
            Kind::Text(text) => Key::Name(Rc::clone(text)),
            Kind::Number(number) => Key::Name(crate::number::text(*number).into()),
            Kind::Sign("[") => {
                self.step();
                let key = self.one_value()?;
                self.expect("]")?;
                return Ok(Key::Computed(key));
            }
            _ => return Err(self.unexpected("a name")),
        };
        self.step();
        Ok(key)
    }
}
