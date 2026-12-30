//! Keeps the groups that a person made, and what the person changes until it is saved,
//! see docs/adr/0056-automation-beside-devices.md#groups

mod choice;
mod how;
mod line;
mod name;
mod picker;
mod steps;
mod switch;
pub(crate) mod words;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_elements::names::{has_letters, in_order};
use evolos_protocol::{
    AutomationRequest, Group, KnownGroup, MAX_GROUP_NAME, MAX_GROUPS, MAX_MEMBERS, Member, Parts,
    Tells, ThingId, Watched, in_parts,
};

pub(crate) use how::{How, Known, Part, value_name};
pub(crate) use name::{room_of_all, sort_of_contacts};
pub use steps::{GroupStep, Pick};
#[cfg(test)]
pub(crate) use switch::MOST_AT_ONCE;

use crate::words::plain;
use choice::Choice;
use switch::Run;

/// How long the cell may take to save something.
const PATIENCE: Duration = Duration::from_secs(90);

/// What a change is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum About {
    /// The things that are selected now.
    Choice,
    /// One answer about the group with this number.
    Group(u32),
}

/// Something that a person said and that is not saved yet.
struct Change {
    id: u32,
    about: About,
    at: Duration,
}

#[derive(Default)]
pub(crate) struct Groups {
    all: BTreeMap<u32, KnownGroup>,
    parts: Parts,
    changes: Vec<Change>,
    not_saved: Option<About>,
    pub choice: Option<Choice>,
    /// Its things are shown one by one.
    pub open: Option<u32>,
    /// The next picture begins with this one, because the person comes from it.
    pub to_show: Option<u32>,
    /// The switches of groups that a person used, the oldest one first. One for each group.
    pub runs: Vec<Run>,
    /// Somebody else removed the group that was open for a change.
    pub was_removed: bool,
    /// There was one that makes no sense, or too many.
    pub has_ignored: bool,
}

/// What came of news about a group.
pub(crate) enum News {
    Nothing,
    Changed,
    /// What the person chose is saved after all.
    Saved,
}

impl Groups {
    /// The cell sends everything again, and no answer comes any more. What was selected
    /// stays, because the numbers of groups stay too.
    pub fn clear(&mut self) {
        let was_saving = self.is_saving(About::Choice);
        let choice = self.choice.take().map(Choice::without_places);
        *self = Groups {
            not_saved: (was_saving && choice.is_some()).then_some(About::Choice),
            choice,
            open: self.open,
            ..Groups::default()
        };
    }

    pub fn get(&self, number: u32) -> Option<&KnownGroup> {
        self.all.get(&number)
    }

    pub fn all(&self) -> impl Iterator<Item = (u32, &KnownGroup)> {
        self.all.iter().map(|(number, known)| (*number, known))
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    /// The groups that fit the search. What needs a person is at the top.
    pub fn sorted(&self, words: &[&str]) -> Vec<(u32, &KnownGroup)> {
        let fits = |known: &KnownGroup| {
            let is_in = |word: &&str| {
                has_letters(&known.group.name, word) || has_letters(words::HEADING, word)
            };
            words.iter().all(is_in)
        };
        let mut all: Vec<_> = self.all().filter(|(_, known)| fits(known)).collect();
        all.sort_by(|(number, one), (other_number, other)| {
            let names = in_order(&one.group.name, &other.group.name);
            let ranks = rank(one).cmp(&rank(other));
            ranks.then(names).then(number.cmp(other_number))
        });
        all
    }

    /// How many members all groups but this one have.
    fn members_beside(&self, number: Option<u32>) -> usize {
        let others = self.all().filter(|(one, _)| Some(*one) != number);
        others.map(|(_, known)| known.group.members.len()).sum()
    }

    /// One more part of a group.
    pub fn learn(&mut self, data: &[u8], last: bool) -> News {
        let Some(whole) = self.parts.add::<KnownGroup>(data, last) else {
            return News::Nothing;
        };
        let Ok(mut known) = whole else {
            self.has_ignored = true;
            return News::Nothing;
        };
        let (number, group) = (known.number, &mut known.group);
        group.name = plain(&group.name).collect();
        clean(&mut group.members);
        clean(&mut group.turned);
        let is_nonsense = group.name.trim().is_empty() || group.name.len() > MAX_GROUP_NAME;
        let is_full = !self.all.contains_key(&number) && self.all.len() >= MAX_GROUPS;
        let members = self.members_beside(Some(number)) + group.members.len();
        if is_nonsense || is_full || members > MAX_MEMBERS {
            self.has_ignored = true;
            // What is known about it would be wrong now.
            self.remove(number);
            return News::Changed;
        }
        let was_saved = self.follow_choice(number, &known.group);
        let old = self.all.insert(number, known);
        let is_other = old.is_none_or(|old| old.group != self.all[&number].group);
        if is_other {
            self.not_saved
                .take_if(|about| *about == About::Group(number));
        }
        if was_saved {
            News::Saved
        } else {
            News::Changed
        }
    }

    /// Whether what a person chose was saved after all, although the answer did not
    /// come. Whatever else has changed comes into the choice.
    fn follow_choice(&mut self, number: u32, group: &Group) -> bool {
        let is_new = !self.all.contains_key(&number);
        let is_saving = self.is_saving(About::Choice);
        let Some(choice) = &mut self.choice else {
            return false;
        };
        let is_it = match &choice.before {
            Some((before, _)) => *before == number,
            None => is_new && choice.sent.is_some(),
        };
        if !is_it {
            return false;
        }
        if choice.sent.as_ref() != Some(group) {
            choice.follow(number, group);
            return false;
        }
        if is_saving {
            // The answer comes next.
            return false;
        }
        if choice.is_still(group) {
            return true;
        }
        choice.go_on_from(number, group);
        self.not_saved.take_if(|about| *about == About::Choice);
        false
    }

    /// Returns whether it was there.
    pub fn remove(&mut self, number: u32) -> bool {
        let was_there = self.all.remove(&number).is_some();
        let about = About::Group(number);
        self.changes.retain(|change| change.about != about);
        self.not_saved.take_if(|one| *one == about);
        self.open.take_if(|one| *one == number);
        let is_it = |choice: &mut Choice| choice.number() == Some(number);
        if let Some(choice) = self.choice.take_if(is_it) {
            self.was_removed = !choice.is_removing;
            self.forget_choice();
        }
        was_there
    }

    /// Nobody selects anything any more.
    pub fn forget_choice(&mut self) {
        self.choice = None;
        self.changes.retain(|change| change.about != About::Choice);
        self.not_saved.take_if(|about| *about == About::Choice);
    }

    /// The messages that save a group.
    fn save(
        &mut self,
        id: u32,
        about: About,
        number: Option<u32>,
        group: &Group,
        at: Duration,
    ) -> Vec<AutomationRequest> {
        self.begin(id, about, at);
        let parts = in_parts(group).into_iter();
        let parts = parts.map(|(data, last)| AutomationRequest::SaveGroup {
            id,
            number,
            data,
            last,
        });
        parts.collect()
    }

    fn begin(&mut self, id: u32, about: About, at: Duration) {
        self.changes.push(Change { id, about, at });
        (self.not_saved, self.was_removed) = (None, false);
    }

    /// What it was about, if it was about a group.
    pub fn answered(&mut self, id: u32, is_saved: bool) -> Option<About> {
        let place = self.changes.iter().position(|change| change.id == id)?;
        let about = self.changes.remove(place).about;
        if !is_saved {
            self.not_saved = Some(about);
            if let Some(choice) = &mut self.choice {
                choice.is_removing = false;
            }
        }
        Some(about)
    }

    pub fn tick(&mut self, now: Duration) {
        let is_late = |one: &Change| now.saturating_sub(one.at) >= PATIENCE;
        while let Some(late) = self.changes.iter().find(|one| is_late(one)) {
            self.answered(late.id, false);
        }
    }

    pub fn is_saving(&self, about: About) -> bool {
        self.changes.iter().any(|change| change.about == about)
    }

    pub fn is_waiting(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn is_not_saved(&self, about: About) -> bool {
        self.not_saved == Some(about)
    }
}

/// Others send this. Without the right order, two equal groups would look different.
fn clean<T: Ord>(all: &mut Vec<T>) {
    all.sort();
    all.dedup();
}

/// What needs a person is at the top.
pub(crate) fn rank(known: &KnownGroup) -> u8 {
    match known.watched {
        Watched::Alert { .. } => 0,
        Watched::Silent { .. } | Watched::Gone => 1,
        _ => 2,
    }
}

/// Whether EvolOS knows that the contacts of this group are windows or doors.
pub(crate) fn watches(group: &Group) -> bool {
    matches!(group.tells, Some(Tells::AfterAWhile | Tells::AtOnce))
}

/// The devices that are in a group as a whole.
fn whole_devices<'a>(members: impl IntoIterator<Item = &'a Member>) -> BTreeSet<[u8; 16]> {
    let devices = members.into_iter().filter_map(|member| match member {
        Member::Device(owner) => Some(*owner),
        Member::Thing(_) => None,
    });
    devices.collect()
}

/// A number for something that has no room in an action.
fn is_of(member: &Member, owner: [u8; 16]) -> bool {
    match member {
        Member::Thing(ThingId { owner: own, .. }) | Member::Device(own) => *own == owner,
    }
}

/// As much of a text as fits into the name of a group.
fn cut(text: &str, most: usize) -> String {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_end().into()
}
