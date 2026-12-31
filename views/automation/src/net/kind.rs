//! What kind of start or effect something is, for the filters. Nobody tells EvolOS what is
//! connected to an output, so only a clear word in its name counts.

use evolos_protocol::ThingKind;

use crate::{
    groups::{LIGHT, has_one_of},
    things::Kept,
};

/// The first three start something, the others are what happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Times,
    Contacts,
    Values,
    Light,
    Heat,
    Blinds,
    Water,
    Other,
    /// A person hears of it.
    You,
}

/// What people call these things, also in the languages of those who use EvolOS.
const WORDS: [(Kind, &[&str]); 4] = [
    (Kind::Light, LIGHT),
    (Kind::Heat, &["heat", "radiator", "heizung", "heizkörper"]),
    (
        Kind::Blinds,
        &["blind", "shutter", "curtain", "rollladen", "jalousie"],
    ),
    (
        Kind::Water,
        &["pump", "valve", "sprinkler", "water", "ventil", "wasser"],
    ),
];

/// The name says more than the description. A heat pump could be two kinds, so it is
/// neither.
pub(super) fn of_output(one: &Kept) -> Kind {
    if one.kind != ThingKind::Output {
        return Kind::Other;
    }
    for text in [one.name(), one.about()] {
        let mut found = WORDS.iter().filter(|(_, words)| has_one_of(text, words));
        match (found.next(), found.next()) {
            (Some((kind, _)), None) => return *kind,
            (Some(_), Some(_)) => return Kind::Other,
            _ => {}
        }
    }
    Kind::Other
}

/// The kind of several things that a person uses as one.
pub(super) fn of_all(all: impl IntoIterator<Item = Kind>) -> Kind {
    let mut all = all.into_iter();
    let first = all.next();
    first
        .filter(|first| all.all(|one| one == *first))
        .unwrap_or(Kind::Other)
}
