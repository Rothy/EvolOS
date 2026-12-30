//! Adds the groups that EvolOS watches: if one of their contacts is open, a person hears of
//! it.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{KnownGroup, Member, Tells, ThingKind, Watched};

use super::{
    kind::Kind,
    model::{At, End, Key, Model, NewPath, Source, State, Text},
    sensors::you,
    words as net_words,
};
use crate::{
    groups::{Part, words},
    state::Automation,
};

pub(super) fn add(model: &mut Model, all: &Automation) {
    for (number, known) in all.groups.all() {
        let tells = known.group.tells.filter(|tells| *tells != Tells::Never);
        let Some(tells) = tells.filter(|_| all.is_group_in_net(known)) else {
            continue;
        };
        if let Watched::Away { since } = known.watched {
            model.add_away(since);
        }
        model.add(path(all, number, known, tells));
    }
}

impl Automation {
    /// Whether anything in the group is in the open net.
    pub(super) fn is_group_in_net(&self, known: &KnownGroup) -> bool {
        known.group.members.iter().any(|member| match member {
            Member::Thing(id) => self.nets.has(&id.owner),
            Member::Device(owner) => self.nets.has(owner),
        })
    }
}

fn path(all: &Automation, number: u32, known: &KnownGroup, tells: Tells) -> NewPath {
    let state = match known.watched {
        Watched::Alert { .. } => State::Wrong {
            should: words::CLOSED.to_lowercase(),
            is: words::OPEN.to_lowercase(),
        },
        Watched::Silent { since } => State::NotReached { since },
        Watched::Gone => State::Incomplete,
        // If no device is reached, the net says it once.
        _ => State::Works,
    };
    let mut rooms: Vec<Option<String>> = Vec::new();
    for part in all.parts_of(&known.group.members) {
        if let Part::Thing(_, one) = part
            && one.kind == ThingKind::Contact
            && !rooms.iter().any(|room| room.as_deref() == one.room())
        {
            rooms.push(one.room().map(Into::into));
        }
    }
    let name = known.group.name.clone();
    NewPath {
        source: Source::Group(number),
        start: End::new(Key::Watch(number), Kind::Contacts, name),
        effect: you(),
        state,
        at: At::Start,
        words: [net_words::watches(tells).into(), net_words::TELLS.into()],
        text: Text::Whole(words::plan(tells, &known.group.name)),
        from: rooms,
        to: Vec::new(),
    }
}
