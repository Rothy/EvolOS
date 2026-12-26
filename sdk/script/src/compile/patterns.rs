//! Compiles where values go.

use alloc::rc::Rc;

use super::{Compiler, Done};
use crate::{
    Problem,
    code::Op,
    syntax::{Declare, Key, Link, Node, Pattern, Step, What},
};

/// How a place such as `a.b` is on the stack.
#[derive(Clone, Copy)]
pub(super) enum Target {
    /// Only the object.
    Member(u32),
    /// The object and the key.
    Index,
}

impl<'a> Compiler<'a> {
    pub(super) fn declare_pattern(&mut self, pattern: &Pattern, kind: Declare) -> Done {
        let mut result = Ok(());
        pattern.names(&mut |at, name| {
            if result.is_ok() {
                result = self.declare(at, name, Some(kind));
            }
        });
        result
    }

    /// Writes what `value` leaves on the stack to a pattern.
    pub(super) fn write(
        &mut self,
        pattern: &Pattern,
        is_first: bool,
        value: &mut dyn FnMut(&mut Compiler<'a>) -> Done,
    ) -> Done {
        match pattern {
            Pattern::Name(at, name) => {
                value(self)?;
                self.assign_name(*at, name, is_first)
            }
            Pattern::Place(node) => {
                let target = self.target(node)?;
                value(self)?;
                self.store(node, target, false)
            }
            Pattern::List { at, items, rest } => {
                value(self)?;
                self.emit(*at, Op::Listed)?;
                let list = self.hidden_slot(*at)?;
                self.emit(*at, Op::Set(list))?;
                for (index, item) in items.iter().enumerate() {
                    let Some((pattern, default)) = item else {
                        continue;
                    };
                    self.write(pattern, is_first, &mut |compiler| {
                        compiler.emit(*at, Op::Get(list))?;
                        compiler.emit(*at, Op::Item(index as u32))?;
                        compiler.or_default(default.as_ref())
                    })?;
                }
                let Some(rest) = rest else {
                    return Ok(());
                };
                self.write(rest, is_first, &mut |compiler| {
                    compiler.emit(*at, Op::Get(list))?;
                    compiler.emit(*at, Op::Rest(items.len() as u32))
                })
            }
            Pattern::Object { at, entries, rest } => {
                value(self)?;
                self.emit(*at, Op::Something)?;
                let object = self.hidden_slot(*at)?;
                self.emit(*at, Op::Set(object))?;
                for (key, pattern, default) in entries {
                    self.write(pattern, is_first, &mut |compiler| {
                        compiler.emit(*at, Op::Get(object))?;
                        match key {
                            Key::Name(name) => {
                                let name = compiler.text(name);
                                compiler.emit(*at, Op::Member(name))?;
                            }
                            Key::Computed(node) => {
                                compiler.value(node)?;
                                compiler.emit(*at, Op::Index)?;
                            }
                        }
                        compiler.or_default(default.as_ref())
                    })?;
                }
                let Some(rest) = rest else {
                    return Ok(());
                };
                self.write(rest, is_first, &mut |compiler| {
                    compiler.emit(*at, Op::Get(object))?;
                    for (key, _, _) in entries {
                        compiler.key(*at, key)?;
                    }
                    compiler.emit(*at, Op::RestObject(entries.len() as u32))
                })
            }
        }
    }

    /// Leaves the name of an entry on the stack.
    pub(super) fn key(&mut self, at: usize, key: &Key) -> Done {
        match key {
            Key::Name(name) => {
                let name = self.text(name);
                self.emit(at, Op::Constant(name))
            }
            Key::Computed(node) => self.value(node),
        }
    }

    /// Takes the default if the value on the stack is undefined.
    pub(super) fn or_default(&mut self, default: Option<&Node>) -> Done {
        if let Some(default) = default {
            let jump = self.jump(default.at, Op::GivenJump(0))?;
            self.value(default)?;
            self.land(jump);
        }
        Ok(())
    }

    /// Leaves the object and maybe the key on the stack.
    pub(super) fn target(&mut self, place: &Node) -> Result<Target, Problem> {
        if let What::Links { first, links } = &place.what
            && let Some((
                Link {
                    what: last,
                    at: end,
                    ..
                },
                before,
            )) = links.split_last()
        {
            self.links(first, before)?;
            match last {
                Step::Name(name) => {
                    let name = self.text(&Rc::clone(name));
                    return Ok(Target::Member(name));
                }
                Step::Index(node) => {
                    self.value(node)?;
                    return Ok(Target::Index);
                }
                Step::Call(_) => return Err(self.problem(*end, "A call is no place.")),
            }
        }
        Err(self.problem(place.at, "Nothing can be written to this place."))
    }

    /// Reads a place and keeps what is needed to write to it.
    pub(super) fn load(&mut self, place: &Node, target: Target) -> Done {
        let (double, read) = match target {
            Target::Member(name) => (Op::Double, Op::Member(name)),
            Target::Index => (Op::DoubleTwo, Op::Index),
        };
        self.emit(place.at, double)?;
        self.about_object(place);
        self.emit(place.at, read)
    }

    pub(super) fn store(&mut self, place: &Node, target: Target, keep: bool) -> Done {
        self.about_object(place);
        let op = match target {
            Target::Member(name) => Op::SetMember { keep, name },
            Target::Index => Op::SetIndex { keep },
        };
        self.emit(place.at, op)
    }

    fn about_object(&mut self, place: &Node) {
        if let What::Links { links, .. } = &place.what
            && let Some(last) = links.last()
        {
            self.about(place.at, last.at);
        }
    }
}
