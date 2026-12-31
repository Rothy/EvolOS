//! The groups of a person: what they may be, and what the chat has to hear of them. A
//! group is only what the person said, see
//! docs/adr/0056-automation-beside-devices.md#groups

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_device::MAX_NAME;
use evolos_protocol::{
    AutomationEvent, Group, KnownGroup, MAX_GROUP_NAME, MAX_GROUPS, MAX_MEMBERS, Member, Parts,
    Tells, ThingId, Watched, in_parts,
};
use serde::de::DeserializeOwned;

use crate::windows::{Health, Windows};

/// In all groups together. More have no room in what device management saves.
pub const MOST_TURNED: usize = 150;
/// How often time alone can change something.
const LOOK: Duration = Duration::from_secs(10);

/// By their numbers.
pub type Numbered = BTreeMap<u32, Group>;

struct One {
    group: Group,
    /// What the chat knows of how it goes. `None` if the group itself is news.
    shown: Option<Watched>,
    /// The chat knows the number.
    is_known: bool,
}

/// Parts of a group or a net from the chat.
#[derive(Default)]
pub struct Arriving {
    parts: Parts,
    of: Option<(u32, Option<u32>)>,
}

impl Arriving {
    /// The whole once its last part is there. If the chat begins another one, the rest of
    /// this one never comes.
    pub fn add<T: DeserializeOwned>(
        &mut self,
        asked: u32,
        number: Option<u32>,
        data: &[u8],
        last: bool,
    ) -> Option<Result<T, ()>> {
        let of = Some((asked, number));
        if self.of != of {
            *self = Arriving {
                of,
                ..Arriving::default()
            };
        }
        let whole = self.parts.add(data, last)?;
        *self = Arriving::default();
        Some(whole)
    }
}

#[derive(Default)]
pub struct Groups {
    all: BTreeMap<u32, One>,
    /// The last number that was given, also if its group is gone or never was saved.
    last: u32,
    pub windows: Windows,
    is_complete: bool,
    /// Members that do not exist any more, of the groups that are told.
    missing: BTreeSet<Member>,
    /// The same, if nobody can tell yet.
    unclear: BTreeSet<Member>,
    /// Sensors that ended while their device is still there. Only those that a group has
    /// stay here.
    ended: BTreeSet<ThingId>,
    /// There may be others now.
    is_unchecked: bool,
    /// Something is reached that was not, or the other way round.
    pub reach_changed: bool,
    arriving: Arriving,
    /// The rest of a group for the chat. Nothing else about groups comes in between.
    leaving: VecDeque<AutomationEvent>,
    changed: BTreeSet<u32>,
    /// Not there any more, but the chat still knows them.
    gone: BTreeSet<u32>,
    look_at: Option<Duration>,
    /// When contacts that just changed do not tremble any more.
    settle_at: BTreeMap<ThingId, Duration>,
    /// How many groups the log knows.
    counted: usize,
    /// How many needed a person at the last look.
    need: usize,
}

/// What tasks are made of.
#[derive(Clone, Debug)]
pub struct GroupFinding {
    pub number: u32,
    pub name: String,
    pub is_gone: bool,
    /// It is known of each member whether it still exists.
    pub knows_members: bool,
    pub health: Health,
}

/// Whether a member still exists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    There,
    Unclear,
    Gone,
}

/// Only for these, somebody wants to hear anything.
fn is_told(group: &Group) -> bool {
    matches!(group.tells, Some(Tells::AfterAWhile | Tells::AtOnce))
}

fn is_sorted<T: Ord>(all: &[T]) -> bool {
    all.is_sorted_by(|one, next| one < next)
}

/// Whether anybody could have said this. Each group that was saved passes it again,
/// because another EvolOS can have written it.
pub fn is_good(group: &Group) -> bool {
    let name = &group.name;
    let has_name = (1..=MAX_GROUP_NAME).contains(&name.len())
        && name.trim() == name
        && !name.contains(char::is_control);
    let is_short = |id: &ThingId| id.name.len() <= MAX_NAME;
    let are_short = group.members.iter().all(|member| match member {
        Member::Thing(id) => is_short(id),
        Member::Device(_) => true,
    });
    has_name
        && are_short
        && !group.members.is_empty()
        && is_sorted(&group.members)
        && is_sorted(&group.turned)
        && group.turned.iter().all(|id| is_short(id) && group.has(id))
}

/// Whether all of them have room together.
pub fn have_room(groups: &Numbered) -> bool {
    let members: usize = groups.values().map(|one| one.members.len()).sum();
    let turned: usize = groups.values().map(|one| one.turned.len()).sum();
    groups.len() <= MAX_GROUPS && members <= MAX_MEMBERS && turned <= MOST_TURNED
}

/// What a person says about a group.
impl Groups {
    /// See [`Arriving::add`].
    pub fn receive(
        &mut self,
        asked: u32,
        number: Option<u32>,
        data: &[u8],
        last: bool,
    ) -> Option<Result<Group, ()>> {
        self.arriving.add(asked, number, data, last)
    }

    /// The number of the group and what is saved of it, if this can be. `all` are the
    /// groups with every answer that still waits. The chat can be a cell that somebody has
    /// taken over.
    pub fn check(
        &mut self,
        number: Option<u32>,
        group: Group,
        mut all: Numbered,
        is_there: impl Fn(&Member) -> bool,
    ) -> Option<(u32, Group)> {
        let old = match number {
            // One that somebody removed does not come back.
            Some(number) => Some(all.get(&number)?),
            None => None,
        };
        let mut group = Group {
            name: group.name.trim().into(),
            ..group
        };
        // The person said it in some order. One that comes twice is no answer of a view.
        group.turned.sort_unstable();
        // What does not exist any more can stay, or nobody could change the name.
        let was_there = |member| old.is_some_and(|old| old.members.contains(member));
        let was_turned = |id| old.is_some_and(|old| old.turned.contains(id));
        let is_good = is_good(&group)
            && group.members.len() <= MAX_MEMBERS
            && group
                .members
                .iter()
                .all(|one| was_there(one) || is_there(one))
            && (group.turned.iter()).all(|id| was_turned(id) || self.windows.has(id));
        if !is_good {
            return None;
        }
        let number = number.or_else(|| self.last.checked_add(1))?;
        all.insert(number, group.clone());
        if !have_room(&all) {
            return None;
        }
        // It may be saved also if nobody hears of that, so no other one gets it.
        self.last = self.last.max(number);
        Some((number, group))
    }

    /// What counts now.
    pub fn known(&self) -> Numbered {
        let all = self.all.iter();
        all.map(|(number, one)| (*number, one.group.clone()))
            .collect()
    }

    pub fn get(&self, number: u32) -> Option<&Group> {
        self.all.get(&number).map(|one| &one.group)
    }

    pub fn last(&self) -> u32 {
        self.last
    }

    /// This is saved. `None` ends it.
    pub fn set(&mut self, number: u32, group: Option<Group>) {
        self.is_unchecked = true;
        let is_known = self.all.remove(&number).is_some_and(|old| old.is_known);
        if let Some(group) = group {
            // Also if it is the same, because somebody waits to hear of it.
            let shown = None;
            let one = One {
                group,
                shown,
                is_known,
            };
            self.all.insert(number, one);
            self.changed.insert(number);
        } else if is_known {
            self.gone.insert(number);
        }
    }

    /// These count from now on, and no others.
    pub fn remember(&mut self, mut new: Numbered, last: u32) {
        self.last = self.last.max(last);
        for (number, group) in self.known() {
            match new.remove(&number) {
                Some(same) if same == group => {}
                other => self.set(number, other),
            }
        }
        for (number, group) in new {
            self.set(number, Some(group));
        }
    }
}

/// What device management says.
impl Groups {
    /// A contact is there or has news. `on` and `measured` as in [`Windows::learn`].
    pub fn learn(
        &mut self,
        id: &ThingId,
        on: Option<bool>,
        measured: Option<Duration>,
        now: Duration,
    ) {
        self.windows.learn(id, on, measured, now);
        self.settle_at.remove(id);
        if self.touch(id) {
            let settles = self.windows.settles(id, now);
            self.settle_at.extend(settles.map(|at| (id.clone(), at)));
        }
    }

    /// It is no contact, or not any more.
    pub fn forget(&mut self, id: &ThingId) {
        if self.windows.forget(id) {
            self.touch(id);
        }
    }

    /// A sensor does not exist any more, or it does again.
    pub fn sensor(&mut self, id: &ThingId, is_there: bool) {
        self.is_unchecked = true;
        if is_there {
            self.ended.remove(id);
        } else {
            self.ended.insert(id.clone());
        }
    }

    /// There may be others now.
    pub fn members_changed(&mut self) {
        self.is_unchecked = true;
    }

    /// Everything comes again.
    pub fn lose_all(&mut self, now: Duration) {
        self.is_complete = false;
        self.windows.lose_all(now);
        self.touch_all();
    }

    pub fn complete(&mut self) {
        (self.is_complete, self.is_unchecked) = (true, true);
        self.touch_all();
    }

    pub fn reach(&mut self, is_reached: bool, now: Duration) {
        if self.windows.reach(is_reached, now) {
            self.touch_all();
        }
    }

    /// Whether [`Groups::check_members`] has something to do. Before everything was
    /// named, nothing is known to be gone.
    pub fn is_unchecked(&self) -> bool {
        self.is_unchecked && self.is_complete
    }

    /// `is_waiting` says whether a group that is not saved yet has this one.
    pub fn check_members(
        &mut self,
        is_waiting: impl Fn(&Member) -> bool,
        look_for: impl Fn(&Member) -> Presence,
    ) {
        self.is_unchecked = false;
        let ended = core::mem::take(&mut self.ended);
        let is_member = |id: &ThingId| {
            let member = Member::Thing(id.clone());
            self.has_member(&member) || is_waiting(&member)
        };
        self.ended = ended.into_iter().filter(is_member).collect();
        let told = self.all.values().filter(|one| is_told(&one.group));
        let (mut missing, mut unclear) = (BTreeSet::new(), BTreeSet::new());
        for member in told.flat_map(|one| &one.group.members) {
            let has_ended = matches!(member, Member::Thing(id) if self.ended.contains(id));
            match look_for(member) {
                Presence::Gone => _ = missing.insert(member.clone()),
                _ if has_ended => _ = missing.insert(member.clone()),
                Presence::Unclear => _ = unclear.insert(member.clone()),
                Presence::There => {}
            }
        }
        if (&missing, &unclear) != (&self.missing, &self.unclear) {
            (self.missing, self.unclear) = (missing, unclear);
            self.touch_all();
        }
    }

    fn has_member(&self, member: &Member) -> bool {
        let mut all = self.all.values();
        // They are in their order.
        all.any(|one| one.group.members.binary_search(member).is_ok())
    }

    /// Returns whether somebody wants to hear of this contact.
    fn touch(&mut self, id: &ThingId) -> bool {
        let told = self.all.iter().filter(|(_, one)| is_told(&one.group));
        let own = told.filter(|(_, one)| one.group.has(id));
        let mut is_told = false;
        for (number, _) in own {
            self.changed.insert(*number);
            is_told = true;
        }
        is_told
    }

    fn touch_all(&mut self) {
        self.changed.extend(self.all.keys());
    }
}

/// How it goes, and what the chat hears.
impl Groups {
    fn is_gone(&self, group: &Group) -> bool {
        group.members.iter().any(|one| self.missing.contains(one))
    }

    fn knows_members(&self, group: &Group) -> bool {
        let mut members = group.members.iter();
        self.is_complete && !members.any(|one| self.unclear.contains(one))
    }

    fn health(&self, group: &Group, now: Duration) -> Health {
        let mut health = self.windows.health(group, now);
        health.is_new |= !self.knows_members(group);
        // Before that, nobody knows which contacts there are.
        health.is_seen &= self.is_complete;
        health
    }

    fn watched(&self, group: &Group, now: Duration) -> Watched {
        if !is_told(group) {
            return Watched::Well;
        }
        self.health(group, now).watched(self.is_gone(group))
    }

    pub fn findings(&self, now: Duration) -> Vec<GroupFinding> {
        let told = self.all.iter().filter(|(_, one)| is_told(&one.group));
        let findings = told.map(|(number, One { group, .. })| GroupFinding {
            number: *number,
            name: group.name.clone(),
            is_gone: self.is_gone(group),
            knows_members: self.knows_members(group),
            health: self.health(group, now),
        });
        findings.collect()
    }

    /// How many there are, for a line in the log.
    pub fn counted(&mut self) -> usize {
        self.counted = self.all.len();
        self.counted
    }

    /// How many there are, if that is another number than the last time.
    pub fn count(&mut self) -> Option<usize> {
        let count = self.all.len();
        (core::mem::replace(&mut self.counted, count) != count).then_some(count)
    }

    /// When [`Groups::look`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let is_any_told = self.all.values().any(|one| is_told(&one.group));
        // The log has to hear that nobody needs a person any more.
        let has_to_look = is_any_told || self.need > 0;
        let look_at = has_to_look.then(|| self.look_at.unwrap_or_default());
        let settle_at = self.settle_at.values().min().copied();
        look_at.into_iter().chain(settle_at).min()
    }

    /// Time alone can have changed something. Returns how many groups need a person, if
    /// these are others than the last time.
    pub fn look(&mut self, now: Duration) -> Option<usize> {
        if self.deadline().is_none_or(|at| now < at) {
            return None;
        }
        self.settle_at.retain(|_, at| *at > now);
        self.look_at = Some(now + LOOK);
        self.touch_all();
        let needs = |one: &&One| {
            let watched = self.watched(&one.group, now);
            matches!(
                watched,
                Watched::Alert { .. } | Watched::Silent { .. } | Watched::Gone
            )
        };
        let need = self.all.values().filter(needs).count();
        let is_new = need != core::mem::replace(&mut self.need, need);
        is_new.then_some(need)
    }

    pub fn chat_connected(&mut self) {
        self.gone.clear();
        for one in self.all.values_mut() {
            (one.shown, one.is_known) = (None, false);
        }
        self.touch_all();
    }

    /// Nobody waits for the rest any more, and nobody says it.
    pub fn chat_lost(&mut self) {
        self.leaving.clear();
        self.arriving = Arriving::default();
    }

    /// More parts of a group have to follow.
    pub fn is_telling(&self) -> bool {
        !self.leaving.is_empty()
    }

    pub fn next_part(&mut self) -> Option<AutomationEvent> {
        self.leaving.pop_front()
    }

    pub fn next_for_chat(&mut self, now: Duration) -> Option<AutomationEvent> {
        if self.is_telling() {
            return self.next_part();
        }
        if let Some(number) = self.gone.pop_first() {
            return Some(AutomationEvent::GroupGone(number));
        }
        while let Some(number) = self.changed.pop_first() {
            let Some(one) = self.all.get(&number) else {
                continue;
            };
            let watched = self.watched(&one.group, now);
            if one.shown == Some(watched) {
                continue;
            }
            let group = one.group.clone();
            let known = KnownGroup {
                number,
                group,
                watched,
            };
            let parts = in_parts(&known).into_iter();
            self.leaving = parts
                .map(|(data, last)| AutomationEvent::Group { data, last })
                .collect();
            if let Some(one) = self.all.get_mut(&number) {
                (one.shown, one.is_known) = (Some(watched), true);
            }
            return self.next_part();
        }
        None
    }
}

#[cfg(test)]
mod tests;
