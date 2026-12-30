//! Adds the groups that EvolOS watches to the net. Each is one node. Only the one that a
//! person has opened shows its members.

use evolos_protocol::{KnownGroup, Tells, ThingKind, Watched};

use super::{
    model::{Does, Link, Net, Node, Start, State, What},
    sensors::add_away,
    words::{CLOSED, OPEN, YOU, YOUR_SCREEN, things},
};
use crate::{
    cards::value,
    groups::{Known, Part, room_of_all, value_name, words},
    state::Automation,
    words::{full_name, state_name},
};

pub(super) fn add(net: &mut Net, all: &Automation, opened: Option<u32>) {
    // Everything keeps its place, so they stand in the order of their numbers.
    for (number, known) in all.groups.all() {
        let Some((tells, start)) = known
            .group
            .tells
            .and_then(|tells| Some((tells, words::start(tells)?)))
        else {
            continue;
        };
        let group = add_group(net, all, (number, known), (tells, start));
        if opened == Some(number) {
            add_members(net, all, known, group);
        }
    }
}

fn add_group(
    net: &mut Net,
    all: &Automation,
    (number, known): (u32, &KnownGroup),
    (tells, start): (Tells, &str),
) -> u32 {
    let how = all.how(&known.group);
    if let Watched::Away { since } = known.watched {
        add_away(net, since);
    }
    let state = match known.watched {
        Watched::Alert { .. } => State::Wrong {
            should: CLOSED.into(),
            is: OPEN.into(),
        },
        Watched::Silent { since } => State::NotReached { since: Some(since) },
        Watched::Gone => State::Incomplete,
        // If no device is reached, the net says it once.
        _ => State::Works,
    };
    let parts = all.parts_of(&known.group.members);
    let start = net.add(Node::new(
        What::Start(Start::OfGroup {
            group: number,
            what: start.into(),
        }),
        "",
    ));
    let group = net.add(Node {
        about: things(how.count()),
        value: how.short(),
        room: room_of_all(&parts).map(Into::into),
        state,
        ..Node::new(What::Group(number), &known.group.name)
    });
    let you = net.add(Node {
        about: YOUR_SCREEN.into(),
        ..Node::new(What::Person(0), YOU)
    });
    for (from, does, to) in [(start, Does::In, group), (group, Does::Tells, you)] {
        net.link(Link {
            sentence: words::plan(tells, &known.group.name),
            ..Link::new(from, does, to)
        });
    }
    group
}

fn add_members(net: &mut Net, all: &Automation, known: &KnownGroup, group: u32) {
    let how = all.how(&known.group);
    let contacts = how.contacts.iter();
    let outputs = how.outputs.iter();
    let reads = |one: Known, kind: ThingKind| match one {
        Known::Yes(is_open) if kind == ThingKind::Contact && how.watches => {
            let text = if is_open { words::OPEN } else { words::CLOSED };
            (text, State::Works)
        }
        Known::Yes(on) => (state_name(on), State::Works),
        Known::NotReached => ("", State::NotReached { since: None }),
        Known::NotMeasured => ("", State::Unsure),
    };
    for (one, number, thing) in contacts.chain(outputs) {
        let (value, state) = reads(*one, thing.kind);
        let node = Node {
            about: thing.room().unwrap_or(thing.from()).into(),
            value: value.into(),
            room: thing.room().map(Into::into),
            state,
            ..Node::new(What::Member(*number), thing.name())
        };
        let name = full_name(thing);
        add_member(net, node, &name, (group, &known.group.name));
    }
    for part in all.parts_of(&known.group.members) {
        if let Part::Value(number, sensor) = part {
            // If it has an automation of its own, it is there already.
            let node = Node {
                about: sensor.room.as_ref().unwrap_or(&sensor.from).clone(),
                value: value(sensor),
                room: sensor.room.clone(),
                ..Node::new(What::Thing(number), &sensor.what)
            };
            let name = value_name(sensor);
            add_member(net, node, &name, (group, &known.group.name));
        }
    }
}

fn add_member(net: &mut Net, node: Node, name: &str, (group, group_name): (u32, &str)) {
    let member = net.add(node);
    net.link(Link {
        sentence: words::belongs(name, group_name),
        ..Link::new(member, Does::BelongsTo, group)
    });
}
