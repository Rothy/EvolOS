//! One thing on the list, and whether it is still as Automation left it.

use alloc::{borrow::ToOwned, collections::BTreeMap, string::String};
use core::time::Duration;
use evolos_device::MAX_NAME;
use evolos_protocol::{DeviceThing, MAX_SAID, MAX_TAG, Thing, ThingId, ThingKind};

use crate::memory::Wanted;

pub struct Kept {
    pub thing: Thing,
    /// What is desired was measured at least once.
    is_confirmed: bool,
    /// Device management named it on this channel.
    pub is_named: bool,
    /// The chat knows it.
    pub is_told: bool,
}

impl Kept {
    pub fn new(told: DeviceThing) -> Kept {
        Kept {
            thing: Thing {
                id: told.id,
                kind: told.kind,
                about: short(told.about, 4 * MAX_SAID),
                harm: told.harm,
                from: short(told.device, MAX_NAME),
                room: told.room.map(|room| short(room, MAX_TAG)),
                desired: None,
                reported: told.on,
                measured: told.measured,
                changed_elsewhere: None,
                is_reached: told.is_reached,
                may_switch: told.may_switch,
            },
            is_confirmed: false,
            is_named: true,
            is_told: false,
        }
    }

    /// Whether its device has the same name and is in the same room.
    pub fn is_from(&self, told: &DeviceThing) -> bool {
        let room = |room: &Option<String>| room.clone().map(|room| short(room, MAX_TAG));
        self.thing.from == short(told.device.clone(), MAX_NAME)
            && self.thing.room == room(&told.room)
    }

    /// Takes the news and keeps what only Automation knows.
    pub fn learn(&mut self, told: DeviceThing) {
        let mut new = Kept::new(told);
        new.is_told = self.is_told;
        // Nobody wants anything from a contact.
        if new.thing.kind == ThingKind::Output {
            new.thing.desired = self.thing.desired;
            new.thing.changed_elsewhere = self.thing.changed_elsewhere;
            new.is_confirmed = self.is_confirmed;
        }
        *self = new;
    }

    /// Nobody measures it now, but what is desired stays.
    pub fn lose(&mut self) {
        self.is_named = false;
        (self.thing.reported, self.thing.measured) = (None, None);
        self.thing.is_reached = false;
        self.thing.may_switch = false;
    }

    /// A wish came as far as the device. `measured` is what it said after that.
    pub fn want(&mut self, on: bool, measured: Option<bool>) {
        self.thing.desired = Some(on);
        self.thing.changed_elsewhere = None;
        self.is_confirmed = measured == Some(on);
    }

    /// What stays after a restart.
    pub fn wanted(&self) -> Option<Wanted> {
        let on = self.thing.desired?;
        Some(Wanted {
            on,
            was_measured: self.is_confirmed,
        })
    }

    /// Takes this in place of what it knows about it.
    pub fn remember(&mut self, wanted: Option<Wanted>) {
        // Nobody wants anything from a contact.
        let wanted = wanted.filter(|_| self.thing.kind == ThingKind::Output);
        self.thing.desired = wanted.map(|wanted| wanted.on);
        self.is_confirmed = wanted.is_some_and(|wanted| wanted.was_measured);
        if wanted.is_some() {
            self.thing.changed_elsewhere = None;
        }
    }

    /// An automation on the device decides about it, so what was desired before is over. That
    /// is no change by somebody else.
    pub fn follow_rule(&mut self) {
        let thing = &mut self.thing;
        if thing.reported.is_some() && thing.reported != thing.desired {
            (thing.desired, thing.changed_elsewhere) = (None, None);
            self.is_confirmed = false;
        }
    }

    /// Compares only what is measured now. Not being reached is no change, and an
    /// old state can be from before the last wish. What never was as desired is a fault, and nobody else has to do with it. True
    /// if it was changed elsewhere.
    pub fn compare(&mut self, now: Duration) -> bool {
        if self.thing.measured.is_some() {
            return false;
        }
        let (Some(desired), Some(reported)) = (self.thing.desired, self.thing.reported) else {
            return false;
        };
        if desired == reported {
            self.is_confirmed = true;
        } else if self.is_confirmed {
            self.is_confirmed = false;
            self.thing.desired = None;
            self.thing.changed_elsewhere = Some(now);
            return true;
        }
        false
    }
}

/// The start of a text that is longer than allowed. The rest is given back.
pub fn short(text: String, bytes: usize) -> String {
    if text.len() <= bytes {
        return text;
    }
    text[..text.floor_char_boundary(bytes)].to_owned()
}

/// All that belongs to one device.
pub fn of_owner<T>(
    all: &BTreeMap<ThingId, T>,
    owner: [u8; 16],
) -> impl Iterator<Item = (&ThingId, &T)> {
    let first = ThingId {
        owner,
        name: String::new(),
    };
    let own = all.range(first..);
    own.take_while(move |(id, _)| id.owner == owner)
}
