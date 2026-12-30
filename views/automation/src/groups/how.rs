//! How it goes with a group. It follows from what its members measured, so it is never
//! old, and it says what nobody knows.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Group, Member, Sensor, ThingKind, Watched};

use super::{
    name::{Sort, sort_of_contacts},
    whole_devices, words,
    words::Since,
};
use crate::{
    cards::number,
    state::Automation,
    things::Kept,
    words::{full_name, plain},
};

/// A contact that was not measured for so long is no closed window.
const OLD: Duration = Duration::from_secs(30 * 60);
/// What this view heard so much later than Automation is the same.
const LATE: Duration = Duration::from_secs(60);
/// So many are named, the others are counted.
const NAMED: usize = 3;
/// So many kinds of values are told on one line.
const KINDS: usize = 3;

/// Something that belongs to a group.
#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    Thing(u32, &'a Kept),
    Value(u32, &'a Sensor),
    /// Nobody has heard of it, or its device was removed.
    Missing(&'a Member),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    /// On, or open if EvolOS knows that it is a window or a door.
    Yes(bool),
    NotReached,
    NotMeasured,
}

/// The members of a group, sorted by what they are.
pub(crate) struct How<'a> {
    /// The contacts are windows or doors.
    pub watches: bool,
    pub contacts: Vec<(Known, u32, &'a Kept)>,
    pub outputs: Vec<(Known, u32, &'a Kept)>,
    pub values: Vec<(bool, &'a Sensor)>,
    pub missing: usize,
}

impl Automation {
    /// Each thing once, also if its whole device is in the group. One that is gone is
    /// missing even then, as for Automation.
    pub(crate) fn parts_of<'a>(&'a self, members: &'a [Member]) -> Vec<Part<'a>> {
        let whole = whole_devices(members);
        let mut parts = Vec::new();
        for member in members {
            let count = parts.len();
            match member {
                Member::Thing(id) if whole.contains(&id.owner) && self.exists(member) => {
                    continue;
                }
                Member::Thing(id) => {
                    let thing = self.things.find(id);
                    parts.extend(thing.map(|(number, one)| Part::Thing(number, one)));
                    if thing.is_none() {
                        let value = self.sensors.find(id);
                        parts.extend(value.map(|(number, one)| Part::Value(number, one)));
                    }
                }
                Member::Device(owner) => {
                    let things = self.things.of(*owner);
                    parts.extend(things.map(|(number, one)| Part::Thing(number, one)));
                    let values = self.sensors.of(*owner);
                    parts.extend(values.map(|(number, one)| Part::Value(number, one)));
                }
            }
            if parts.len() == count {
                parts.push(Part::Missing(member));
            }
        }
        parts
    }

    pub(crate) fn how<'a>(&'a self, group: &'a Group) -> How<'a> {
        let parts = self.parts_of(&group.members);
        // Their names can say it before a person does.
        let are_windows = || {
            let contacts = parts.iter().filter_map(|part| match part {
                Part::Thing(_, one) if one.kind == ThingKind::Contact => Some(*one),
                _ => None,
            });
            let sort = sort_of_contacts(contacts);
            matches!(sort, Sort::Windows | Sort::Doors | Sort::WindowsAndDoors)
        };
        let mut how = How {
            watches: super::watches(group) || are_windows(),
            contacts: Vec::new(),
            outputs: Vec::new(),
            values: Vec::new(),
            missing: 0,
        };
        // Whether a contact is turned is asked for each of them.
        let turned: Vec<u32> = {
            let numbers = group.turned.iter();
            let numbers = numbers.filter_map(|id| self.things.number_of(id));
            let mut numbers: Vec<u32> = numbers.collect();
            numbers.sort_unstable();
            numbers
        };
        for part in parts {
            match part {
                Part::Thing(number, one) => {
                    let known = self.known(one);
                    if one.kind == ThingKind::Output {
                        how.outputs.push((known, number, one));
                        continue;
                    }
                    let is_turned = turned.binary_search(&number).is_ok();
                    let known = match known {
                        // As `Group::is_open` says.
                        Known::Yes(on) if how.watches => Known::Yes(on == is_turned),
                        known => known,
                    };
                    how.contacts.push((known, number, one));
                }
                Part::Value(_, one) => how.values.push((is_new(one), one)),
                Part::Missing(_) => how.missing += 1,
            }
        }
        how
    }

    /// What is known about a thing right now.
    pub(crate) fn known(&self, one: &Kept) -> Known {
        let is_old = |then: Duration| self.now.saturating_sub(then) >= OLD;
        match one.reported {
            _ if !one.is_reached => Known::NotReached,
            Some(_) if one.measured.is_some_and(is_old) => Known::NotMeasured,
            Some(on) => Known::Yes(on),
            None => Known::NotMeasured,
        }
    }

    /// The first ones of what is selected, for a person.
    pub(crate) fn names_of(&self, members: &[Member]) -> String {
        let selected = Group {
            name: String::new(),
            members: members.to_vec(),
            tells: None,
            turned: Vec::new(),
        };
        let how = self.how(&selected);
        let name = |member: &Member| match member {
            Member::Device(owner) => {
                let thing = self.things.of(*owner).next().map(|(_, one)| one.from());
                let value = || self.sensors.of(*owner).next();
                let from = thing.or_else(|| value().map(|(_, one)| one.from.as_str()));
                from.map_or_else(|| words::A_DEVICE.into(), words::all_of)
            }
            Member::Thing(id) => {
                let thing = self.things.find(id).map(|(_, one)| how.name_with_room(one));
                let value = || self.sensors.find(id).map(|(_, one)| value_name(one));
                thing
                    .or_else(value)
                    .unwrap_or_else(|| plain(&id.name).collect())
            }
        };
        let first: Vec<String> = members.iter().take(NAMED).map(name).collect();
        words::list(&first, members.len() - first.len())
    }
}

/// Whether this is what it measures now.
fn is_new(sensor: &Sensor) -> bool {
    let is_old = matches!(
        sensor.watched,
        Watched::Silent { .. } | Watched::Away { .. } | Watched::Unproven | Watched::Gone
    );
    sensor.thousandths.is_some() && !is_old
}

pub(crate) fn value_name(sensor: &Sensor) -> String {
    match sensor.from.as_str() {
        "" => sensor.what.clone(),
        from => format!("{} of {from}", sensor.what),
    }
}

impl How<'_> {
    pub fn count(&self) -> usize {
        self.contacts.len() + self.outputs.len() + self.values.len() + self.missing
    }

    fn contacts_that_are(&self, known: Known) -> Vec<&Kept> {
        let all = self.contacts.iter().filter(|(one, ..)| *one == known);
        all.map(|(_, _, one)| *one).collect()
    }

    /// The contacts that are open. Only if EvolOS knows what they are.
    pub fn open(&self) -> usize {
        let is_open = |(known, ..): &&(Known, u32, &Kept)| *known == Known::Yes(true);
        let all = self.contacts.iter().filter(is_open);
        if self.watches { all.count() } else { 0 }
    }

    /// Those that have been open for a while, as far as this view knows.
    pub fn open_since(&self, then: Duration) -> usize {
        let all = self.contacts.iter();
        let long = all.filter(|(known, _, one)| *known == Known::Yes(true) && one.since <= then);
        if self.watches { long.count() } else { 0 }
    }

    pub fn names_of_open(&self) -> String {
        self.names(&self.contacts_that_are(Known::Yes(true)))
    }

    /// The contacts of which nobody knows whether they are open.
    pub fn names_of_unknown(&self) -> String {
        let mut all = self.contacts_that_are(Known::NotReached);
        all.extend(self.contacts_that_are(Known::NotMeasured));
        self.names(&all)
    }

    /// A few names, by room if that says enough.
    pub fn names(&self, of: &[&Kept]) -> String {
        // The first ones in the order of the list. There can be thousands.
        let mut first: Vec<&Kept> = Vec::new();
        for one in of {
            let place = first.partition_point(|other| other.compare(0, one, 0).is_le());
            if place < NAMED {
                first.insert(place, one);
                first.truncate(NAMED);
            }
        }
        let names: Vec<String> = first.iter().map(|one| self.short_name(one)).collect();
        words::list(&names, of.len() - names.len())
    }

    /// The room says more to a person than the device, if it tells it apart.
    fn name_with_room(&self, one: &Kept) -> String {
        let mut all = self.contacts.iter().chain(&self.outputs);
        let is_same = |other: &Kept| other.name() == one.name() && other.is_in_room_of(one);
        let is_other = |other: &Kept| !core::ptr::eq(other, one);
        match one.room() {
            Some(room) if !all.any(|(_, _, other)| is_other(other) && is_same(other)) => {
                words::in_room(one.name(), room)
            }
            _ => full_name(one),
        }
    }

    /// The shortest name that tells it apart from the others.
    pub fn short_name(&self, one: &Kept) -> String {
        let all = || {
            let all = self.contacts.iter().chain(&self.outputs);
            all.map(|(_, _, other)| *other)
        };
        let is_like = |other: &&Kept| other.kind == one.kind;
        let is_other = |other: &&Kept| !core::ptr::eq(*other, one);
        let mut others = all().filter(is_like).filter(is_other);
        if let Some(room) = one.room()
            && !others.any(|other| other.is_in_room_of(one))
        {
            return room.into();
        }
        let mut others = all().filter(is_other);
        if others.any(|other| other.name() == one.name()) {
            full_name(one)
        } else {
            one.name().into()
        }
    }

    /// One sentence for each kind of thing. Empty if nothing is known.
    pub fn sentence(&self) -> String {
        let mut all: Vec<String> = Vec::new();
        let count = |all: &[(Known, u32, &Kept)], known| {
            let all = all.iter().filter(|(one, ..)| *one == known);
            all.count()
        };
        let is_complete = self.missing == 0;
        let whole = self.contacts.len();
        if whole > 0 {
            let on = count(&self.contacts, Known::Yes(true));
            let off = count(&self.contacts, Known::Yes(false));
            let names = self.names_of_open();
            all.extend(if self.watches {
                words::open(on, off, whole, is_complete, &names)
            } else {
                words::contacts(on, off, whole, is_complete, &names)
            });
        }
        let whole = self.outputs.len();
        if whole > 0 {
            let on = count(&self.outputs, Known::Yes(true));
            let off = count(&self.outputs, Known::Yes(false));
            let is_alone = self.contacts.is_empty();
            all.extend(words::outputs(on, off, whole, is_complete, is_alone));
        }
        all.extend(self.sentence_of_values());
        if self.count() == 0 {
            all.push(words::EMPTY.into());
        }
        all.join(" ")
    }

    /// How it goes with the contacts, without any names.
    pub fn short(&self) -> String {
        let count = |known| self.contacts_that_are(known).len();
        let (open, closed) = (count(Known::Yes(true)), count(Known::Yes(false)));
        let (whole, is_complete) = (self.contacts.len(), self.missing == 0);
        words::open(open, closed, whole, is_complete, "").unwrap_or_default()
    }

    /// Since when one is open, if that is still one that is known to be open. `then` and
    /// `ago` come from Automation, which also counts one that is not reached now.
    pub fn since<'t>(&self, then: Duration, ago: Option<&'t str>) -> Since<'t> {
        let mut contacts = self.contacts.iter();
        let is_sure = !self.has_unknown()
            || contacts.any(|(known, _, one)| {
                *known == Known::Yes(true) && one.since <= then.saturating_add(LATE)
            });
        match ago {
            _ if !is_sure => Since::NotKnown,
            Some(ago) => Since::For(ago),
            None => Since::Now,
        }
    }

    /// Whether there are contacts of which nobody knows how they are.
    pub fn has_unknown(&self) -> bool {
        let mut contacts = self.contacts.iter();
        contacts.any(|(known, ..)| !matches!(known, Known::Yes(_)))
    }

    /// The least and the most of each kind of value.
    fn sentence_of_values(&self) -> Option<String> {
        struct Kind<'a> {
            what: &'a str,
            unit: &'a str,
            ends: (i32, i32),
        }
        let mut kinds: Vec<Kind> = Vec::new();
        let mut more = 0;
        for (_, one) in self.values.iter().filter(|(is_new, _)| *is_new) {
            let value = one.thousandths?;
            let (what, unit) = (one.what.as_str(), one.unit.as_str());
            let mut all = kinds.iter();
            let place = all.position(|kind| (kind.what, kind.unit) == (what, unit));
            match place {
                Some(place) => {
                    let ends = &mut kinds[place].ends;
                    *ends = (ends.0.min(value), ends.1.max(value));
                }
                None if kinds.len() < KINDS => kinds.push(Kind {
                    what,
                    unit,
                    ends: (value, value),
                }),
                None => more += 1,
            }
        }
        kinds.sort_by_key(|kind| (kind.what != words::TEMPERATURE, kind.what));
        let is_alone = kinds.len() == 1 && kinds[0].what == words::TEMPERATURE;
        let texts = kinds.iter().map(|kind| {
            let (least, most) = (number(kind.ends.0), number(kind.ends.1));
            let range = words::range(&least, &most, kind.unit);
            if is_alone {
                range
            } else {
                words::value(kind.what, &range)
            }
        });
        let texts: Vec<String> = texts.collect();
        (!texts.is_empty()).then(|| words::values(&words::list(&texts, more)))
    }

    /// Which things are not reached and which are not measured.
    fn unknown(&self, of: &[&[(Known, u32, &Kept)]], has_names: bool) -> Vec<String> {
        let these = |known: Known| -> Vec<&Kept> {
            let all = of.iter().flat_map(|all| all.iter());
            let all = all.filter(|(one, ..)| *one == known);
            all.map(|(_, _, one)| *one).collect()
        };
        let names = |of: &[&Kept]| match has_names {
            true => self.names(of),
            false => String::new(),
        };
        let mut texts = Vec::new();
        let away = these(Known::NotReached);
        if !away.is_empty() {
            texts.push(words::not_reached(away.len(), &names(&away)));
        }
        let unknown = these(Known::NotMeasured);
        if !unknown.is_empty() {
            texts.push(words::not_measured(unknown.len(), &names(&unknown)));
        }
        texts
    }

    /// The contacts of which nobody knows whether they are open.
    pub fn doubt_of_contacts(&self) -> String {
        self.unknown(&[&self.contacts], true).join(" ")
    }

    /// What is not known, so that nobody takes silence for a good sign.
    pub fn doubt(&self, has_names: bool) -> String {
        let mut texts = self.unknown(&[&self.contacts, &self.outputs], has_names);
        let old = self.values.iter().filter(|(is_new, _)| !is_new);
        let old: Vec<&Sensor> = old.map(|(_, one)| *one).collect();
        if !old.is_empty() {
            let names = match has_names {
                true => {
                    let names = old.iter().take(NAMED).map(|one| value_name(one));
                    let names: Vec<String> = names.collect();
                    words::list(&names, old.len() - names.len())
                }
                false => String::new(),
            };
            texts.push(words::no_value(old.len(), &names));
        }
        if self.missing > 0 {
            texts.push(words::missing(self.missing));
        }
        texts.join(" ")
    }
}
