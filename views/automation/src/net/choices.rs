//! What a person can choose for a part of an automation: only what is in the open net,
//! room by room, and the chosen room first.

use alloc::{string::String, vec::Vec};
use evolos_elements::names::{has_letters, in_order};
use evolos_protocol::{Harm, ThingKind};

use super::{draft::Draft, kind::Kind, sentence::Part, words};
use crate::{groups::Part as Member, state::Automation, things::Kept};

/// With more rows, there is a search.
const FEW: usize = 12;

/// The numbers are those of this view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Title(String),
    /// The person, who wants to hear of it.
    You,
    Group(u32),
    Thing(u32),
    Value(u32),
}

/// Why an output does not switch by itself. A person can change both.
pub(super) fn why_not(one: &Kept) -> Option<&'static str> {
    if one.harm != Harm::Harmless {
        return Some(words::MAY_HARM);
    }
    (!one.may_switch).then_some(words::MAY_NOT)
}

impl Automation {
    /// What the open part of the draft offers. Parts without a list have no rows.
    pub(super) fn rows_of(&self, draft: &Draft) -> Vec<Row> {
        let text = draft.search.text();
        let words: Vec<&str> = text.split_whitespace().collect();
        let fits = |texts: &[&str]| {
            let has = |word: &&str| texts.iter().any(|text| has_letters(text, word));
            words.iter().all(has)
        };
        let mut rows = Vec::new();
        let kind = match (draft.open, draft.begins) {
            (Some(Part::Start), Some(Kind::Contacts)) => ThingKind::Contact,
            (Some(Part::Start), Some(Kind::Values)) => {
                self.add_values(&mut rows, &fits);
                return rows;
            }
            (Some(Part::Target), _) => {
                if fits(&[words::TELL_ME, words::YOU]) {
                    rows.push(Row::You);
                }
                self.add_groups(&mut rows, &fits);
                ThingKind::Output
            }
            _ => return rows,
        };
        // They stand room by room already.
        let mut found: Vec<(Option<&str>, Row)> = Vec::new();
        let ids: alloc::collections::BTreeSet<u32> = {
            let own = self.things.with_ids();
            let own = own.filter(|(id, _, one)| one.kind == kind && self.nets.has(&id.owner));
            own.map(|(_, number, _)| number).collect()
        };
        for (number, one) in self.things.sorted() {
            if ids.contains(&number) && fits(&one.texts()) {
                found.push((one.room(), Row::Thing(number)));
            }
        }
        self.add_rooms(&mut rows, found);
        rows
    }

    fn add_groups(&self, rows: &mut Vec<Row>, fits: &impl Fn(&[&str]) -> bool) {
        let groups = self.groups.sorted(&[]).into_iter().filter(|(_, known)| {
            let has_output = |part: &Member| match part {
                Member::Thing(_, one) => one.kind == ThingKind::Output,
                _ => false,
            };
            self.is_group_in_net(known)
                && fits(&[&known.group.name])
                && self.parts_of(&known.group.members).iter().any(has_output)
        });
        let groups: Vec<Row> = groups.map(|(number, _)| Row::Group(number)).collect();
        if !groups.is_empty() {
            rows.push(Row::Title(words::GROUPS.into()));
            rows.extend(groups);
        }
    }

    fn add_values(&self, rows: &mut Vec<Row>, fits: &impl Fn(&[&str]) -> bool) {
        let all = self.sensors.all().filter(|(_, one)| {
            let room = one.room.as_deref().unwrap_or_default();
            self.nets.has(&one.id.owner) && fits(&[&one.what, &one.from, room])
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by(|(_, one), (_, two)| {
            let rooms = match (&one.room, &two.room) {
                (Some(one), Some(two)) => in_order(one, two),
                (one, two) => two.is_some().cmp(&one.is_some()),
            };
            rooms.then_with(|| in_order(&one.what, &two.what))
        });
        let found = all.into_iter();
        let found = found.map(|(number, one)| (one.room.as_deref(), Row::Value(number)));
        self.add_rooms(rows, found.collect());
    }

    /// The room that a person has chosen in the net comes first.
    fn add_rooms(&self, rows: &mut Vec<Row>, mut found: Vec<(Option<&str>, Row)>) {
        let model = &self.net.model;
        let chosen = self.net.place.as_ref().and_then(|key| model.place(key));
        found.sort_by_key(|(room, _)| Some(model.place_of(*room)) != chosen);
        let mut last = None;
        for (room, row) in found {
            let room = room.filter(|room| !room.is_empty());
            let place = model.place_of(room);
            if last != Some(place) {
                last = Some(place);
                rows.push(Row::Title(room.unwrap_or(words::NO_ROOM).into()));
            }
            rows.push(row);
        }
    }

    /// So many that a person searches rather than reads.
    pub(super) fn needs_search(draft: &Draft) -> bool {
        let rows = draft.rows.as_ref().map_or(0, Vec::len);
        rows > FEW || !draft.search.is_blank()
    }
}
