//! The sentence that can be read from the other side of the room. It says only what was
//! measured: what is not known is never called off or closed.

use alloc::{string::String, vec::Vec};
use evolos_protocol::DevicesState;

use super::{Here, Is, words};
use crate::{
    groups::{Known, Sort, sort_of_contacts},
    net::{paths::Names, words::capital},
    state::Automation,
};

/// Things of one kind: which ones are on or open, and about how many that is known.
struct Count<'a> {
    on: Vec<&'a Here<'a>>,
    known: usize,
    all: usize,
}

fn count<'a>(all: &'a [Here<'a>], is_it: impl Fn(&Here) -> bool) -> Count<'a> {
    let mut count = Count {
        on: Vec::new(),
        known: 0,
        all: 0,
    };
    for one in all.iter().filter(|one| is_it(one)) {
        count.all += 1;
        count.known += usize::from(matches!(one.known, Known::Yes(_)));
        if one.is_on() {
            count.on.push(one);
        }
    }
    count
}

fn is_opening(one: &Here) -> bool {
    matches!(one.fixed.is, Is::Opening { .. })
}

fn sort_of<'a>(all: impl Iterator<Item = &'a Here<'a>>) -> Sort {
    sort_of_contacts(all.map(|one| one.one))
}

impl Automation {
    /// What is wrong or not known comes first, then light, then the rest, then windows and
    /// doors. Whoever reads that something is off or closed gets up for nothing else, so each
    /// gap in it has to be said before.
    pub(super) fn say_now(&self, all: &[Here], has_values: bool) -> String {
        // Only one alone is named.
        let first = |of: &Count| match of.on[..] {
            [one] => capital(&Names::new(self).of(one.one)),
            _ => String::new(),
        };
        let mut said: Vec<String> = Vec::new();

        let away = all.iter().filter(|one| one.known == Known::NotReached);
        let mut away: Vec<(&[u8; 16], &str)> =
            away.map(|one| (&one.fixed.owner, one.one.from())).collect();
        away.sort_unstable();
        away.dedup_by_key(|(owner, _)| *owner);
        if let Some((_, from)) = away.first() {
            said.push(words::not_reached(away.len(), from));
        }

        let of_state = all.iter().filter(|one| one.fixed.is != Is::Contact);
        let not_known: Vec<&Here> = of_state
            .clone()
            .filter(|one| one.known == Known::NotMeasured)
            .collect();
        match not_known[..] {
            [] => {}
            [one] => said.push(words::not_known(1, &capital(&Names::new(self).of(one.one)))),
            _ if not_known.len() == of_state.count() => said.push(words::NOBODY_KNOWS.into()),
            _ => said.push(words::not_known(not_known.len(), "")),
        }
        // What is not shown can be another way.
        let is_part = self.sees_a_part();
        let has_less = is_part || self.sees_some_kinds();
        // Something that is not even in the list can be on.
        let has_all = self.devices == DevicesState::Active && !self.things.has_ignored;

        let lamps = count(all, |one| one.fixed.is == Is::Lamp);
        match lamps.on.len() {
            0 if lamps.known == 0 || !has_all => {}
            0 => {
                let is_all = lamps.known == lamps.all;
                said.push(words::lamps_off(lamps.all, is_all, is_part).into());
            }
            count => said.push(words::lamps_on(count, &first(&lamps), is_part)),
        }

        let others = count(all, |one| one.fixed.is == Is::Output);
        match others.on.len() {
            0 if has_all && lamps.all == 0 && others.known > 0 && others.known == others.all => {
                said.push(words::nothing_on(has_less).into());
            }
            0 => {}
            count => {
                let has_lamps = !lamps.on.is_empty();
                // Nobody has said anything about the lamps that are not shown.
                let is_here = is_part || lamps.all == 0 && has_less;
                said.push(words::others_on(count, &first(&others), has_lamps, is_here));
            }
        }

        let openings = count(all, is_opening);
        match openings.on.len() {
            0 if openings.known == 0 || !has_all => {}
            0 => {
                let sort = sort_of(all.iter().filter(|one| is_opening(one)));
                let is_all = openings.known == openings.all;
                let is_here = is_part || !is_all && has_less;
                said.push(words::closed(sort, openings.all, is_all, is_here).into());
            }
            count => {
                let sort = sort_of(openings.on.iter().copied());
                said.push(words::open(sort, count, &first(&openings), is_part));
            }
        }

        if said.is_empty() {
            let text = match (has_values, all.is_empty()) {
                (true, _) => words::MEASURED,
                (_, false) => words::NOBODY_KNOWS,
                (_, true) if self.sees_some_kinds() => words::NOTHING_IN_SIGHT,
                (_, true) => words::NOTHING,
            };
            said.push(text.into());
        }
        said.join(" ")
    }
}
