//! Compiles calculations. Each leaves one value on the stack.

use alloc::{format, vec::Vec};

use super::{Compiler, Done, patterns::Target};
use crate::{
    built_in,
    code::Op,
    syntax::{Binary, Entry, Item, Key, Link, Logic, Node, Pattern, Step, Unary, What, With},
    value::{Callable, Function, Value},
};

impl Compiler<'_> {
    /// Calculates something whose result nobody needs.
    pub(super) fn run(&mut self, node: &Node) -> Done {
        match &node.what {
            What::Assign { place, with, value } => self.assign(node.at, place, *with, value, false),
            What::Step {
                place,
                up,
                is_after,
            } => self.step(node.at, place, *up, *is_after, false),
            What::Comma(all) => all.iter().try_for_each(|node| self.run(node)),
            What::Choice {
                branches,
                otherwise,
            } => {
                let mut ends = Vec::new();
                for (check, value) in branches {
                    let mut skips = Vec::new();
                    self.unless(check, &mut skips)?;
                    self.run(value)?;
                    ends.push(self.jump(value.at, Op::Jump(0))?);
                    self.land_all(skips);
                }
                self.run(otherwise)?;
                self.land_all(ends);
                Ok(())
            }
            _ => {
                self.value(node)?;
                self.emit(node.at, Op::Pop)
            }
        }
    }

    /// Jumps if the value does not count as true.
    pub(super) fn unless(&mut self, node: &Node, jumps: &mut Vec<usize>) -> Done {
        match &node.what {
            What::Logic(Logic::And, all) => {
                all.iter().try_for_each(|node| self.unless(node, jumps))
            }
            What::Logic(Logic::Or, all) => {
                let mut found = Vec::new();
                if let Some((last, before)) = all.split_last() {
                    for node in before {
                        self.when(node, &mut found)?;
                    }
                    self.unless(last, jumps)?;
                }
                self.land_all(found);
                Ok(())
            }
            What::Unary(Unary::Not, inner) => self.when(inner, jumps),
            What::Chain { first, rest } if rest.len() == 1 => {
                let (binary, right) = &rest[0];
                self.value(first)?;
                self.value(right)?;
                let op = Op::JumpUnlessBinary {
                    binary: *binary,
                    to: 0,
                };
                jumps.push(self.jump(node.at, op)?);
                Ok(())
            }
            _ => {
                self.value(node)?;
                jumps.push(self.jump(node.at, Op::JumpUnless(0))?);
                Ok(())
            }
        }
    }

    /// Jumps if the value counts as true.
    fn when(&mut self, node: &Node, jumps: &mut Vec<usize>) -> Done {
        if let What::Unary(Unary::Not, inner) = &node.what {
            return self.unless(inner, jumps);
        }
        self.value(node)?;
        jumps.push(self.jump(node.at, Op::JumpIf(0))?);
        Ok(())
    }

    /// A function without a name takes the one of its place.
    pub(super) fn named_value(&mut self, node: &Node, name: &str) -> Done {
        match &node.what {
            What::Function(function) => self.function(function, Some(name), node.at),
            _ => self.value(node),
        }
    }

    pub(super) fn value(&mut self, node: &Node) -> Done {
        let at = node.at;
        match &node.what {
            What::Undefined => self.emit(at, Op::Undefined),
            What::Null => self.emit(at, Op::Null),
            What::Flag(flag) => self.emit(at, Op::Flag(*flag)),
            What::Number(number) => self.number(at, *number),
            What::Text(text) => {
                let text = self.text(text);
                self.emit(at, Op::Constant(text))
            }
            What::Template { first, rest } => {
                let mut count = 0;
                if !first.is_empty() {
                    let text = self.text(first);
                    self.emit(at, Op::Constant(text))?;
                    count += 1;
                }
                for (value, text) in rest {
                    self.value(value)?;
                    count += 1;
                    if !text.is_empty() {
                        let text = self.text(text);
                        self.emit(at, Op::Constant(text))?;
                        count += 1;
                    }
                }
                self.emit(at, Op::Join(count))
            }
            What::Name(name) => self.read_name(at, name),
            What::List(items) => self.list(at, items),
            What::Object(entries) => self.object(at, entries),
            What::Function(function) => self.function(function, None, at),
            What::Unary(unary, value) => {
                self.value(value)?;
                if let (Unary::TypeOf, Some(last)) = (unary, self.making().ops.last_mut())
                    && let Op::GetGlobal(name) = *last
                {
                    *last = Op::FindGlobal(name);
                }
                self.emit(at, Op::Unary(*unary))
            }
            What::Delete(place) => {
                let target = self.target(place)?;
                if let Target::Member(name) = target {
                    self.emit(at, Op::Constant(name))?;
                }
                self.emit(at, Op::Delete)
            }
            What::Step {
                place,
                up,
                is_after,
            } => self.step(at, place, *up, *is_after, true),
            What::Chain { first, rest } => {
                self.value(first)?;
                for (binary, right) in rest {
                    self.value(right)?;
                    self.emit(right.at, Op::Binary(*binary))?;
                }
                Ok(())
            }
            What::Logic(logic, all) => {
                let mut ends = Vec::new();
                for (index, node) in all.iter().enumerate() {
                    self.value(node)?;
                    if index + 1 < all.len() {
                        ends.push(self.jump(node.at, logic_jump(*logic))?);
                    }
                }
                self.land_all(ends);
                Ok(())
            }
            What::Choice {
                branches,
                otherwise,
            } => {
                let mut ends = Vec::new();
                for (check, value) in branches {
                    let mut skips = Vec::new();
                    self.unless(check, &mut skips)?;
                    self.value(value)?;
                    ends.push(self.jump(value.at, Op::Jump(0))?);
                    self.land_all(skips);
                }
                self.value(otherwise)?;
                self.land_all(ends);
                Ok(())
            }
            What::Assign { place, with, value } => self.assign(at, place, *with, value, true),
            What::Links { first, links } => self.links(first, links),
            What::Comma(all) => {
                let Some((last, before)) = all.split_last() else {
                    return self.emit(at, Op::Undefined);
                };
                before.iter().try_for_each(|node| self.run(node))?;
                self.value(last)
            }
        }
    }

    fn number(&mut self, at: usize, number: f64) -> Done {
        let whole = number as i32;
        if f64::from(whole) == number && (whole != 0 || number.is_sign_positive()) {
            return self.emit(at, Op::Small(whole));
        }
        let place = self.constant(Value::Number(number));
        self.emit(at, Op::Constant(place))
    }

    /// Leaves a list of all items on the stack.
    fn list(&mut self, at: usize, items: &[Item]) -> Done {
        let is_spread = |item: &Item| matches!(item, Item::Spread(_));
        let before = items.iter().position(is_spread).unwrap_or(items.len());
        for item in &items[..before] {
            self.item(at, item)?;
        }
        self.emit(at, Op::List(before as u32))?;
        for item in &items[before..] {
            self.item(at, item)?;
            self.emit(
                at,
                if is_spread(item) {
                    Op::PushAll
                } else {
                    Op::Push
                },
            )?;
        }
        Ok(())
    }

    fn item(&mut self, at: usize, item: &Item) -> Done {
        match item {
            Item::Gap => self.emit(at, Op::Undefined),
            Item::One(node) | Item::Spread(node) => self.value(node),
        }
    }

    fn object(&mut self, at: usize, entries: &[Entry]) -> Done {
        self.emit(at, Op::Object)?;
        for entry in entries {
            match entry {
                Entry::One(Key::Name(name), node) => {
                    self.named_value(node, name)?;
                    let name = self.text(name);
                    self.emit(node.at, Op::Put(name))?;
                }
                Entry::One(Key::Computed(key), node) => {
                    self.value(key)?;
                    self.value(node)?;
                    self.emit(node.at, Op::PutKey)?;
                }
                Entry::Spread(node) => {
                    self.value(node)?;
                    self.emit(node.at, Op::PutAll)?;
                }
            }
        }
        Ok(())
    }

    fn assign(
        &mut self,
        at: usize,
        place: &Pattern,
        with: With,
        value: &Node,
        is_wanted: bool,
    ) -> Done {
        match (with, place) {
            (With::Nothing, Pattern::Name(_, name)) => {
                self.named_value(value, name)?;
                if is_wanted {
                    self.emit(at, Op::Double)?;
                }
                self.assign_name(at, name, false)
            }
            (With::Nothing, Pattern::Place(node)) => {
                let target = self.target(node)?;
                self.value(value)?;
                self.store(node, target, is_wanted)
            }
            (With::Nothing, _) => {
                self.value(value)?;
                let slot = self.hidden_slot(at)?;
                self.emit(at, Op::Set(slot))?;
                self.write(place, false, &mut |compiler| {
                    compiler.emit(at, Op::Get(slot))
                })?;
                if is_wanted {
                    self.emit(at, Op::Get(slot))?;
                }
                Ok(())
            }
            (With::Binary(binary), Pattern::Name(_, name)) => {
                self.read_name(at, name)?;
                self.value(value)?;
                self.emit(at, Op::Binary(binary))?;
                if is_wanted {
                    self.emit(at, Op::Double)?;
                }
                self.assign_name(at, name, false)
            }
            (With::Binary(binary), Pattern::Place(node)) => {
                let target = self.target(node)?;
                self.load(node, target)?;
                self.value(value)?;
                self.emit(at, Op::Binary(binary))?;
                self.store(node, target, is_wanted)
            }
            (With::Logic(logic), Pattern::Name(_, name)) => {
                self.read_name(at, name)?;
                let end = self.jump(at, logic_jump(logic))?;
                self.named_value(value, name)?;
                self.emit(at, Op::Double)?;
                self.assign_name(at, name, false)?;
                self.land(end);
                self.pop_unless(at, is_wanted)
            }
            (With::Logic(logic), Pattern::Place(node)) => {
                // Both ways have to leave the same on the stack, so the object
                // waits in slots.
                let target = self.target(node)?;
                let (object, key) = (self.hidden_slot(at)?, self.hidden_slot(at)?);
                let has_key = matches!(target, Target::Index);
                if has_key {
                    self.emit(at, Op::Set(key))?;
                }
                self.emit(at, Op::Set(object))?;
                for _ in 0..2 {
                    self.emit(at, Op::Get(object))?;
                    if has_key {
                        self.emit(at, Op::Get(key))?;
                    }
                }
                self.emit(
                    at,
                    match target {
                        Target::Member(name) => Op::Member(name),
                        Target::Index => Op::Index,
                    },
                )?;
                let end = self.jump(at, logic_jump(logic))?;
                self.value(value)?;
                self.store(node, target, true)?;
                let done = self.jump(at, Op::Jump(0))?;
                self.land(end);
                let result = self.hidden_slot(at)?;
                self.emit(at, Op::Set(result))?;
                self.emit(at, Op::Pop)?;
                if has_key {
                    self.emit(at, Op::Pop)?;
                }
                self.emit(at, Op::Get(result))?;
                self.land(done);
                self.pop_unless(at, is_wanted)
            }
            _ => Err(self.problem(at, "Only = can write to several places.")),
        }
    }

    fn pop_unless(&mut self, at: usize, is_wanted: bool) -> Done {
        if is_wanted {
            return Ok(());
        }
        self.emit(at, Op::Pop)
    }

    fn step(&mut self, at: usize, place: &Node, up: bool, is_after: bool, is_wanted: bool) -> Done {
        let binary = if up { Binary::Add } else { Binary::Subtract };
        let is_before_wanted = is_after && is_wanted;
        if let What::Name(name) = &place.what {
            self.read_name(at, name)?;
            if !is_wanted
                && let Some(last) = self.making().ops.last_mut()
                && let Op::Get(slot) = *last
            {
                *last = Op::Count { up, slot };
                // Refuses constants.
                self.assign_name(at, name, false)?;
                let making = self.making();
                making.ops.pop();
                making.lines.pop();
                return Ok(());
            }
            self.emit(at, Op::Number)?;
            if is_before_wanted {
                self.emit(at, Op::Double)?;
            }
            self.emit(at, Op::Small(1))?;
            self.emit(at, Op::Binary(binary))?;
            if is_wanted && !is_after {
                self.emit(at, Op::Double)?;
            }
            return self.assign_name(at, name, false);
        }
        let target = self.target(place)?;
        self.load(place, target)?;
        self.emit(at, Op::Number)?;
        let before = self.hidden_slot(at)?;
        if is_before_wanted {
            self.emit(at, Op::Set(before))?;
            self.emit(at, Op::Get(before))?;
        }
        self.emit(at, Op::Small(1))?;
        self.emit(at, Op::Binary(binary))?;
        self.store(place, target, is_wanted && !is_after)?;
        if is_before_wanted {
            self.emit(at, Op::Get(before))?;
        }
        Ok(())
    }

    /// A value with everything behind it.
    pub(super) fn links(&mut self, first: &Node, links: &[Link]) -> Done {
        let mut ends = Vec::new();
        let mut rest = self.built_in(first, links)?.unwrap_or(links);
        while let Some((link, after)) = rest.split_first() {
            rest = after;
            if link.is_optional {
                ends.push(self.jump(link.at, Op::ChainJump(0))?);
            }
            match &link.what {
                Step::Name(name) => {
                    let place = self.text(name);
                    if let Some((call, after)) = after.split_first()
                        && let Step::Call(arguments) = &call.what
                        && !call.is_optional
                    {
                        rest = after;
                        let count = self.arguments(call.at, arguments)?;
                        self.about(first.at, call.at);
                        self.emit(
                            link.at,
                            match count {
                                Some(count) => Op::CallMember { count, name: place },
                                None => Op::CallMemberList(place),
                            },
                        )?;
                        continue;
                    }
                    self.about(first.at, link.at);
                    self.emit(link.at, Op::Member(place))?;
                }
                Step::Index(node) => {
                    self.value(node)?;
                    self.about(first.at, link.at);
                    self.emit(link.at, Op::Index)?;
                }
                Step::Call(arguments) => {
                    let count = self.arguments(link.at, arguments)?;
                    self.about(first.at, link.at);
                    self.emit(
                        link.at,
                        match count {
                            Some(count) => Op::Call(count.into()),
                            None => Op::CallList,
                        },
                    )?;
                }
            }
        }
        self.land_all(ends);
        Ok(())
    }

    /// Leaves the arguments on the stack, or one list if some are spread.
    fn arguments(&mut self, at: usize, arguments: &[Item]) -> Result<Option<u16>, crate::Problem> {
        let is_plain = arguments.iter().all(|item| matches!(item, Item::One(_)));
        if !is_plain || arguments.len() > 250 {
            self.list(at, arguments)?;
            return Ok(None);
        }
        for item in arguments {
            self.item(at, item)?;
        }
        Ok(Some(arguments.len() as u16))
    }

    /// The first value and maybe links that lead into something of the
    /// language, such as `Math.floor(…)`. Returns the links that are left.
    fn built_in<'l>(
        &mut self,
        first: &Node,
        links: &'l [Link],
    ) -> Result<Option<&'l [Link]>, crate::Problem> {
        if let What::Name(name) = &first.what
            && self.is_built_in(name)
            && let Some(value) = built_in::global(name)
        {
            let (value, rest) = match links {
                [
                    Link {
                        what: Step::Name(member),
                        at,
                        ..
                    },
                    rest @ ..,
                ] => {
                    let Some(value) = built_in::member(&value, member) else {
                        let text = format!("{name}.{member} is not there.");
                        return Err(self.problem(*at, text));
                    };
                    (value, rest)
                }
                _ => (value, links),
            };
            if let [
                Link {
                    what: Step::Call(arguments),
                    is_optional: false,
                    at,
                },
                after @ ..,
            ] = rest
                && let Some(function) = built_in::called(&value)
                && arguments.iter().all(|item| matches!(item, Item::One(_)))
                && arguments.len() < 250
                && let Some(count) = self.arguments(*at, arguments)?
            {
                let function = Value::Function(Function(Callable::BuiltIn(function)));
                let function = self.constant(function);
                self.emit(first.at, Op::CallBuiltIn { count, function })?;
                return Ok(Some(after));
            }
            let place = self.constant(value);
            self.emit(first.at, Op::Constant(place))?;
            return Ok(Some(rest));
        }
        self.value(first)?;
        Ok(None)
    }
}

fn logic_jump(logic: Logic) -> Op {
    match logic {
        Logic::And => Op::AndJump(0),
        Logic::Or => Op::OrJump(0),
        Logic::Else => Op::ElseJump(0),
    }
}
