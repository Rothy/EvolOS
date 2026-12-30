//! What a person selects for a group, until it is saved or cancelled.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use core::cmp::Ordering;
use evolos_elements::{
    editor::Editor,
    names::{has_letters, in_order, same_letters},
};
use evolos_protocol::{
    Group, MAX_GROUP_NAME, MAX_GROUPS, MAX_MEMBERS, Member, Tells, ThingId, ThingKind,
};

use super::{
    Part, Pick, cut,
    steps::{name_editor, search_words, small_search},
    words,
};
use crate::{cards, rooms, state::Automation};

pub(crate) struct Choice {
    /// The group that is changed, as it is saved now.
    pub before: Option<(u32, Group)>,
    /// It can have things that do not exist any more.
    pub picked: BTreeSet<Member>,
    pub name: Editor,
    /// The person has written a name, so it does not follow the selection any more.
    pub is_named: bool,
    /// Only for a group that is changed. A new one asks once it is there.
    pub tells: Option<Tells>,
    pub is_asked_to_remove: bool,
    pub is_removing: bool,
    /// The person went somewhere else, and can go on with it.
    pub is_aside: bool,
    /// The group did not come back after Automation started again.
    pub is_gone: bool,
    /// The contacts that are the other way round. The person does not change them here.
    pub turned: Vec<ThingId>,
    /// Somebody else changed the group meanwhile, so the selection begins anew.
    pub is_new_elsewhere: bool,
    /// What was sent to be saved.
    pub sent: Option<Group>,
    /// The person used the keyboard when it was sent. While it is saved, there is nothing
    /// that could have the focus.
    pub has_keyboard: bool,
    /// How often the places changed without the person.
    pub moves: u32,

    /// Everything below follows from what is selected and from the list.
    pub is_stale: bool,
    /// What is saved: without what does not exist any more.
    pub selected: Vec<Member>,
    pub suggested: String,
    /// The first ones of them, for a person.
    pub names: String,
    pub has_contacts: bool,
    pub rows: Option<Vec<Row>>,
}

/// One line of the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// What does not exist any more is below this.
    Missing,
    /// The room of this thing or value begins. Without one, the last room.
    Room(Option<Pick>),
    /// All of the device that this thing or value belongs to.
    Device([u8; 16], Pick),
    One(Pick),
}

struct Found<'a> {
    id: &'a ThingId,
    room: Option<&'a str>,
    from: &'a str,
    name: &'a str,
    pick: Pick,
    /// Things come before values.
    is_value: bool,
}

impl Found<'_> {
    /// By room, and there by device.
    fn compare(&self, other: &Found) -> Ordering {
        let rooms = match (self.room, other.room) {
            (Some(one), Some(two)) => in_order(one, two).then_with(|| same_letters(one, two)),
            (one, two) => two.is_some().cmp(&one.is_some()),
        };
        rooms
            .then_with(|| in_order(self.from, other.from))
            .then_with(|| self.id.owner.cmp(&other.id.owner))
            .then(self.is_value.cmp(&other.is_value))
            .then_with(|| in_order(self.name, other.name))
            .then_with(|| self.id.name.cmp(&other.id.name))
    }

    fn is_in_room_of(&self, other: &Found) -> bool {
        match (self.room, other.room) {
            (Some(one), Some(two)) => same_letters(one, two).is_eq(),
            (one, two) => one.is_some() == two.is_some(),
        }
    }
}

impl Choice {
    pub fn new() -> Choice {
        Choice {
            before: None,
            picked: BTreeSet::new(),
            name: name_editor(""),
            is_named: false,
            tells: None,
            is_asked_to_remove: false,
            is_removing: false,
            is_aside: false,
            is_gone: false,
            turned: Vec::new(),
            is_new_elsewhere: false,
            sent: None,
            has_keyboard: false,
            moves: 0,
            is_stale: true,
            selected: Vec::new(),
            suggested: String::new(),
            names: String::new(),
            has_contacts: false,
            rows: None,
        }
    }

    pub fn of(number: u32, group: &Group) -> Choice {
        Choice {
            picked: group.members.iter().cloned().collect(),
            name: name_editor(&group.name),
            is_named: true,
            tells: group.tells,
            turned: group.turned.clone(),
            before: Some((number, group.clone())),
            ..Choice::new()
        }
    }

    pub fn number(&self) -> Option<u32> {
        self.before.as_ref().map(|(number, _)| *number)
    }

    pub fn member_before(&self, place: u32) -> Option<&Member> {
        let (_, before) = self.before.as_ref()?;
        before.members.get(place as usize)
    }

    /// The list is empty until the cell has sent it again.
    pub fn without_places(mut self) -> Choice {
        self.is_removing = false;
        self.things_changed();
        self
    }

    pub fn things_changed(&mut self) {
        (self.is_stale, self.rows) = (true, None);
        self.moves = self.moves.wrapping_add(1);
    }

    /// The group that is changed here is another one now.
    pub fn follow(&mut self, number: u32, group: &Group) {
        let Some((_, before)) = &self.before else {
            return;
        };
        if before.name == group.name && before.members == group.members {
            // What is selected here still fits.
            if self.tells == before.tells {
                self.tells = group.tells;
            }
            self.turned.clone_from(&group.turned);
            self.before = Some((number, group.clone()));
            return;
        }
        *self = Choice {
            is_aside: self.is_aside,
            is_new_elsewhere: true,
            moves: self.moves.wrapping_add(1),
            ..Choice::of(number, group)
        };
    }

    /// Whether the person has changed nothing since this was sent.
    pub fn is_still(&self, sent: &Group) -> bool {
        // Only an answer about contacts is sent.
        let is_unsent = sent.tells.is_none() && !self.has_contacts;
        (!self.is_named || self.own_name() == sent.name)
            && (self.tells == sent.tells || is_unsent)
            && self.picked.iter().eq(&sent.members)
    }

    /// This is saved now, and the person has selected something else since.
    pub fn go_on_from(&mut self, number: u32, group: &Group) {
        self.turned.clone_from(&group.turned);
        (self.before, self.sent) = (Some((number, group.clone())), None);
        self.is_gone = false;
        self.things_changed();
    }

    /// The group does not exist any more, so it can only be made again.
    pub fn make_new(&mut self) {
        (self.before, self.sent) = (None, None);
        (self.is_gone, self.is_asked_to_remove) = (true, false);
        self.things_changed();
    }

    /// Whether nothing would be lost without it.
    pub fn is_untouched(&self) -> bool {
        let name = self.name.text();
        match &self.before {
            Some((_, group)) => {
                let is_same = self.name.text() == group.name && self.tells == group.tells;
                is_same && self.picked.iter().eq(&group.members)
            }
            None => self.picked.is_empty() && (!self.is_named || name.trim().is_empty()),
        }
    }

    /// What the person called it, or else what EvolOS suggests.
    fn own_name(&self) -> String {
        let own = self.name.text();
        let name = match own.trim() {
            "" => self.suggested.as_str(),
            own => own,
        };
        cut(name, MAX_GROUP_NAME)
    }

    /// As it is saved.
    pub fn group(&self) -> Group {
        let mut group = Group {
            name: self.own_name(),
            members: self.selected.clone(),
            tells: self.tells.filter(|_| self.has_contacts),
            turned: Vec::new(),
        };
        let turned = self.turned.iter().filter(|one| group.has(one));
        group.turned = turned.cloned().collect();
        group
    }

    pub fn is_picked(&self, id: &ThingId) -> bool {
        self.picked.contains(&Member::Device(id.owner))
            || self.picked.contains(&Member::Thing(id.clone()))
    }
}

impl Automation {
    /// The things and values of a device.
    pub(super) fn ids_of(&self, owner: [u8; 16]) -> impl Iterator<Item = &ThingId> {
        let things = self.things.ids_of(owner);
        things.chain(self.sensors.of(owner).map(|(_, sensor)| &sensor.id))
    }

    pub(super) fn exists(&self, member: &Member) -> bool {
        match member {
            Member::Thing(id) => {
                self.things.number_of(id).is_some() || self.sensors.find(id).is_some()
            }
            Member::Device(owner) => self.ids_of(*owner).next().is_some(),
        }
    }

    /// Follows what was selected and what came or went.
    pub(crate) fn refresh_choice(&mut self) {
        let Some(mut choice) = self.groups.choice.take() else {
            return;
        };
        if core::mem::take(&mut choice.is_stale) {
            let before = choice.before.as_ref();
            let was_in =
                |one: &Member| before.is_some_and(|(_, group)| group.members.contains(one));
            let picked = choice.picked.iter();
            let selected = picked.filter(|one| self.exists(one) || was_in(one));
            choice.selected = selected.cloned().collect();
            let parts = self.parts_of(&choice.selected);
            let is_contact = |part: &Part| match part {
                Part::Thing(_, one) => one.kind == ThingKind::Contact,
                // It could be one that comes back.
                Part::Missing(_) => true,
                Part::Value(..) => false,
            };
            choice.has_contacts = parts.iter().any(is_contact);
            choice.suggested = self.suggest_name(choice.number(), &choice.selected, &parts);
            choice.names = self.names_of(&choice.selected);
            if !choice.is_named {
                choice.name.set(&choice.suggested);
            }
        }
        if choice.rows.is_none() {
            choice.rows = Some(self.rows(&choice));
        }
        self.groups.choice = Some(choice);
    }

    /// Why the selection cannot be saved, and what helps.
    pub(crate) fn why_not_saved(&self) -> Option<String> {
        let choice = self.groups.choice.as_ref()?;
        let beside = self.groups.members_beside(choice.number());
        let too_many = (beside + choice.selected.len()).saturating_sub(MAX_MEMBERS);
        if !self.may_change_groups() {
            Some(words::NOT_NOW.into())
        } else if choice.number().is_none() && self.groups.len() >= MAX_GROUPS {
            Some(words::NO_MORE_GROUPS.into())
        } else if choice.selected.is_empty() {
            Some(words::SELECT.into())
        } else if too_many > 0 {
            Some(words::too_many(too_many))
        } else {
            None
        }
    }

    /// All that fits the search: room by room, and there device by device.
    fn rows(&self, choice: &Choice) -> Vec<Row> {
        let search = small_search(&self.search);
        let search: Vec<&str> = search_words(&search).collect();
        let mut rows = Vec::new();
        let before = choice.before.iter().flat_map(|(_, group)| &group.members);
        let missing = (0..).zip(before).filter(|(_, one)| !self.exists(one));
        let missing = missing.map(|(place, _)| Row::One(Pick::Missing(place)));
        rows.extend(missing);
        if !rows.is_empty() {
            rows.insert(0, Row::Missing);
        }
        let things = self.things.with_ids();
        let things = things.filter(|(_, _, one)| rooms::fits(one, &search));
        let mut all: Vec<Found> = things
            .map(|(id, number, one)| Found {
                id,
                room: one.room(),
                from: one.from(),
                name: one.name(),
                pick: Pick::Thing(number),
                is_value: false,
            })
            .collect();
        let values = self.sensors.all().filter(|(_, one)| {
            let mut words = search.iter();
            words.all(|word| cards::fits(one, word))
        });
        all.extend(values.map(|(number, one)| Found {
            id: &one.id,
            room: one.room.as_deref().filter(|room| !room.is_empty()),
            from: &one.from,
            name: &one.what,
            pick: Pick::Value(number),
            is_value: true,
        }));
        all.sort_by(Found::compare);
        let mut last: Option<&Found> = None;
        // Each device once, or the keyboard would go in a circle.
        let mut devices = BTreeSet::new();
        for one in &all {
            if last.is_none_or(|last| !last.is_in_room_of(one)) {
                rows.push(Row::Room(one.room.map(|_| one.pick)));
            }
            last = Some(one);
            let is_meant = search.iter().all(|word| {
                has_letters(one.from, word) || one.room.is_some_and(|room| has_letters(room, word))
            });
            if is_meant && devices.insert(one.id.owner) {
                rows.push(Row::Device(one.id.owner, one.pick));
            }
            rows.push(Row::One(one.pick));
        }
        rows
    }
}
