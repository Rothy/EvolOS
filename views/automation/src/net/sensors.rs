//! Makes a net from the sensors that a person gave a purpose. Each of them is an
//! automation: a value that is wrong for its place, and somebody who hears of it.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Limit, Sensor, Side, Watched};

use super::{
    model::{Addition, Away, Does, Link, Net, Node, Pause, Start, State, What},
    words::{YOU, YOUR_SCREEN},
};
use crate::{
    cards::{name, number, plan, value},
    sensors::Sensors,
};

pub(super) fn net(sensors: &Sensors) -> Net {
    let mut net = Net::default();
    let cards = sensors.cards(&[], |_, _| true);
    let mut all: Vec<(u32, &Sensor)> = cards.iter().filter_map(|card| card.main).collect();
    // The cards move with their state, and in the net everything keeps its place.
    all.sort_by_key(|(number, _)| *number);
    for (number, sensor) in all {
        if let Some(limit) = sensor.limit {
            add(&mut net, number, sensor, limit);
        }
    }
    net
}

fn add(net: &mut Net, source: u32, sensor: &Sensor, limit: Limit) {
    let state = state(sensor, limit);
    if let Watched::Away { since } = sensor.watched {
        add_away(net, since);
    }
    let at = format!("{} {}", number(limit.at), sensor.unit);
    let (limit_name, does) = match limit.side {
        Side::Above => (format!("Above {at}"), Does::TooWarm),
        Side::Below => (format!("Below {at}"), Does::TooCold),
    };
    let start = What::Start(Start::Value {
        source,
        limit: limit_name,
    });
    let thing = Node {
        about: sensor.from.clone(),
        value: value(sensor),
        room: sensor.room.clone(),
        state: state.clone(),
        ..Node::new(What::Thing(source), sensor.what_for.map_or("", name))
    };
    let you = Node {
        about: YOUR_SCREEN.into(),
        ..Node::new(What::Person(0), YOU)
    };
    let start = net.add(Node::new(start, ""));
    let thing = net.add(thing);
    let you = net.add(you);
    let sentence = plan(sensor).unwrap_or_default();
    let has_begun = state != State::Paused(Pause::NotBegun);
    let of_link = |is_quiet: bool| match (has_begun, is_quiet) {
        (false, _) => State::Paused(Pause::NotBegun),
        (true, true) => State::Paused(Pause::Quiet),
        (true, false) => State::Works,
    };
    net.link(Link {
        addition: Some(Addition::After(limit.lasts / 60)),
        state: of_link(false),
        sentence: sentence.clone(),
        ..Link::new(start, does, thing)
    });
    net.link(Link {
        state: of_link(sensor.is_quiet),
        sentence,
        ..Link::new(thing, Does::Tells, you)
    });
}

/// No device is reached. That is one cause, however many hear of it.
pub(super) fn add_away(net: &mut Net, since: Duration) {
    let own = net.away.iter_mut().find(|away| away.system.is_none());
    match own.map(|away| &mut away.since) {
        Some(Some(first)) => *first = since.min(*first),
        _ => net.away.push(Away {
            system: None,
            since: Some(since),
        }),
    }
}

fn state(sensor: &Sensor, limit: Limit) -> State {
    match sensor.watched {
        // If no device is reached, the net says it once.
        Watched::Well | Watched::Beyond { .. } | Watched::Away { .. } => State::Works,
        Watched::New | Watched::Settling { .. } => State::Paused(Pause::NotBegun),
        Watched::Alert { .. } => State::Wrong {
            should: should(limit, &sensor.unit),
            is: value(sensor),
        },
        Watched::Silent { since } => State::NotReached { since: Some(since) },
        Watched::Unproven => State::Unsure,
        Watched::Gone => State::Gone,
    }
}

fn should(limit: Limit, unit: &str) -> String {
    let at = number(limit.at);
    match limit.side {
        Side::Above => format!("below {at} {unit}"),
        Side::Below => format!("above {at} {unit}"),
    }
}
