//! The place of this EvolOS in the unit, for one part.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{MAX_STEP, PublicKey};
use evolos_protocol::{Contact, ManagerInfo, UnitInfo};

use crate::unit::{Unit, Version};

/// What has the same state on every EvolOS of the unit.
pub trait Part {
    /// What the part has to tell others once its state is another one.
    type Told;

    /// Most bytes of its state.
    const MOST: usize;

    fn seat(&self) -> &Seat;
    fn seat_mut(&mut self) -> &mut Seat;

    /// Takes the state that the active manager sent in place of its own, if
    /// [`Seat::accepts`] the unit in it. Also returns what was only here, if
    /// this EvolOS believed to be the active one.
    fn adopt(
        &mut self,
        state: &[u8],
        from: PublicKey,
        unit: [u8; 16],
        now: Duration,
    ) -> Result<(Self::Told, Option<Vec<String>>), Unreadable>;

    /// This EvolOS leaves the unit, so the copy goes.
    fn leave(&mut self, now: Duration) -> Self::Told;

    /// Whether there is nothing that would get lost by joining a unit.
    fn is_empty(&self) -> bool;

    /// Whether something is still being done, so that nobody else can take over
    /// yet.
    fn has_orders(&self) -> bool;

    /// How many things accept this manager. `None` if nobody knows it.
    fn known(&self, manager: PublicKey) -> Option<u16>;
}

/// The state is damaged, from a newer EvolOS, or not for this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// What is known about another manager until EvolOS ends.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    key: PublicKey,
    pub contact: Contact,
    pub has: Option<Version>,
    pub cannot_save: bool,
    /// How many devices accept it, as the active manager says.
    pub known: Option<u16>,
}

#[derive(Default)]
pub struct Seat {
    me: Option<PublicKey>,
    /// `None` until a person starts one or joins one.
    unit: Option<Unit>,
    /// What the other managers get, to notice a change.
    shared: Option<Vec<u8>>,
    seen: Vec<Seen>,
    /// Another manager is about to take over, so nothing new begins here.
    is_paused: bool,
    /// Somebody obeys another manager.
    is_challenged: bool,
}

impl Seat {
    pub fn new(unit: Option<Unit>) -> Seat {
        Seat {
            unit,
            ..Seat::default()
        }
    }

    /// The public key of this EvolOS.
    pub fn me(&self) -> Option<PublicKey> {
        self.me
    }

    pub fn set_me(&mut self, me: PublicKey) {
        self.me = Some(me);
    }

    pub fn unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// `None` as well if another EvolOS is the active manager.
    pub fn own_unit(&mut self) -> Option<&mut Unit> {
        let me = self.me;
        self.unit
            .as_mut()
            .filter(|unit| Some(unit.role.active) == me)
    }

    /// Whether this EvolOS only keeps a copy for the active manager.
    pub fn is_passive(&self) -> bool {
        self.unit
            .as_ref()
            .is_some_and(|unit| Some(unit.role.active) != self.me)
    }

    /// The state belongs to another manager, or will in a moment.
    pub fn is_fixed(&self) -> bool {
        self.is_paused || self.is_passive()
    }

    /// Before another manager takes over, nothing new begins, but what a person
    /// asked for already is finished.
    pub fn pause(&mut self, is_paused: bool) {
        self.is_paused = is_paused;
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// A unit that is there stays.
    pub fn start(&mut self, name: &str, id: Option<[u8; 16]>) {
        if self.unit.is_none() {
            self.unit = id
                .zip(self.me)
                .and_then(|(id, me)| Unit::start(name, id, me));
        }
    }

    /// The unit ends. The state stays.
    pub fn end(&mut self) {
        self.unit = None;
    }

    /// The seat after this EvolOS has left the unit.
    pub fn left(&self) -> Seat {
        Seat {
            me: self.me,
            ..Seat::default()
        }
    }

    /// Whether a copy with this unit may take the place of what is here.
    pub fn accepts(&self, unit: &Unit, from: PublicKey, id: [u8; 16]) -> bool {
        let is_newest = |own: &Unit| unit.role.rank() >= own.role.rank();
        unit.members.id == id
            && unit.role.active == from
            && self.unit.as_ref().is_none_or(is_newest)
            && self
                .me
                .is_some_and(|me| me != from && unit.members.knows(me))
    }

    /// The seat with a copy that it accepted.
    pub fn with_copy(&mut self, unit: Unit) -> Seat {
        Seat {
            me: self.me,
            seen: core::mem::take(&mut self.seen),
            ..Seat::new(Some(unit))
        }
    }

    /// Changes who is active. The state stays.
    pub fn lead(&mut self, active: PublicKey, number: u32, stamp: u32) {
        self.is_paused = false;
        if let Some(unit) = &mut self.unit {
            unit.role.lead(active, number, stamp);
        }
        // What was known about the others came from the old manager.
        self.seen.clear();
        self.shared = None;
        self.is_challenged = false;
    }

    /// Somebody knows this active manager with a higher number. A number that is
    /// far too high does not count, and neither does one during a handover.
    pub fn raise(&mut self, number: u32) {
        if let Some(unit) = &mut self.unit
            && !self.is_paused
            && number > unit.role.version.number
            && number - unit.role.version.number <= MAX_STEP
        {
            unit.role.version.number = number;
        }
    }

    /// Somebody may obey another manager, so this EvolOS looks for it.
    pub fn challenge(&mut self) {
        self.is_challenged = true;
    }

    /// Whether somebody did since the last question.
    pub fn take_challenge(&mut self) -> bool {
        core::mem::take(&mut self.is_challenged)
    }

    pub fn seen(&mut self, key: PublicKey) -> &mut Seen {
        let at = self.seen.iter().position(|one| one.key == key);
        let at = at.unwrap_or_else(|| {
            self.seen.push(Seen {
                key,
                contact: Contact::None,
                has: None,
                cannot_save: false,
                known: None,
            });
            self.seen.len() - 1
        });
        &mut self.seen[at]
    }

    /// Gives a new version to a state that changed. `write` makes the state for
    /// the others, with the unit in it. `stamp` is by chance.
    pub fn count_changes(&mut self, write: impl Fn(&Unit) -> Vec<u8>, stamp: impl FnOnce() -> u32) {
        let mut shared = self.shared.take();
        let Some(unit) = self.own_unit() else {
            return;
        };
        let new = write(unit);
        if shared.as_ref() != Some(&new) {
            let had_one = shared.is_some();
            if had_one {
                unit.role.version.counter = unit.role.version.counter.wrapping_add(1);
                unit.role.version.stamp = stamp();
            }
            shared = Some(if had_one { write(unit) } else { new });
        }
        self.shared = shared;
    }

    /// Everything that another manager needs, and its version. Only the active
    /// one has it.
    pub fn shared(&self) -> Option<(Version, &[u8])> {
        Some((self.unit.as_ref()?.role.version, self.shared.as_deref()?))
    }

    /// What a person sees of the unit. `known` says how many things accept a
    /// manager, and only the active one asks it.
    pub fn show(&self, known: impl Fn(PublicKey) -> Option<u16>) -> Option<UnitInfo> {
        let unit = self.unit.as_ref()?;
        let managers = unit.members.all.iter().map(|one| {
            let seen = self.seen.iter().find(|seen| seen.key == one.key);
            let is_me = Some(one.key) == self.me;
            let is_active = one.key == unit.role.active;
            let has = seen.and_then(|seen| seen.has);
            ManagerInfo {
                known: if self.is_passive() {
                    seen.and_then(|seen| seen.known)
                } else {
                    known(one.key)
                },
                key: one.key,
                name: one.name.clone(),
                is_active,
                is_me,
                contact: seen.map_or(Contact::None, |seen| seen.contact),
                has_all: is_active || is_me || has == Some(unit.role.version),
                cannot_save: seen.is_some_and(|seen| seen.cannot_save),
            }
        });
        Some(UnitInfo {
            name: unit.members.name.clone(),
            managers: managers.collect(),
        })
    }
}
