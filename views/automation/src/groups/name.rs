//! Suggests a name for a group, so that nobody has to type.

use alloc::string::String;
use evolos_elements::names::{has_letters, same_letters};
use evolos_protocol::{MAX_GROUP_NAME, Member, ThingKind};

use super::{Part, cut, steps::is_same_name, words};
use crate::{state::Automation, things::Kept};

/// What people call such a thing, also in the languages of those who use EvolOS.
const WINDOW: &[&str] = &["window", "fenster"];
const DOOR: &[&str] = &["door", "tür", "tuer"];
/// These have the letters of a door in them.
const NO_DOOR: &[&str] = &["indoor", "outdoor", "doorbell"];
pub(crate) const LIGHT: &[&str] = &["light", "lamp", "bulb", "licht", "leuchte"];

/// What all things of a group are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Windows,
    Doors,
    WindowsAndDoors,
    Lights,
    Outputs,
    Temperatures,
    Other,
}

pub(crate) fn has_one_of(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| has_letters(text, word))
}

/// The name says more than the description, which can be "left of the door".
fn sort_of(one: &Kept) -> Sort {
    let is_output = one.kind == ThingKind::Output;
    for text in [one.name(), one.about()] {
        let found = if is_output {
            has_one_of(text, LIGHT).then_some(Sort::Lights)
        } else if has_one_of(text, WINDOW) {
            Some(Sort::Windows)
        } else {
            let is_door = has_one_of(text, DOOR) && !has_one_of(text, NO_DOOR);
            is_door.then_some(Sort::Doors)
        };
        if let Some(found) = found {
            return found;
        }
    }
    if is_output {
        Sort::Outputs
    } else {
        Sort::Other
    }
}

/// What two things are together.
fn both(one: Sort, other: Sort) -> Sort {
    use Sort::*;
    match (one, other) {
        (one, other) if one == other => one,
        (Windows | Doors | WindowsAndDoors, Windows | Doors | WindowsAndDoors) => WindowsAndDoors,
        (Lights | Outputs, Lights | Outputs) => Outputs,
        _ => Other,
    }
}

/// What these contacts are, for the words of an alert.
pub(crate) fn sort_of_contacts<'a>(all: impl Iterator<Item = &'a Kept>) -> Sort {
    all.map(sort_of).reduce(both).unwrap_or(Sort::Other)
}

impl Automation {
    /// From what is selected, and no other group has it.
    pub(super) fn suggest_name(
        &self,
        of: Option<u32>,
        members: &[Member],
        parts: &[Part],
    ) -> String {
        let mut sorts = parts.iter().filter_map(|part| match part {
            Part::Thing(_, one) => Some(sort_of(one)),
            Part::Value(_, one) if one.what == words::TEMPERATURE => Some(Sort::Temperatures),
            Part::Value(..) => Some(Sort::Other),
            Part::Missing(_) => None,
        });
        let sort = sorts.next().map(|first| sorts.fold(first, both));
        let Some(sort) = sort else {
            return String::new();
        };
        let device = match members {
            // Nothing says more about a whole device than its own name.
            [Member::Device(owner)] => {
                let thing = self.things.of(*owner).next().map(|(_, one)| one.from());
                let value = || self.sensors.of(*owner).next();
                thing.or_else(|| value().map(|(_, one)| one.from.as_str()))
            }
            _ => None,
        };
        let name = match (device, room_of_all(parts)) {
            (Some(device), _) if !device.is_empty() => device.into(),
            (_, Some(room)) => words::name_in_room(sort, room),
            _ => words::name_of(sort).into(),
        };
        self.free_name(of, &name)
    }

    /// The same name with a number if another group has it.
    fn free_name(&self, of: Option<u32>, name: &str) -> String {
        /// For a space and a number.
        const NUMBER: usize = 4;
        let is_taken = |name: &str| {
            let mut others = self.groups.all().filter(|(number, _)| Some(*number) != of);
            others.any(|(_, known)| is_same_name(&known.group.name, name))
        };
        let whole = cut(name, MAX_GROUP_NAME);
        if !is_taken(&whole) {
            return whole;
        }
        let name = cut(name, MAX_GROUP_NAME - NUMBER);
        let mut numbers = (2..).map(|number| words::name_with_number(&name, number));
        // There are at most 50 groups, so one is free.
        numbers.find(|name| !is_taken(name)).unwrap_or(whole)
    }
}

/// The room in which all of them are.
pub(crate) fn room_of_all<'a>(parts: &[Part<'a>]) -> Option<&'a str> {
    let rooms = parts.iter().filter_map(|part| match part {
        Part::Thing(_, one) => Some(one.room()),
        Part::Value(_, one) => Some(one.room.as_deref().filter(|room| !room.is_empty())),
        Part::Missing(_) => None,
    });
    let mut rooms = rooms;
    let first = rooms.next()??;
    let is_same = |room: Option<&str>| room.is_some_and(|room| same_letters(first, room).is_eq());
    rooms.all(is_same).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::{Sort::*, *};

    #[test]
    fn two_sorts_are_what_both_are() {
        for (one, other, wanted) in [
            (Windows, Windows, Windows),
            (Windows, Doors, WindowsAndDoors),
            (WindowsAndDoors, Doors, WindowsAndDoors),
            (Lights, Outputs, Outputs),
            (Lights, Windows, Other),
            (Temperatures, Temperatures, Temperatures),
            (Temperatures, Lights, Other),
        ] {
            assert_eq!(both(one, other), wanted);
            assert_eq!(both(other, one), wanted);
        }
    }
}
