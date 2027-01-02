//! What was wanted last from each thing, what each sensor is for, the groups, the nets with
//! their plans, and the views. Device management saves it and gives it back after a restart or on another EvolOS. It is
//! only compared and switches nothing.

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};
use evolos_device::MAX_NAME;
use evolos_protocol::{
    ControlRequest, Group, MAX_GROUP_NAME, MAX_GROUPS, MAX_MEMBERS, MAX_PLANS, MAX_TEXT,
    STATE_FORM, ThingId,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    groups::{self, MOST_TURNED, Numbered},
    placing::{Placed, Places},
    planned::{self, Planned, bytes},
    purpose::Purpose,
    watching::MOST_PURPOSES,
};

/// The first byte. Another one belongs to a version that this one cannot read.
const FORM: u8 = STATE_FORM;
/// What a state does not have is left out as before there was any, so an older EvolOS
/// beside this one can read it too.
const FORM_WITHOUT_PLACES: u8 = 5;
const FORM_WITHOUT_VIEWS: u8 = 4;
const FORM_WITHOUT_NETS: u8 = 3;
const FORM_WITHOUT_GROUPS: u8 = 2;
const FORM_WITHOUT_PURPOSES: u8 = 1;
/// More are left out, and still more if there are many purposes and groups.
pub const MOST_NOTES: usize = 1000;
const NOTE_BYTES: usize = 16 + 1 + MAX_NAME + 2;
/// The sensor, five numbers of up to three bytes, five single bytes and the name of
/// the device.
const PURPOSE_BYTES: usize = 16 + 1 + MAX_NAME + 4 * 3 + 5 + 1 + MAX_NAME;
/// The number of up to five bytes, the name, how many members and contacts follow, and
/// the two bytes of the answer.
const GROUP_BYTES: usize = 5 + 1 + MAX_GROUP_NAME + 2 + 2 + 2;
const TURNED_BYTES: usize = 16 + 1 + MAX_NAME;
/// One more byte says that it is a thing. A whole device is shorter.
const MEMBER_BYTES: usize = 1 + TURNED_BYTES;
/// How many groups there are, and the last number that was given.
const GROUPS_FRAME_BYTES: usize = 1 + 5;
const MOST_GROUPS_BYTES: usize = GROUPS_FRAME_BYTES
    + MAX_GROUPS * GROUP_BYTES
    + MAX_MEMBERS * MEMBER_BYTES
    + MOST_TURNED * TURNED_BYTES;
/// Device management drops what is longer. `Follower::MOST_STATE` in `sdk/unit`.
pub const MOST_BYTES: usize = 44_000;
/// The form and two numbers that say how many follow.
const FRAME_BYTES: usize = 1 + 2 + 2;
const _: () = assert!(FRAME_BYTES + MOST_NOTES * NOTE_BYTES <= MOST_BYTES);
const _: () = assert!(room_for_notes(MOST_PURPOSES, 0) >= 600);
/// If a person has said all that there is room for, only so many of the things that
/// they switched last are remembered. Usually, there are far fewer groups.
const _: () = assert!(room_for_notes(0, MOST_GROUPS_BYTES) >= 498);
const _: () = assert!(room_for_notes(MOST_PURPOSES, MOST_GROUPS_BYTES) >= 112);
/// What does not fit is found again as soon as its device says which rule it has.
const MOST_PLACES_BYTES: usize = 8_000;
/// Nets and plans are counted as they are written, together with all the rest that a person
/// said. What would leave room for fewer notes than this gets a no.
const LEAST_NOTES: usize = 100;

/// Part of what is saved, so it keeps its form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub on: bool,
    /// It was measured that way at least once.
    pub was_measured: bool,
}

pub type Notes = BTreeMap<ThingId, Wanted>;
pub type Purposes = BTreeMap<ThingId, Purpose>;

/// All that is saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub notes: Notes,
    pub purposes: Purposes,
    pub groups: Numbered,
    /// The last number that a group got, or 0. It never gets another one, also if none
    /// is left.
    pub last_group: u32,
    pub planned: Planned,
    /// The rules that Automation gave to devices.
    pub places: Places,
}

impl Saved {
    fn has_groups(&self) -> bool {
        !self.groups.is_empty() || self.last_group > 0
    }

    /// The length of all that a person said, apart from nets and plans.
    fn other_bytes(&self) -> usize {
        let purposes: Vec<&Purpose> = self.purposes.values().collect();
        FRAME_BYTES + bytes(&purposes) + bytes(&(&self.groups, self.last_group))
    }

    fn places_bytes(&self) -> usize {
        if self.places.is_empty() {
            0
        } else {
            bytes(&self.places)
        }
    }

    fn said_bytes(&self) -> usize {
        self.other_bytes() + self.planned.said_bytes()
    }

    /// How many notes have room beside the rest.
    fn room(&self) -> usize {
        if self.planned.is_worth_saving() {
            let said = self.other_bytes() + self.planned.bytes() + self.places_bytes();
            (MOST_BYTES.saturating_sub(said) / NOTE_BYTES).min(MOST_NOTES)
        } else {
            room_for_notes(self.purposes.len(), write_groups(self).len())
        }
    }
}

/// Whether so much may be saved.
fn fits(said_bytes: usize) -> bool {
    said_bytes + LEAST_NOTES * NOTE_BYTES <= MOST_BYTES
}

/// Whether a person can say this. What makes it shorter is always possible.
pub fn has_room(before: &Saved, after: &Saved) -> bool {
    let after = after.said_bytes();
    fits(after) || after <= before.said_bytes()
}

/// Purposes and groups are something that a person said, so the notes make room for
/// them. Those of the groups are counted as they are written.
const fn room_for_notes(purposes: usize, group_bytes: usize) -> usize {
    let said = FRAME_BYTES + purposes * PURPOSE_BYTES + group_bytes;
    let room = MOST_BYTES.saturating_sub(said) / NOTE_BYTES;
    if room < MOST_NOTES { room } else { MOST_NOTES }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unreadable {
    Damaged,
    /// Written by another version. Nothing may be written over it.
    Foreign,
}

#[derive(Default)]
pub struct Memory {
    /// About things that nobody has named yet. Empty once all of them are.
    pub waiting: Notes,
    /// What device management has, as far as Automation knows.
    kept: Saved,
    /// The channel is new, and it has not said what it still has.
    is_unsure: bool,
    /// It was not saved, so it has to go again, even if it is the same.
    is_lost: bool,
    /// Something was sent since the role or the channel began.
    has_sent: bool,
    /// There may be something else to save than that.
    is_stale: bool,
    is_foreign: bool,
    /// The parts that came so far.
    arriving: Vec<u8>,
    /// The parts that still have to go.
    leaving: VecDeque<ControlRequest>,
}

impl Memory {
    /// The channel is new, or everything comes again on it. What waits stays, and so
    /// does what was kept, for [`Memory::take`].
    pub fn disconnected(&mut self) {
        *self = Memory {
            waiting: core::mem::take(&mut self.waiting),
            kept: core::mem::take(&mut self.kept),
            is_unsure: true,
            is_stale: true,
            ..Memory::default()
        };
    }

    /// Automation runs on another EvolOS now, which has all of it.
    pub fn forget(&mut self) {
        *self = Memory {
            // Half of a state would be taken for a part of the next one.
            leaving: core::mem::take(&mut self.leaving),
            is_stale: true,
            ..Memory::default()
        };
    }

    /// More parts of a state have to come.
    pub fn is_arriving(&self) -> bool {
        !self.arriving.is_empty()
    }

    /// Everything, once the last part is here.
    pub fn receive(&mut self, data: &[u8], last: bool) -> Option<Result<Saved, Unreadable>> {
        // One byte too many is enough to know that it is too long.
        let room = (MOST_BYTES + 1).saturating_sub(self.arriving.len());
        self.arriving.extend(data.iter().take(room));
        if !last {
            return None;
        }
        let saved = read(&core::mem::take(&mut self.arriving));
        self.is_foreign = saved == Err(Unreadable::Foreign);
        Some(saved)
    }

    /// What counts from now on. That of device management does, unless it has the same
    /// about a thing as before: then the own one is newer, such as that of a wish in
    /// the moment when the line broke. With `is_late`, device management did not know
    /// this state before, so everything of the own one is newer.
    pub fn take(&mut self, state: Saved, own: Saved, is_late: bool) -> Saved {
        let mut all = state.clone();
        let is_newer = |id: &ThingId| is_late || state.notes.get(id) == self.kept.notes.get(id);
        all.notes
            .extend(own.notes.into_iter().filter(|(id, _)| is_newer(id)));
        // One that is not in the state was ended, unless the state is late.
        let is_newer = |id: &ThingId| {
            let theirs = state.purposes.get(id);
            is_late || theirs.is_some_and(|theirs| self.kept.purposes.get(id) == Some(theirs))
        };
        for (id, purpose) in own.purposes {
            let has_room = all.purposes.len() < MOST_PURPOSES || all.purposes.contains_key(&id);
            if has_room && is_newer(&id) && all.purposes.get(&id) != Some(&purpose) {
                let old = all.purposes.insert(id.clone(), purpose);
                if !fits(all.said_bytes()) {
                    all.purposes.remove(&id);
                    all.purposes.extend(old.map(|old| (id, old)));
                }
            }
        }
        // The same, but not more than there is room for.
        for (number, group) in own.groups {
            let theirs = state.groups.get(&number);
            let is_newer =
                is_late || theirs.is_some_and(|one| self.kept.groups.get(&number) == Some(one));
            if is_newer && theirs != Some(&group) {
                let old = all.groups.insert(number, group);
                if !groups::have_room(&all.groups) || !fits(all.said_bytes()) {
                    all.groups.remove(&number);
                    all.groups.extend(old.map(|old| (number, old)));
                }
            }
        }
        all.last_group = state.last_group.max(own.last_group);
        let others = all.other_bytes();
        let fits = |planned: &Planned| fits(others + planned.said_bytes());
        (all.planned).take(own.planned, &self.kept.planned, is_late, fits);
        if is_late || state.places == self.kept.places {
            all.places = own.places;
        }
        self.kept = state;
        // What was sent before this came can have replaced it, so all of it goes again.
        self.is_lost |= core::mem::take(&mut self.has_sent);
        self.is_unsure = false;
        self.is_stale = true;
        all
    }

    /// There may be something new to save, or something is gone.
    pub fn changed(&mut self) {
        self.is_stale = true;
    }

    /// Device management could not save the last one.
    pub fn not_kept(&mut self) {
        (self.is_lost, self.is_stale) = (true, true);
    }

    /// Whether [`Memory::keep`] has something to compare.
    pub fn is_stale(&self) -> bool {
        self.is_stale && !self.is_foreign && self.arriving.is_empty()
    }

    /// Another version wrote what is saved, so nothing new can be.
    pub fn is_foreign(&self) -> bool {
        self.is_foreign
    }

    /// Sends it on its way if it is something else than the last time, or if somebody
    /// waits to hear that it is saved. Returns whether it did.
    ///
    /// Only what a person waits for is saved at once. All else can take ten seconds until
    /// it is on the stick, also that a plan switched something on for a while: if the power
    /// fails before that, nobody knows its end after the restart, and it stays on. That is
    /// on purpose, because plans start often, and device management saves only a few states
    /// in a row at once, which are for what a person wrote.
    pub fn keep(&mut self, mut new: Saved, is_awaited: bool) -> bool {
        self.is_stale = false;
        if core::mem::take(&mut self.is_unsure) {
            self.kept = Saved::default();
        }
        let still = &mut new.planned.still;
        if !still.is_empty() {
            // It is worth more than a note, because nobody else would switch it off.
            let still = core::mem::take(still);
            let said = new.other_bytes() + new.planned.bytes();
            new.planned.still = planned::first(still, MOST_BYTES.saturating_sub(said));
        }
        if !new.planned.is_worth_saving() {
            // It is not written then, so it is no news either.
            new.planned.zone.clear();
            new.places.clear();
        }
        let said = new.other_bytes() + new.planned.bytes();
        let room = MOST_BYTES.saturating_sub(said).min(MOST_PLACES_BYTES);
        while new.places_bytes() > room {
            new.places.pop_last();
        }
        let room = new.room();
        while new.notes.len() > room {
            new.notes.pop_last();
        }
        let is_lost = core::mem::take(&mut self.is_lost);
        if new == self.kept && !is_awaited && !is_lost {
            return false;
        }
        let data = write(&new);
        let count = data.chunks(MAX_TEXT).count();
        let parts = data.chunks(MAX_TEXT).enumerate();
        self.leaving = parts
            .map(|(at, part)| ControlRequest::Keep {
                data: part.to_vec(),
                last: at + 1 == count,
                at_once: is_awaited,
            })
            .collect();
        self.kept = new;
        self.has_sent = true;
        true
    }

    pub fn next(&mut self) -> Option<ControlRequest> {
        self.leaving.pop_front()
    }

    pub fn is_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }
}

fn write(saved: &Saved) -> Vec<u8> {
    let purposes: Vec<&Purpose> = saved.purposes.values().collect();
    let has_nets = saved.planned.is_worth_saving();
    // Rules on devices come only from plans.
    let has_places = has_nets && !saved.places.is_empty();
    let written = if has_nets {
        let form = match (has_places, saved.planned.has_views()) {
            (true, _) => FORM,
            (false, true) => FORM_WITHOUT_PLACES,
            (false, false) => FORM_WITHOUT_VIEWS,
        };
        postcard::to_allocvec(&(form, &saved.notes, purposes))
    } else if saved.has_groups() {
        postcard::to_allocvec(&(FORM_WITHOUT_NETS, &saved.notes, purposes))
    } else if !purposes.is_empty() {
        postcard::to_allocvec(&(FORM_WITHOUT_GROUPS, &saved.notes, purposes))
    } else {
        postcard::to_allocvec(&(FORM_WITHOUT_PURPOSES, &saved.notes))
    };
    let mut data = written.expect("it can always be written");
    data.extend(write_groups(saved));
    if has_nets {
        data.extend(saved.planned.write(has_places || saved.planned.has_views()));
    }
    if has_places {
        let written = postcard::to_allocvec(&saved.places);
        data.extend(written.expect("it can always be written"));
    }
    data
}

/// What follows after the purposes, if there is anything.
fn write_groups(saved: &Saved) -> Vec<u8> {
    if !saved.has_groups() && !saved.planned.is_worth_saving() {
        return Vec::new();
    }
    let written = postcard::to_allocvec(&(&saved.groups, saved.last_group));
    written.expect("it can always be written")
}

/// Another EvolOS may have written it, so nothing in it is believed.
fn read(data: &[u8]) -> Result<Saved, Unreadable> {
    let Some((form, rest)) = data.split_first() else {
        return Ok(Saved::default());
    };
    if !(FORM_WITHOUT_PURPOSES..=FORM).contains(form) {
        return Err(Unreadable::Foreign);
    }
    if data.len() > MOST_BYTES {
        return Err(Unreadable::Damaged);
    }
    let (notes, rest) = read_all::<(ThingId, Wanted)>(rest, MOST_NOTES)?;
    let (purposes, rest) = match *form {
        FORM_WITHOUT_PURPOSES => (Vec::new(), rest),
        _ => read_all::<Purpose>(rest, MOST_PURPOSES)?,
    };
    let (groups, last_group, rest) = match *form {
        FORM_WITHOUT_NETS | FORM_WITHOUT_VIEWS | FORM_WITHOUT_PLACES | FORM => read_groups(rest)?,
        _ => (Numbered::new(), 0, rest),
    };
    let (planned, rest) = match *form {
        FORM_WITHOUT_VIEWS | FORM_WITHOUT_PLACES | FORM => {
            planned::read(rest, *form >= FORM_WITHOUT_PLACES)?
        }
        _ => (Planned::default(), rest),
    };
    let (places, rest) = match *form {
        FORM => read_all::<(ThingId, Vec<Placed>)>(rest, MAX_PLANS)?,
        _ => (Vec::new(), rest),
    };
    let count = places.len();
    let places: Places = places.into_iter().collect();
    let is_good = notes.iter().all(|(id, _)| id.name.len() <= MAX_NAME)
        && purposes.iter().all(|one| one.check().is_ok())
        // None may come twice.
        && places.len() == count
        && places.keys().all(|id| id.name.len() <= MAX_NAME)
        && places.values().all(|rules| !rules.is_empty())
        && rest.is_empty();
    let purposes = purposes.into_iter().map(|one| (one.sensor.clone(), one));
    let saved = || Saved {
        notes: notes.into_iter().collect(),
        purposes: purposes.collect(),
        groups,
        last_group,
        planned,
        places,
    };
    is_good.then(saved).ok_or(Unreadable::Damaged)
}

fn read_groups(data: &[u8]) -> Result<(Numbered, u32, &[u8]), Unreadable> {
    let (all, rest) = read_all::<(u32, Group)>(data, MAX_GROUPS)?;
    let (last, rest) = postcard::take_from_bytes(rest).map_err(|_| Unreadable::Damaged)?;
    let is_good =
        |(number, group): &(u32, Group)| (1..=last).contains(number) && groups::is_good(group);
    let count = all.len();
    let are_good = all.iter().all(is_good);
    let groups: Numbered = all.into_iter().collect();
    // None may come twice.
    let is_whole = groups.len() == count && groups::have_room(&groups);
    match are_good && is_whole {
        true => Ok((groups, last, rest)),
        false => Err(Unreadable::Damaged),
    }
}

/// One after the other, because the number before them can say anything.
pub fn read_all<T: DeserializeOwned>(
    data: &[u8],
    most: usize,
) -> Result<(Vec<T>, &[u8]), Unreadable> {
    let damaged = |_| Unreadable::Damaged;
    let (count, mut data) = postcard::take_from_bytes::<usize>(data).map_err(damaged)?;
    if count > most {
        return Err(Unreadable::Damaged);
    }
    let mut all = Vec::new();
    for _ in 0..count {
        let (one, rest) = postcard::take_from_bytes(data).map_err(damaged)?;
        all.push(one);
        data = rest;
    }
    Ok((all, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{Member, OutputRule, RuleWhen, Tells, Use};
    use std::{format, string::String, vec};

    fn thing(name: impl Into<String>) -> ThingId {
        let name = name.into();
        ThingId {
            owner: [0xFF; 16],
            name,
        }
    }

    fn wanted(on: bool, was_measured: bool) -> Wanted {
        Wanted { on, was_measured }
    }

    fn only(notes: Notes) -> Saved {
        Saved {
            notes,
            ..Saved::default()
        }
    }

    fn with_purposes(notes: Notes, purposes: impl IntoIterator<Item = Purpose>) -> Saved {
        let purposes = purposes.into_iter().map(|one| (one.sensor.clone(), one));
        Saved {
            notes,
            purposes: purposes.collect(),
            ..Saved::default()
        }
    }

    fn freezer(name: impl Into<String>) -> Purpose {
        Purpose::new(thing(name), "Board".into(), Use::Freezer)
    }

    /// Saved on sticks and sent to other EvolOS, so these bytes never change.
    #[test]
    fn what_is_saved_keeps_its_form() {
        assert_eq!(write(&Saved::default()), [1, 0]);
        let notes = only(Notes::from([
            (thing("fan"), wanted(false, true)),
            (thing("light"), wanted(true, false)),
        ]));
        let mut data = vec![1, 2];
        data.extend([0xFF; 16]);
        data.extend(b"\x03fan\x00\x01");
        data.extend([0xFF; 16]);
        data.extend(b"\x05light\x01\x00");
        assert_eq!(write(&notes), data);
        assert_eq!(read(&data), Ok(notes.clone()));
        assert_eq!(read(&[]), Ok(Saved::default()));

        let mut purpose = freezer("5F");
        (purpose.has_settled, purpose.is_quiet) = (true, false);
        let saved = with_purposes(notes.notes.clone(), [purpose]);
        data[0] = 2;
        data.push(1);
        data.extend([0xFF; 16]);
        // The freezer, above -12 degrees until -14 for 1200 seconds, silent for 1800.
        data.extend(b"\x025F\x00\x01\x00\xBF\xBB\x01\xDF\xDA\x01\xB0\x09\x88\x0E\x01\x00\x05Board");
        assert_eq!(write(&saved), data);
        assert_eq!(read(&data), Ok(saved.clone()));

        // The last number that was given stays, also without any group.
        let mut saved = Saved {
            last_group: 300,
            ..saved
        };
        data[0] = 3;
        let without = [&data[..], b"\x00\xAC\x02"].concat();
        assert_eq!(write(&saved), without);
        assert_eq!(read(&without), Ok(saved.clone()));
        let group = Group {
            name: "Garden".into(),
            members: vec![Member::Thing(thing("door")), Member::Device([0xFE; 16])],
            tells: Some(Tells::AtOnce),
            turned: vec![thing("door")],
        };
        saved.groups.insert(9, group);
        data.extend(b"\x01\x09\x06Garden\x02\x00");
        data.extend([0xFF; 16]);
        data.extend(b"\x04door\x01");
        data.extend([0xFE; 16]);
        data.extend(b"\x01\x02\x01");
        data.extend([0xFF; 16]);
        data.extend(b"\x04door\xAC\x02");
        assert_eq!(write(&saved), data);
        assert_eq!(read(&data), Ok(saved));
    }

    #[test]
    fn a_zone_alone_changes_no_byte() {
        let notes = Notes::from([(thing("light"), wanted(true, true))]);
        let states = [
            only(notes.clone()),
            with_purposes(notes.clone(), [freezer("5F")]),
            with_groups([(2, group("Garden", [thing("door")]))]),
        ];
        for (form, without) in (1..).zip(states) {
            let mut with = without.clone();
            with.planned.zone = "Europe/Berlin".into();
            let data = write(&without);
            assert_eq!(data[0], form);
            assert_eq!(write(&with), data);
            // It is no news either.
            let mut memory = Memory::default();
            assert!(memory.keep(without.clone(), false));
            assert!(!memory.keep(with.clone(), false));

            with.planned.last_plan = 1;
            let data = write(&with);
            assert_eq!(data[0], FORM_WITHOUT_VIEWS);
            assert_eq!(read(&data), Ok(with.clone()));
            assert!(memory.keep(with, false));
        }
    }

    fn placed(plan: u32) -> Placed {
        let when = RuleWhen::Pressed {
            input: thing("button"),
            time: 300,
        };
        let rule = OutputRule {
            runs: true,
            when,
            longest: None,
        };
        Placed { plan, rule }
    }

    /// An older EvolOS reads all of it until the first rule is on a device.
    #[test]
    fn rules_on_devices_follow_after_the_rest() {
        let mut saved = Saved::default();
        saved.planned.last_plan = 9;
        let mut data = write(&saved);
        assert_eq!(data[0], FORM_WITHOUT_VIEWS);
        saved.places.insert(thing("lamp"), vec![placed(9)]);
        data[0] = FORM;
        // No views, and no number of one.
        data.extend([0, 0]);
        data.push(1);
        data.extend([0xFF; 16]);
        data.extend(b"\x04lamp\x01\x09\x01\x00");
        data.extend([0xFF; 16]);
        data.extend(b"\x06button\xAC\x02\x00");
        assert_eq!(write(&saved), data);
        assert_eq!(read(&data), Ok(saved));
        for end in data.len() - 10..data.len() {
            assert_eq!(read(&data[..end]), Err(Unreadable::Damaged));
        }
    }

    /// Both are parts that an older EvolOS does not know, one after the other.
    #[test]
    fn views_and_rules_on_devices_are_kept_together() {
        let mut saved = Saved::default();
        let view = evolos_protocol::RoomView {
            name: "Hall".into(),
            net: 1,
            ..Default::default()
        };
        saved.planned.put_view(3, Some(view));
        saved.planned.last_view = 3;
        let data = write(&saved);
        assert_eq!(data[0], FORM_WITHOUT_PLACES);
        assert_eq!(read(&data), Ok(saved.clone()));
        saved.places.insert(thing("lamp"), vec![placed(9)]);
        let data = write(&saved);
        assert_eq!(data[0], FORM);
        assert_eq!(read(&data), Ok(saved));
    }

    #[test]
    fn rules_on_devices_leave_room_for_the_rest() {
        let mut saved = Saved::default();
        saved.planned.last_plan = 9;
        let places =
            (0..MAX_PLANS).map(|number| (thing(format!("{number:0>32}")), vec![placed(9)]));
        saved.places = places.collect();
        let mut memory = Memory::default();
        assert!(memory.keep(saved, false));
        let count = memory.kept.places.len();
        assert!((50..MAX_PLANS).contains(&count), "{count}");
        assert!(write(&memory.kept).len() <= MOST_PLACES_BYTES + 100);
    }

    /// What this EvolOS noted while the line was broken is newer.
    #[test]
    fn places_come_from_whoever_knows_more() {
        let mut state = Saved::default();
        state.planned.last_plan = 9;
        let mut own = state.clone();
        own.places.insert(thing("lamp"), vec![placed(9)]);
        let taken = Memory::default().take(state.clone(), own.clone(), false);
        assert_eq!(taken.places, own.places, "nothing changed there");
        let taken = Memory::default().take(own.clone(), state, false);
        assert_eq!(taken.places, own.places, "another EvolOS did it");
    }

    fn group(name: impl Into<String>, members: impl IntoIterator<Item = ThingId>) -> Group {
        Group {
            name: name.into(),
            members: members.into_iter().map(Member::Thing).collect(),
            tells: Some(Tells::AfterAWhile),
            turned: Vec::new(),
        }
    }

    fn with_groups(all: impl IntoIterator<Item = (u32, Group)>) -> Saved {
        let groups: Numbered = all.into_iter().collect();
        Saved {
            last_group: groups.keys().last().copied().unwrap_or_default(),
            groups,
            ..Saved::default()
        }
    }

    /// As many of everything as a person can say.
    #[test]
    fn the_longest_groups_fit_and_leave_room_for_notes() {
        let long = |number: usize| thing(format!("{number:0>MAX_NAME$}"));
        let each = MAX_MEMBERS / MAX_GROUPS;
        let groups = (0..MAX_GROUPS).map(|at| {
            let members = (at * each..(at + 1) * each).map(long);
            let mut group = group("x".repeat(MAX_GROUP_NAME), members.clone());
            group.turned = members.take(MOST_TURNED / MAX_GROUPS).collect();
            assert!(groups::is_good(&group));
            (u32::MAX - at as u32, group)
        });
        let groups = with_groups(groups);
        assert!(groups::have_room(&groups.groups));
        let purposes = (0..MOST_PURPOSES).map(|number| {
            let mut purpose = freezer(long(number).name);
            purpose.from = long(0).name;
            purpose
        });
        let notes = (0..MOST_NOTES).map(|number| (long(number), wanted(true, true)));
        let all = Saved {
            groups: groups.groups,
            last_group: u32::MAX,
            ..with_purposes(notes.collect(), purposes)
        };
        assert!(write_groups(&all).len() <= MOST_GROUPS_BYTES);
        let mut memory = Memory::default();
        assert!(memory.keep(all.clone(), true));
        let data = write(&memory.kept);
        assert!(data.len() <= MOST_BYTES, "{}", data.len());
        let saved = read(&data).unwrap();
        assert!(saved.notes.len() >= 112, "{}", saved.notes.len());
        assert_eq!(saved.purposes, all.purposes);
        assert_eq!((saved.groups, saved.last_group), (all.groups, u32::MAX));
    }

    #[test]
    fn groups_that_nobody_could_have_said_are_not_believed() {
        let two = || [thing("a"), thing("b")];
        let good = with_groups([(1, group("Windows", two())), (4, group("Doors", two()))]);
        let data = write(&good);
        assert_eq!(read(&data), Ok(good.clone()));
        for end in 1..data.len() {
            assert_eq!(read(&data[..end]), Err(Unreadable::Damaged), "{end}");
        }
        let long = || "x".repeat(MAX_NAME + 1);
        let broken: [fn(&mut Group); 9] = [
            |one| one.name.clear(),
            |one| one.name = " Windows".into(),
            |one| one.name = "Win\ndows".into(),
            |one| one.name = "x".repeat(MAX_GROUP_NAME + 1),
            |one| one.members.clear(),
            |one| one.members.reverse(),
            |one| one.members.push(one.members[1].clone()),
            |one| one.turned = vec![thing("c")],
            |one| one.turned = vec![thing("a"), thing("a")],
        ];
        let change = |change: &dyn Fn(&mut Saved)| {
            let mut saved = good.clone();
            change(&mut saved);
            assert_eq!(read(&write(&saved)), Err(Unreadable::Damaged), "{saved:?}");
        };
        for broken in broken {
            change(&|saved| broken(saved.groups.get_mut(&1).unwrap()));
        }
        change(&|saved| _ = saved.groups.insert(2, group("Long", [thing(long())])));
        change(&|saved| saved.last_group = 3);
        change(&|saved| _ = saved.groups.insert(0, group("None", two())));
        let many = |saved: &mut Saved, count| {
            saved.last_group = 1000;
            let new = (0..count).map(|number| (number + 10, group("Many", two())));
            saved.groups.extend(new);
        };
        change(&|saved| many(saved, MAX_GROUPS as u32 - 1));
        let full = (0..MAX_MEMBERS).map(|number| thing(format!("{number:0>4}")));
        change(&|saved| _ = saved.groups.insert(3, group("Full", full.clone())));
        change(&|saved| {
            let mut full = group("Turned", full.clone().take(MOST_TURNED + 1));
            full.turned = (0..=MOST_TURNED)
                .map(|number| thing(format!("{number:0>4}")))
                .collect();
            saved.groups.insert(3, full);
        });

        // The same number twice.
        let twice: Vec<(u32, Group)> = [1, 1].map(|one| (one, group("Same", two()))).into();
        let mut data = vec![FORM_WITHOUT_NETS, 0, 0];
        data.extend(postcard::to_allocvec(&(twice, 1u32)).unwrap());
        assert_eq!(read(&data), Err(Unreadable::Damaged));
    }

    #[test]
    fn groups_of_two_evolos_become_one_list_as_purposes_do() {
        let of = |name: &str| group(name, [thing("a")]);
        let first = with_groups([(1, of("Old")), (2, of("Mine"))]);
        let mut memory = Memory::default();
        memory.take(first.clone(), Saved::default(), false);
        // One is newer here, one was changed there, one ended there, and one is new.
        let own = with_groups([(1, of("Here")), (2, of("Mine")), (3, of("Ended"))]);
        let theirs = with_groups([(1, of("Old")), (2, of("There")), (7, of("New"))]);
        let all = memory.take(theirs, own.clone(), false);
        let expected = [(1, of("Here")), (2, of("There")), (7, of("New"))];
        assert_eq!(all, with_groups(expected));

        // The stick was slow. What was said since then is newer, but only so much.
        let many = (1..=MAX_GROUPS as u32).map(|number| (number, of("Theirs")));
        let mut own = own;
        own.groups.insert(60, of("Too many"));
        own.last_group = 60;
        let all = Memory::default().take(with_groups(many), own, true);
        assert_eq!((all.groups.len(), all.last_group), (MAX_GROUPS, 60));
        assert_eq!(all.groups[&1], of("Here"));
        assert_eq!(all.groups[&50], of("Theirs"));
    }

    #[test]
    fn the_longest_state_fits() {
        let long = |number: usize| format!("{number:0>MAX_NAME$}");
        let notes = || (0..MOST_NOTES).map(|number| (thing(long(number)), wanted(true, true)));
        let purposes = |count| {
            (0..count).map(|number| {
                let mut purpose = freezer(long(number));
                let limit = purpose.limit.as_mut().unwrap();
                (limit.at, limit.well, limit.lasts) = (-99_999, -100_000, 86_400);
                (purpose.silence, purpose.from) = (86_400, long(0));
                assert_eq!(purpose.check(), Ok(()));
                purpose
            })
        };
        for (count, expected) in [(0, MOST_NOTES), (1, MOST_NOTES), (MOST_PURPOSES, 600)] {
            // In parts, there and back.
            let (mut from, mut to) = (Memory::default(), Memory::default());
            assert!(from.keep(with_purposes(notes().collect(), purposes(count)), false));
            let (mut arrived, mut length) = (None, 0);
            while let Some(ControlRequest::Keep {
                data,
                last,
                at_once,
            }) = from.next()
            {
                assert!(!at_once && arrived.is_none() && data.len() <= MAX_TEXT);
                length += data.len();
                arrived = to.receive(&data, last);
            }
            let arrived = arrived.unwrap().unwrap();
            assert_eq!(arrived, from.kept);
            assert_eq!(arrived.purposes.len(), count, "a person said each of them");
            assert!(arrived.notes.len() >= expected, "{}", arrived.notes.len());
            assert!(length <= MOST_BYTES, "{length}");
            let most = arrived.notes.len() * NOTE_BYTES + count * PURPOSE_BYTES + FRAME_BYTES;
            assert!(length <= most && most - length <= 2, "{length} of {most}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_not_believed() {
        let notes = only(Notes::from([(thing("light"), wanted(true, true))]));
        let good = write(&with_purposes(notes.notes.clone(), [freezer("5F")]));
        for end in 1..good.len() {
            assert_eq!(read(&good[..end]), Err(Unreadable::Damaged), "{end}");
        }
        let broken: [fn(&mut Purpose); 3] = [
            |one| one.silence = 0,
            |one| one.sensor.name = "x".repeat(MAX_NAME + 1),
            |one| one.from = "x".repeat(MAX_NAME + 1),
        ];
        for change in broken {
            let mut purpose = freezer("5F");
            change(&mut purpose);
            let state = write(&with_purposes(Notes::new(), [purpose]));
            assert_eq!(read(&state), Err(Unreadable::Damaged));
        }
        let many = (0..=MOST_PURPOSES).map(|number| freezer(format!("{number}")));
        let state = write(&with_purposes(Notes::new(), many));
        assert_eq!(read(&state), Err(Unreadable::Damaged));

        let good = write(&notes);
        for end in 1..good.len() {
            assert_eq!(read(&good[..end]), Err(Unreadable::Damaged), "{end}");
        }
        let mut long = good.clone();
        long.push(0);
        assert_eq!(read(&long), Err(Unreadable::Damaged));
        let mut other = good.clone();
        *other.last_mut().unwrap() = 2;
        assert_eq!(read(&other), Err(Unreadable::Damaged), "no yes and no no");
        for form in [0, FORM + 1, u8::MAX] {
            other[0] = form;
            assert_eq!(read(&other), Err(Unreadable::Foreign));
        }
        let name = "x".repeat(MAX_NAME + 1);
        let notes = only(Notes::from([(thing(name), wanted(true, true))]));
        assert_eq!(read(&write(&notes)), Err(Unreadable::Damaged));

        let many = (0..=MOST_NOTES).map(|number| (thing(format!("{number}")), wanted(true, true)));
        assert_eq!(
            read(&write(&only(many.collect()))),
            Err(Unreadable::Damaged)
        );
        // It says that there are more than any memory can hold.
        let mut huge = vec![FORM];
        huge.extend([0xFF; 9]);
        huge.push(1);
        assert_eq!(read(&huge), Err(Unreadable::Damaged));
    }

    #[test]
    fn too_many_parts_take_no_memory() {
        for (form, expected) in [(FORM, Unreadable::Damaged), (9, Unreadable::Foreign)] {
            let mut memory = Memory::default();
            for _ in 0..1000 {
                assert_eq!(memory.receive(&[form; MAX_TEXT], false), None);
                assert!(memory.arriving.len() <= MOST_BYTES + 1);
            }
            assert_eq!(memory.receive(&[], true), Some(Err(expected)));
            // The next one begins anew.
            assert_eq!(memory.receive(&[1, 0], true), Some(Ok(Saved::default())));
        }
    }

    #[test]
    fn random_bytes_are_read_without_harm() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as usize
        };
        let names = (0..5).map(|number| (thing(format!("{number}")), wanted(true, false)));
        let purposes = (0..5).map(|number| freezer(format!("{number}")));
        let groups = (1..5).map(|number| (number, group("Doors", [thing("a"), thing("b")])));
        let groups = with_groups(groups);
        let good = write(&Saved {
            groups: groups.groups,
            last_group: groups.last_group,
            ..with_purposes(names.collect(), purposes)
        });
        for _ in 0..20_000 {
            let mut data = good.clone();
            for _ in 0..=random() % 4 {
                let at = random() % data.len();
                data[at] = random() as u8;
            }
            if let Ok(saved) = read(&data) {
                assert!(saved.notes.len() <= MOST_NOTES);
                assert!(saved.notes.keys().all(|id| id.name.len() <= MAX_NAME));
                assert!(saved.purposes.values().all(|one| one.check().is_ok()));
                assert!(saved.groups.values().all(groups::is_good));
                assert!(groups::have_room(&saved.groups));
            }
            let length = random() % 200;
            let mut data: Vec<u8> = (0..length).map(|_| random() as u8).collect();
            data.insert(0, FORM);
            let _ = read(&data);
        }
    }
}
