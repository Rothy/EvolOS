//! Keeps the things in their order. A cell can send thousands of them, and its heap
//! gets slow with many small pieces, so each thing has one text, and a change
//! moves only one thing.

use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use core::{cmp::Ordering, time::Duration};
use evolos_elements::names::{in_order, same_letters};
use evolos_protocol::{ControlProblem, Harm, MAX_THINGS, Thing, ThingId, ThingKind};

use crate::words::plain;

/// In bytes. A name comes back with each wish, so a longer one is not cut. Its
/// thing is ignored.
const MAX_NAME: usize = 120;
/// Of all things together, in bytes. More than all real ones need.
pub(crate) const MAX_TEXTS: usize = 2 << 20;

/// What people read about a thing: name, description, origin and room.
#[derive(PartialEq, Eq)]
struct Texts {
    all: Box<str>,
    ends: [usize; 3],
}

impl Texts {
    fn new(thing: &Thing) -> Texts {
        let room = thing.room.as_deref().unwrap_or_default();
        let parts = [&thing.id.name, &thing.about, &thing.from, room];
        let mut all = String::with_capacity(parts.iter().map(|part| part.len()).sum());
        let ends = parts.map(|part| {
            all.extend(plain(part));
            all.len()
        });
        Texts {
            all: all.into_boxed_str(),
            ends: [ends[0], ends[1], ends[2]],
        }
    }

    fn parts(&self) -> [&str; 4] {
        let [name, about, from] = self.ends;
        let all = &self.all;
        [
            &all[..name],
            &all[name..about],
            &all[about..from],
            &all[from..],
        ]
    }
}

/// What a wish did, if only its answer says so.
#[derive(Clone, Copy)]
pub(crate) struct Answer {
    pub wanted: bool,
    pub measured: bool,
    pub at: Duration,
}

pub(crate) struct Kept {
    texts: Texts,
    pub kind: ThingKind,
    pub harm: Harm,
    pub desired: Option<bool>,
    pub reported: Option<bool>,
    /// Since when this view knows the reported state. It can be older.
    pub since: Duration,
    pub measured: Option<Duration>,
    pub changed_elsewhere: Option<Duration>,
    pub is_reached: bool,
    pub may_switch: bool,
    /// Why the last wish did not work.
    pub problem: Option<ControlProblem>,
    pub answer: Option<Answer>,
}

impl Kept {
    fn new(texts: Texts) -> Kept {
        Kept {
            texts,
            kind: ThingKind::Contact,
            harm: Harm::Unknown,
            desired: None,
            reported: None,
            since: Duration::ZERO,
            measured: None,
            changed_elsewhere: None,
            is_reached: false,
            may_switch: false,
            problem: None,
            answer: None,
        }
    }

    fn learn(&mut self, thing: &Thing, now: Duration) {
        if thing.reported != self.reported {
            self.since = now;
        }
        if thing.reported.is_some() {
            self.answer = None;
            // A new measurement says more than an old problem.
            if thing.reported != self.reported {
                self.problem = None;
            }
        }
        self.kind = thing.kind;
        self.harm = thing.harm;
        self.desired = thing.desired;
        self.reported = thing.reported;
        self.measured = thing.measured;
        self.changed_elsewhere = thing.changed_elsewhere;
        self.is_reached = thing.is_reached;
        self.may_switch = thing.may_switch;
    }

    pub fn name(&self) -> &str {
        self.texts.parts()[0]
    }

    pub fn about(&self) -> &str {
        self.texts.parts()[1]
    }

    pub fn from(&self) -> &str {
        self.texts.parts()[2]
    }

    /// `None` if nobody gave it one.
    pub fn room(&self) -> Option<&str> {
        Some(self.texts.parts()[3]).filter(|room| !room.is_empty())
    }

    /// Everything that the search looks at.
    pub fn texts(&self) -> [&str; 4] {
        self.texts.parts()
    }

    /// "Kitchen" and "kitchen" are the same.
    pub fn is_in_room_of(&self, other: &Kept) -> bool {
        self.compare_rooms(other).is_eq()
    }

    /// What has no room comes last.
    fn compare_rooms(&self, other: &Kept) -> Ordering {
        match (self.room(), other.room()) {
            (Some(one), Some(two)) => in_order(one, two).then_with(|| same_letters(one, two)),
            (one, two) => two.is_some().cmp(&one.is_some()),
        }
    }

    /// Without the number, two things could be at the same place.
    pub fn compare(&self, number: u32, other: &Kept, other_number: u32) -> Ordering {
        self.compare_rooms(other)
            .then_with(|| in_order(self.name(), other.name()))
            .then_with(|| in_order(self.from(), other.from()))
            .then(number.cmp(&other_number))
    }
}

#[derive(Default)]
pub(crate) struct Things {
    all: BTreeMap<u32, Kept>,
    numbers: BTreeMap<ThingId, u32>,
    last_number: u32,
    /// All numbers, sorted by room and name.
    order: Vec<u32>,
    /// The length of all texts.
    bytes: usize,
    /// There were more than the list has room for.
    pub has_ignored: bool,
}

impl Things {
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn get(&self, number: u32) -> Option<&Kept> {
        self.all.get(&number)
    }

    /// For what does not change its place.
    pub fn get_mut(&mut self, number: u32) -> Option<&mut Kept> {
        self.all.get_mut(&number)
    }

    /// This EvolOS can switch again, so nobody has to go to another one any more.
    pub fn forget_passive(&mut self) {
        for one in self.all.values_mut() {
            one.problem
                .take_if(|problem| *problem == ControlProblem::Passive);
        }
    }

    pub fn number_of(&self, id: &ThingId) -> Option<u32> {
        self.numbers.get(id).copied()
    }

    /// Slow. Only for what a person selects.
    pub fn id_of(&self, number: u32) -> Option<&ThingId> {
        let mut all = self.numbers.iter();
        all.find(|(_, one)| **one == number).map(|(id, _)| id)
    }

    /// All things of a device.
    pub fn of(&self, owner: [u8; 16]) -> impl Iterator<Item = (u32, &Kept)> {
        let name = String::new();
        let all = self.numbers.range(ThingId { owner, name }..);
        let own = all.take_while(move |(id, _)| id.owner == owner);
        own.filter_map(|(_, &number)| Some((number, self.all.get(&number)?)))
    }

    pub fn ids_of(&self, owner: [u8; 16]) -> impl Iterator<Item = &ThingId> {
        let name = String::new();
        let all = self.numbers.range(ThingId { owner, name }..);
        let ids = all.map(|(id, _)| id);
        ids.take_while(move |id| id.owner == owner)
    }

    pub fn find(&self, id: &ThingId) -> Option<(u32, &Kept)> {
        let number = self.number_of(id)?;
        Some((number, self.all.get(&number)?))
    }

    pub fn with_ids(&self) -> impl Iterator<Item = (&ThingId, u32, &Kept)> {
        let all = self.numbers.iter();
        all.filter_map(|(id, &number)| Some((id, number, self.all.get(&number)?)))
    }

    pub fn sorted(&self) -> impl Iterator<Item = (u32, &Kept)> {
        let order = self.order.iter();
        order.filter_map(|&number| Some((number, self.all.get(&number)?)))
    }

    /// No number comes twice.
    pub fn clear(&mut self) {
        let last_number = self.last_number;
        *self = Things {
            last_number,
            ..Things::default()
        };
    }

    /// Returns whether anything but the state changed.
    pub fn learn(&mut self, thing: Thing, now: Duration) -> bool {
        let known = self.number_of(&thing.id);
        if known.is_none() && thing.id.name.len() > MAX_NAME {
            return false;
        }
        let texts = Texts::new(&thing);
        let old = known.and_then(|number| self.all.get_mut(&number));
        let old_bytes = old.as_ref().map_or(0, |old| old.texts.all.len());
        if let Some(old) = old
            && old.texts == texts
            && old.kind == thing.kind
        {
            old.learn(&thing, now);
            return false;
        }
        let is_full = known.is_none() && self.len() >= MAX_THINGS;
        if is_full || self.bytes - old_bytes + texts.all.len() > MAX_TEXTS {
            self.has_ignored = true;
            // Its old texts would be wrong.
            return self.remove(&thing.id);
        }
        let old = known.and_then(|number| self.take_out(number));
        let mut kept = match old {
            Some(old) => Kept { texts, ..old },
            None => Kept::new(texts),
        };
        kept.learn(&thing, now);
        let number = known.unwrap_or_else(|| {
            self.last_number = self.last_number.wrapping_add(1);
            self.numbers.insert(thing.id, self.last_number);
            self.last_number
        });
        self.put_in(number, kept);
        true
    }

    pub fn remove(&mut self, id: &ThingId) -> bool {
        let number = self.numbers.remove(id);
        number.and_then(|number| self.take_out(number)).is_some()
    }

    fn put_in(&mut self, number: u32, kept: Kept) {
        let place = self.order.partition_point(|&one| {
            let other = self.all.get(&one);
            other.is_some_and(|other| other.compare(one, &kept, number).is_lt())
        });
        self.order.insert(place, number);
        self.bytes += kept.texts.all.len();
        self.all.insert(number, kept);
    }

    fn take_out(&mut self, number: u32) -> Option<Kept> {
        let kept = self.all.remove(&number)?;
        self.bytes -= kept.texts.all.len();
        self.order.retain(|&one| one != number);
        Some(kept)
    }
}
