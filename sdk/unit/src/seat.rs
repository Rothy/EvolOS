//! The place of this EvolOS in the unit, for one part.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{MAX_STEP, PublicKey};
use evolos_protocol::{Contact, ManagerInfo, UnitInfo};

use crate::{
    follower::Follower,
    unit::{Unit, Version},
};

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
    /// It said on the line that is open now that it knows such parts as
    /// [`Follower`].
    pub knows_parts: bool,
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
    /// What runs where the devices are managed. `None` until the stick has said
    /// what it has.
    follower: Option<Follower>,
    /// Rises with each change of it. Not saved.
    changes: u32,
    /// The stick does not take the follower.
    cannot_keep: bool,
}

impl Seat {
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
        self.change(|follower| follower.run_on(None));
    }

    /// The seat after this EvolOS has left the unit.
    pub fn left(&self) -> Seat {
        Seat {
            me: self.me,
            follower: Some(Follower::default()),
            changes: self.changes.wrapping_add(1),
            cannot_keep: self.cannot_keep,
            ..Seat::default()
        }
    }

    /// The seat with the unit from the stick, or with none. The follower has a
    /// file of its own, so it stays.
    pub fn with_unit(&mut self, unit: Option<Unit>) -> Seat {
        Seat {
            unit,
            follower: self.follower.take(),
            changes: self.changes,
            cannot_keep: self.cannot_keep,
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
            ..self.with_unit(Some(unit))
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
        self.forget_old_name();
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
                knows_parts: false,
                known: None,
            });
            self.seen.len() - 1
        });
        &mut self.seen[at]
    }

    /// Whose open line said that it knows such parts as [`Follower`].
    pub(crate) fn set_known(&mut self, is_known: impl Fn(PublicKey) -> bool) {
        for seen in &mut self.seen {
            seen.knows_parts = is_known(seen.key);
        }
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
                runs_automation: self.runs_on() == Some(one.key),
                can_run_automation: self.can_run_on(one.key),
            }
        });
        Some(UnitInfo {
            name: unit.members.name.clone(),
            managers: managers.collect(),
        })
    }
}

/// The part that runs where the devices are managed, or where a person wants it.
impl Seat {
    pub fn follower(&self) -> Option<&Follower> {
        self.follower.as_ref()
    }

    /// Another number: the follower is another one than before, so it has to be
    /// saved and sent again. Only for that, and only until EvolOS ends.
    pub fn changes(&self) -> u32 {
        self.changes
    }

    /// Takes what is on the stick, after the unit. What came from the active
    /// manager before that is newer and stays.
    pub fn load_follower(&mut self, data: &[u8]) -> Result<(), Unreadable> {
        let saved = Follower::read(data)?;
        if self.follower.is_none() {
            self.follower = Some(saved);
            self.changes = self.changes.wrapping_add(1);
            self.forget_old_name();
        }
        Ok(())
    }

    /// Takes the copy of the active manager in place of what is here. It is a
    /// whole, so it counts also with a lower number.
    pub fn copy_follower(&mut self, data: &[u8], from: PublicKey) -> Result<(), Unreadable> {
        let unit = self.unit.as_ref().filter(|_| self.is_passive());
        if unit.is_none_or(|unit| unit.role.active != from) {
            return Err(Unreadable);
        }
        let copy = Follower::read(data)?;
        if self.follower.as_ref() != Some(&copy) {
            self.follower = Some(copy);
            self.changes = self.changes.wrapping_add(1);
        }
        Ok(())
    }

    /// While the stick does not take the follower, a person cannot move it: after
    /// a restart, this EvolOS would not know of that any more.
    pub fn set_cannot_keep(&mut self, cannot_keep: bool) {
        self.cannot_keep = cannot_keep;
    }

    /// Who runs it: the one that a person named, if it is a member, otherwise the
    /// active manager. `None` without a unit.
    pub fn runs_on(&self) -> Option<PublicKey> {
        let unit = self.unit.as_ref()?;
        let named = self.follower.as_ref().and_then(Follower::active);
        let named = named.filter(|key| unit.members.knows(*key));
        Some(named.unwrap_or(unit.role.active))
    }

    /// Whether this EvolOS runs it. Without a unit, there is nobody else.
    pub fn runs_here(&self) -> bool {
        self.unit.is_none() || self.me.is_some() && self.runs_on() == self.me
    }

    /// Keeps a new state of the part. Only on the active manager or without a
    /// unit, also during a handover, so that the last one goes along. False if
    /// nothing changed.
    pub fn keep(&mut self, state: Vec<u8>) -> bool {
        !self.is_passive() && self.change(|follower| follower.keep(state))
    }

    /// A person wants this member to run it. Only on the active manager and not
    /// during a handover. The active manager itself is never named, so the part
    /// goes along when the devices change hands. False if nothing changed.
    pub fn run_on(&mut self, key: PublicKey) -> bool {
        let is_paused = self.is_paused;
        let Some(unit) = self.own_unit() else {
            return false;
        };
        if is_paused || !unit.members.knows(key) {
            return false;
        }
        let named = (key != unit.role.active).then_some(key);
        self.change(|follower| follower.run_on(named))
    }

    /// This member goes, and the active manager runs what it ran. Only on the
    /// active manager, which always stays.
    pub fn remove(&mut self, key: PublicKey) {
        if let Some(unit) = self.own_unit() {
            unit.remove(key);
            self.forget_old_name();
        }
    }

    /// The active manager is never named, so that both stay together from now on.
    /// And nobody must run it again only because it joins once more, this unit or
    /// the next one: the list and the follower are two files, and a power cut can
    /// leave an old name in one of them.
    fn forget_old_name(&mut self) {
        let is_old = |key| {
            self.unit
                .as_ref()
                .is_none_or(|unit| key == unit.role.active || !unit.members.knows(key))
        };
        let named = self.follower.as_ref().and_then(Follower::active);
        if named.is_some_and(is_old) {
            self.change(|follower| follower.run_on(None));
        }
    }

    /// Whether a person can move it to this member now.
    pub(crate) fn can_run_on(&self, key: PublicKey) -> bool {
        let Some(unit) = self.unit.as_ref().filter(|_| !self.is_fixed()) else {
            return false;
        };
        let is_ready = |seen: &Seen| {
            seen.key == key
                && seen.contact == Contact::Connected
                && seen.has == Some(unit.role.version)
                && seen.knows_parts
        };
        self.follower.is_some()
            && !self.cannot_keep
            && self.runs_on() != Some(key)
            && (self.me == Some(key) || self.seen.iter().any(is_ready))
    }

    /// `change` says whether it did something. Before the stick has said what it
    /// has, there is nothing to change.
    fn change(&mut self, change: impl FnOnce(&mut Follower) -> bool) -> bool {
        let is_changed = self.follower.as_mut().is_some_and(change);
        if is_changed {
            self.changes = self.changes.wrapping_add(1);
        }
        is_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELLAR: PublicKey = PublicKey([1; 32]);
    const KITCHEN: PublicKey = PublicKey([2; 32]);
    const ATTIC: PublicKey = PublicKey([3; 32]);
    const STRANGER: PublicKey = PublicKey([9; 32]);

    /// A unit of three, seen from this one. The cellar is active.
    fn seat(me: PublicKey) -> Seat {
        let mut unit = Unit::start("Home", [7; 16], CELLAR).unwrap();
        assert!(unit.members.add(KITCHEN, "Kitchen".into()));
        assert!(unit.members.add(ATTIC, "Attic".into()));
        let mut seat = Seat::default().with_unit(Some(unit));
        seat.set_me(me);
        seat.load_follower(&[]).unwrap();
        seat
    }

    fn separated(me: PublicKey) -> Seat {
        let mut seat = seat(me);
        let mut follower = Follower::default();
        assert!(follower.run_on(Some(KITCHEN)) && follower.keep(b"on".into()));
        seat.follower = Some(follower);
        seat
    }

    fn number(seat: &Seat) -> u32 {
        seat.follower().unwrap().number()
    }

    /// Who runs it, and to whom a person can move it.
    fn shown(seat: &Seat) -> (Vec<PublicKey>, Vec<PublicKey>) {
        let managers = seat.show(|_| None).unwrap().managers;
        let keys = |is_one: fn(&ManagerInfo) -> bool| {
            let found = managers.iter().filter(|one| is_one(one));
            found.map(|one| one.key).collect()
        };
        (
            keys(|one| one.runs_automation),
            keys(|one| one.can_run_automation),
        )
    }

    fn is_ready(seat: &mut Seat, key: PublicKey) {
        let version = seat.unit().unwrap().role.version;
        let seen = seat.seen(key);
        seen.contact = Contact::Connected;
        seen.has = Some(version);
        seen.knows_parts = true;
    }

    #[test]
    fn it_runs_where_the_devices_are_until_a_person_moves_it() {
        let alone = Seat::default();
        assert_eq!((alone.runs_on(), alone.runs_here()), (None, true));
        let mut seat = seat(CELLAR);
        assert_eq!((seat.runs_on(), seat.runs_here()), (Some(CELLAR), true));
        assert!(!seat.run_on(CELLAR), "nothing changed");
        assert!(seat.run_on(KITCHEN) && !seat.run_on(KITCHEN));
        assert_eq!((seat.runs_on(), seat.runs_here()), (Some(KITCHEN), false));
        assert!(seat.run_on(ATTIC));
        assert_eq!(seat.runs_on(), Some(ATTIC));
        assert!(seat.run_on(CELLAR));
        assert_eq!(seat.follower().unwrap().active(), None);
        assert_eq!((number(&seat), seat.runs_here()), (3, true));
    }

    #[test]
    fn only_the_active_manager_moves_it_and_only_to_a_member() {
        let mut passive = seat(KITCHEN);
        assert!(!passive.run_on(KITCHEN) && !passive.run_on(CELLAR));
        let mut alone = Seat::default();
        alone.set_me(CELLAR);
        alone.load_follower(&[]).unwrap();
        assert!(!alone.run_on(CELLAR));
        let mut active = seat(CELLAR);
        assert!(!active.run_on(STRANGER));
        active.pause(true);
        assert!(!active.run_on(KITCHEN), "during a handover");
        for seat in [passive, alone, active] {
            assert_eq!(seat.follower(), Some(&Follower::default()));
        }
    }

    #[test]
    fn whoever_is_no_member_runs_nothing() {
        let mut seat = seat(CELLAR);
        let mut follower = Follower::default();
        follower.run_on(Some(STRANGER));
        let saved = follower.write();
        seat.follower = Some(follower);
        assert_eq!((seat.runs_on(), seat.runs_here()), (Some(CELLAR), true));
        // Nor does it after it has joined again.
        let mut started = Seat::default().with_unit(seat.unit().cloned());
        started.set_me(CELLAR);
        started.load_follower(&saved).unwrap();
        let unit = started.own_unit().unwrap();
        assert!(unit.members.add(STRANGER, "Hall".into()));
        assert_eq!((started.runs_on(), number(&started)), (Some(CELLAR), 2));
    }

    #[test]
    fn the_state_is_kept_only_where_the_devices_are() {
        let mut active = separated(CELLAR);
        assert!(active.keep(b"off".into()) && !active.keep(b"off".into()));
        assert!(!active.keep(alloc::vec![0; Follower::MOST_STATE + 1]));
        active.pause(true);
        assert!(active.keep(b"on".into()), "the last one goes along");
        assert_eq!((number(&active), active.runs_on()), (1, Some(KITCHEN)));
        let mut passive = separated(KITCHEN);
        assert!(!passive.keep(b"off".into()));
        assert_eq!(passive.follower().unwrap().state(), b"on");
        let mut alone = Seat::default();
        assert!(!alone.keep(b"on".into()), "nobody knows what the stick has");
        alone.load_follower(&[]).unwrap();
        assert!(alone.keep(b"on".into()));
    }

    #[test]
    fn it_goes_along_unless_a_person_separated_it() {
        let mut together = seat(CELLAR);
        together.lead(ATTIC, 2, 0);
        assert_eq!((together.runs_on(), number(&together)), (Some(ATTIC), 0));
        let mut apart = separated(CELLAR);
        apart.lead(ATTIC, 2, 0);
        assert_eq!((apart.runs_on(), number(&apart)), (Some(KITCHEN), 1));
        // The same on both sides of the change.
        for me in [CELLAR, KITCHEN] {
            let mut seat = separated(me);
            seat.lead(KITCHEN, 2, 0);
            assert_eq!((seat.runs_on(), number(&seat)), (Some(KITCHEN), 2));
            seat.lead(CELLAR, 3, 0);
            assert_eq!((seat.runs_on(), number(&seat)), (Some(CELLAR), 2));
            assert_eq!(seat.follower().unwrap().state(), b"on");
        }
    }

    #[test]
    fn whoever_goes_takes_only_the_role_along() {
        let mut seat = separated(CELLAR);
        seat.remove(ATTIC);
        assert_eq!((seat.runs_on(), number(&seat)), (Some(KITCHEN), 1));
        seat.remove(CELLAR);
        assert!(seat.unit().unwrap().members.knows(CELLAR));
        seat.remove(KITCHEN);
        assert_eq!((seat.runs_on(), number(&seat)), (Some(CELLAR), 2));
        // The same one joins again, and is one like any other.
        let unit = seat.own_unit().unwrap();
        assert!(unit.members.add(KITCHEN, "Kitchen".into()));
        assert_eq!(seat.runs_on(), Some(CELLAR));
        assert_eq!(seat.follower().unwrap().state(), b"on");
        let mut passive = separated(ATTIC);
        passive.remove(KITCHEN);
        assert_eq!(passive.runs_on(), Some(KITCHEN));
        assert!(passive.unit().unwrap().members.knows(KITCHEN));
    }

    #[test]
    fn after_a_unit_everything_is_here() {
        let mut seat = separated(CELLAR);
        seat.end();
        assert!(seat.runs_here() && seat.runs_on().is_none());
        assert_eq!(seat.follower().unwrap().state(), b"on");
        assert_eq!(number(&seat), 2);
        let left = separated(KITCHEN).left();
        assert!(left.runs_here());
        assert_eq!(left.follower(), Some(&Follower::default()));
    }

    /// The list is on the stick without the unit, and the power went before the
    /// follower was saved.
    #[test]
    fn an_old_name_does_not_outlive_its_unit() {
        let restart = |me: PublicKey| {
            let mut started = Seat::default().with_unit(None);
            started.set_me(me);
            let saved = separated(me).follower().unwrap().write();
            started.load_follower(&saved).unwrap();
            assert_eq!(started.follower().unwrap().state(), b"on");
            assert_eq!(number(&started), 2);
            started.start("New", Some([8; 16]));
            started
        };
        // The cellar ended the unit. The kitchen joins the next one.
        let mut ended = restart(CELLAR);
        let unit = ended.own_unit().unwrap();
        assert!(unit.members.add(KITCHEN, "Kitchen".into()));
        assert_eq!(ended.runs_on(), Some(CELLAR));
        // The kitchen left the unit, and hands on the devices of its own one.
        let mut left = restart(KITCHEN);
        let unit = left.own_unit().unwrap();
        assert!(unit.members.add(ATTIC, "Attic".into()));
        left.lead(ATTIC, 2, 0);
        assert_eq!(left.runs_on(), Some(ATTIC));
    }

    #[test]
    fn an_old_name_goes_if_the_unit_ended_before_it_was_read() {
        let mut seat = Seat::default().with_unit(seat(CELLAR).unit().cloned());
        seat.set_me(CELLAR);
        seat.end();
        let saved = separated(CELLAR).follower().unwrap().write();
        seat.load_follower(&saved).unwrap();
        assert_eq!(seat.follower().unwrap().active(), None);
    }

    #[test]
    fn a_new_list_does_not_touch_it() {
        let mut seat = separated(KITCHEN);
        seat.set_cannot_keep(true);
        let (before, changes) = (seat.follower.clone(), seat.changes);
        let unit = seat.unit().cloned();
        let mut copied = seat.with_copy(unit.clone().unwrap());
        assert_eq!((&copied.follower, copied.changes), (&before, changes));
        assert!(copied.cannot_keep && copied.me() == Some(KITCHEN));
        let loaded = copied.with_unit(unit);
        assert_eq!((&loaded.follower, loaded.changes), (&before, changes));
        assert!(loaded.cannot_keep);
    }

    #[test]
    fn a_copy_counts_only_from_the_active_manager() {
        let copy = separated(CELLAR).follower().unwrap().write();
        let mut seat = seat(ATTIC);
        assert_eq!(seat.copy_follower(&copy, KITCHEN), Err(Unreadable));
        assert_eq!(seat.copy_follower(&copy[1..], CELLAR), Err(Unreadable));
        assert_eq!(seat.runs_on(), Some(CELLAR));
        assert_eq!(seat.copy_follower(&copy, CELLAR), Ok(()));
        assert_eq!(seat.runs_on(), Some(KITCHEN));
        // It is a whole, also if it is an older one.
        assert_eq!(seat.copy_follower(&[], CELLAR), Ok(()));
        assert_eq!((seat.runs_on(), number(&seat)), (Some(CELLAR), 0));
        let mut active = super::tests::seat(CELLAR);
        assert_eq!(active.copy_follower(&copy, CELLAR), Err(Unreadable));
        assert_eq!(active.copy_follower(&copy, KITCHEN), Err(Unreadable));
        let mut alone = Seat::default();
        assert_eq!(alone.copy_follower(&copy, CELLAR), Err(Unreadable));
    }

    #[test]
    fn the_first_content_counts() {
        let saved = separated(CELLAR).follower().unwrap().write();
        let mut seat = Seat::default().with_unit(seat(ATTIC).unit().cloned());
        seat.set_me(ATTIC);
        assert_eq!(seat.follower(), None);
        assert_eq!(seat.runs_on(), Some(CELLAR));
        assert_eq!(seat.load_follower(&[2]), Err(Unreadable));
        assert_eq!(seat.follower(), None);
        seat.load_follower(&saved).unwrap();
        assert_eq!(seat.runs_on(), Some(KITCHEN));
        seat.load_follower(&[]).unwrap();
        assert_eq!(seat.runs_on(), Some(KITCHEN), "only the storage is new");
    }

    #[test]
    fn each_change_is_noticed_once() {
        let mut seat = seat(CELLAR);
        let mut last = seat.changes;
        let mut rises = |seat: &Seat| {
            let before = core::mem::replace(&mut last, seat.changes);
            seat.changes.wrapping_sub(before)
        };
        assert!(seat.run_on(KITCHEN));
        assert_eq!(rises(&seat), 1);
        assert!(!seat.run_on(KITCHEN) && !seat.run_on(STRANGER));
        assert_eq!(rises(&seat), 0);
        assert!(seat.keep(b"on".into()) && !seat.keep(b"on".into()));
        assert_eq!(rises(&seat), 1);
        seat.lead(ATTIC, 2, 0);
        assert_eq!(rises(&seat), 0);
        seat.lead(CELLAR, 3, 0);
        seat.remove(KITCHEN);
        assert_eq!(rises(&seat), 1);
        seat.end();
        assert_eq!(rises(&seat), 0);
        assert_eq!(rises(&seat.left()), 1);
    }

    #[test]
    fn a_person_sees_where_it_runs_and_where_it_can() {
        let mut seat = seat(CELLAR);
        assert_eq!(shown(&seat), (Vec::from([CELLAR]), Vec::new()));
        is_ready(&mut seat, KITCHEN);
        assert_eq!(shown(&seat).1, [KITCHEN]);
        let not_ready: [fn(&mut Seat); 6] = [
            |seat| seat.seen(KITCHEN).knows_parts = false,
            |seat| seat.seen(KITCHEN).has = None,
            |seat| seat.seen(KITCHEN).contact = Contact::Lost(Duration::ZERO),
            |seat| seat.set_cannot_keep(true),
            |seat| seat.pause(true),
            |seat| seat.follower = None,
        ];
        for spoil in not_ready {
            let mut seat = super::tests::seat(CELLAR);
            is_ready(&mut seat, KITCHEN);
            spoil(&mut seat);
            assert_eq!(shown(&seat), (Vec::from([CELLAR]), Vec::new()));
        }
        // Back to this one, also while the other one is away.
        assert!(seat.run_on(KITCHEN));
        seat.seen(KITCHEN).contact = Contact::None;
        assert_eq!(shown(&seat), (Vec::from([KITCHEN]), Vec::from([CELLAR])));
        let mut passive = separated(KITCHEN);
        is_ready(&mut passive, ATTIC);
        assert_eq!(shown(&passive), (Vec::from([KITCHEN]), Vec::new()));
    }
}
