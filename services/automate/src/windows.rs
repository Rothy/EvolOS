//! All contacts, and what those of one group say together: whether a person has to
//! hear that something is open, or that nobody can tell any more.

use alloc::collections::BTreeMap;
use core::time::Duration;
use evolos_protocol::{Group, Member, Tells, ThingId, Watched};

use crate::{
    contact::{Contact, WHILE},
    kept::of_owner,
};

#[derive(Default)]
pub struct Windows {
    all: BTreeMap<ThingId, Contact>,
    /// Since when no device at all is reached.
    away: Option<Duration>,
}

/// Several of these can hold at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    /// Since when the first one is open, of those that are for long enough.
    pub alert: Option<Duration>,
    /// The same for those that are not.
    pub beyond: Option<Duration>,
    /// Since when nobody knows anything of a contact, if that is too long.
    pub silent: Option<Duration>,
    pub away: Option<Duration>,
    /// One was not measured yet.
    pub is_new: bool,
    /// Every contact was measured not long ago.
    pub is_seen: bool,
}

impl Health {
    /// What counts most. If nothing is reached, a contact without a word is no cause of
    /// its own, so that comes first, as for sensors. The others are not hidden: each
    /// one still makes its task.
    pub fn watched(&self, is_gone: bool) -> Watched {
        if let Some(since) = self.alert {
            Watched::Alert { since }
        } else if is_gone {
            Watched::Gone
        } else if let Some(since) = self.away {
            Watched::Away { since }
        } else if let Some(since) = self.silent {
            Watched::Silent { since }
        } else if let Some(since) = self.beyond {
            Watched::Beyond { since }
        } else if self.is_new {
            Watched::New
        } else {
            Watched::Well
        }
    }
}

impl Windows {
    pub fn learn(
        &mut self,
        id: &ThingId,
        on: Option<bool>,
        measured: Option<Duration>,
        now: Duration,
    ) {
        if !self.all.contains_key(id) {
            self.all.insert(id.clone(), Contact::new(now));
        }
        if let Some(contact) = self.all.get_mut(id) {
            contact.learn(on, measured, now);
        }
    }

    /// Returns whether it was one.
    pub fn forget(&mut self, id: &ThingId) -> bool {
        self.all.remove(id).is_some()
    }

    pub fn has(&self, id: &ThingId) -> bool {
        self.all.contains_key(id)
    }

    /// Nobody measured anything until now, and that was no fault of a contact.
    pub fn begin(&mut self, now: Duration) {
        self.away = None;
        for contact in self.all.values_mut() {
            *contact = Contact::new(now);
        }
    }

    /// Device management itself is gone.
    pub fn lose_all(&mut self, now: Duration) {
        self.all.values_mut().for_each(|one| one.lose(now));
        self.reach(false, now);
    }

    /// Whether any device is reached. Returns whether that is news.
    pub fn reach(&mut self, is_reached: bool, now: Duration) -> bool {
        if !is_reached {
            let is_news = self.away.is_none();
            self.away.get_or_insert(now);
            return is_news;
        }
        let Some(since) = self.away.take() else {
            return false;
        };
        for contact in self.all.values_mut() {
            contact.was_away(since, now);
        }
        true
    }

    /// When a change of this one is no trembling any more.
    pub fn settles(&self, id: &ThingId, now: Duration) -> Option<Duration> {
        self.all.get(id)?.settles(now)
    }

    pub fn health(&self, group: &Group, now: Duration) -> Health {
        let mut health = Health {
            away: self.away,
            is_seen: true,
            ..Health::default()
        };
        // While nothing is reached, no contact gets more silent.
        let clock = self.away.unwrap_or(now);
        for (id, contact) in self.of(group) {
            health.is_new |= !contact.is_known();
            health.is_seen &= contact.is_seen(clock);
            first(&mut health.silent, contact.silent(clock));
            // The value of a contact that is open is off, unless a person turned it.
            let open = contact.is(group.is_open(id, true), now);
            let Some(open) = open else {
                continue;
            };
            let (place, since) = if group.tells == Some(Tells::AtOnce) {
                // It stays the same alert until somebody measures that it is closed.
                (&mut health.alert, open.since)
            } else if open.time >= WHILE {
                (&mut health.alert, open.sure)
            } else {
                (&mut health.beyond, open.sure)
            };
            first(place, Some(since));
        }
        health
    }

    /// The same contact can come twice, as itself and with its device.
    fn of<'a>(&'a self, group: &'a Group) -> impl Iterator<Item = (&'a ThingId, &'a Contact)> {
        group.members.iter().flat_map(move |member| {
            let (one, all) = match member {
                Member::Thing(id) => (self.all.get_key_value(id), None),
                Member::Device(owner) => (None, Some(of_owner(&self.all, *owner))),
            };
            one.into_iter().chain(all.into_iter().flatten())
        })
    }
}

/// The earlier one of the two, if there is any.
fn first(place: &mut Option<Duration>, new: Option<Duration>) {
    *place = place.iter().copied().chain(new).min();
}
