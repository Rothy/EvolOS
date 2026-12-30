//! Adds the sensors that a person gave a purpose. Each of them is an automation: a value
//! that is wrong for its place, and somebody who hears of it.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{Limit, Sensor, Side, Watched};

use super::{
    kind::Kind,
    model::{At, End, Key, Model, NewPath, Source, State, Text},
    words,
};
use crate::{
    cards::{name, number, plan, value},
    state::Automation,
};

pub(super) fn add(model: &mut Model, all: &Automation) {
    for (number, sensor) in all.sensors.all() {
        let Some(limit) = sensor.limit.filter(|_| all.nets.has(&sensor.id.owner)) else {
            continue;
        };
        if let Watched::Away { since } = sensor.watched {
            model.add_away(since);
        }
        model.add(path(number, sensor, limit));
    }
}

fn path(source: u32, sensor: &Sensor, limit: Limit) -> NewPath {
    let at = format!("{} {}", number(limit.at), sensor.unit);
    let above = match limit.side {
        Side::Above => words::above(&at),
        Side::Below => words::below(&at),
    };
    let what_for = sensor.what_for.map_or("", name);
    let key = Key::Value(sensor.id.clone(), limit.side, limit.at);
    let start = End {
        about: format!("{what_for}, {}", sensor.from),
        ..End::new(key, Kind::Values, above)
    };
    let state = match state(sensor, limit) {
        State::Works if sensor.is_quiet => State::Quiet,
        state => state,
    };
    NewPath {
        source: Source::Sensor(source),
        start,
        effect: you(),
        state,
        at: At::Start,
        words: [what_for.into(), words::TELLS.into()],
        text: Text::Whole(plan(sensor).unwrap_or_default()),
        from: Vec::from([sensor.room.clone().filter(|room| !room.is_empty())]),
        to: Vec::new(),
    }
}

/// The person who hears of something.
pub(super) fn you() -> End {
    End::new(Key::You, Kind::You, words::YOU.into())
}

fn state(sensor: &Sensor, limit: Limit) -> State {
    match sensor.watched {
        // If no device is reached, the net says it once.
        Watched::Well | Watched::Beyond { .. } | Watched::Away { .. } => State::Works,
        Watched::New | Watched::Settling { .. } => State::NotBegun,
        Watched::Alert { .. } => State::Wrong {
            should: should(limit, &sensor.unit),
            is: value(sensor),
        },
        Watched::Silent { since } => State::NotReached { since },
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
