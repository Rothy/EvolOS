//! What a person does with groups. A group has its own number, everything else is named by
//! the number that it has in this view.

use alloc::{string::String, vec::Vec};
use core::{cmp::Ordering, time::Duration};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::Scroll,
    font::Fonts,
};
use evolos_protocol::{
    AutomationRequest, DevicesState, Group, MAX_GROUP_NAME, Member, Tells, ThingId,
};

use super::{About, News, choice::Choice, clean, is_of};
use crate::state::{Action, Automation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupStep {
    /// Selects things for a new group.
    New,
    /// Does it again for this one.
    Change(u32),
    /// Back to what was selected before the person went somewhere else.
    GoOn,
    /// Selects something, or no longer.
    Pick(Pick),
    /// Writes the name.
    Name,
    /// The answer for the group that is open for a change.
    When(Tells),
    Save,
    Cancel,
    /// Asks whether to remove the group that is open for a change, or stops asking.
    AskToRemove(bool),
    Remove,
    /// The answer to the one question of a group.
    Tell(u32, Tells),
    /// A contact of a group is the other way round.
    Turn(u32, u32),
    /// Shows the things of a group one by one, or no longer.
    Show(u32),
}

/// What can be selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// An output or a contact.
    Thing(u32),
    /// A measured value.
    Value(u32),
    /// All that a device has.
    Device([u8; 16]),
    /// A member that does not exist now, by its place in the group.
    Missing(u32),
}

/// After a start, Automation sends all groups sooner than this.
const ALL_ARRIVED: Duration = Duration::from_secs(60);

impl Automation {
    /// Whether a person can make and change groups here now.
    pub(crate) fn may_change_groups(&self) -> bool {
        self.devices == DevicesState::Active && !self.is_unreadable
    }

    pub(crate) fn is_choosing(&self) -> bool {
        let choice = self.groups.choice.as_ref();
        choice.is_some_and(|choice| !choice.is_aside) && !self.is_empty()
    }

    /// Whether the person can go on with something that they selected before.
    pub(crate) fn has_choice_aside(&self) -> bool {
        let choice = self.groups.choice.as_ref();
        choice.is_some_and(|choice| choice.is_aside)
    }

    /// The person goes somewhere else. What they selected stays.
    pub(crate) fn put_choice_aside(&mut self) {
        let is_saving = self.groups.is_saving(About::Choice);
        let Some(choice) = self.groups.choice.as_mut().filter(|one| !one.is_aside) else {
            return;
        };
        if choice.is_untouched() && !is_saving {
            self.groups.forget_choice();
        } else {
            // They did not answer the question whether to remove it.
            choice.is_asked_to_remove &= is_saving;
            choice.is_aside = true;
        }
        self.clear_search();
    }

    fn go_on(&mut self) {
        let Some(choice) = self.groups.choice.as_mut().filter(|one| one.is_aside) else {
            return;
        };
        choice.is_aside = false;
        self.groups.was_removed = false;
        self.clear_search();
        if self.focus.is_some() {
            self.go(Some(Action::Search));
        }
    }

    /// A group that is changed here did not come back after Automation started again.
    pub(crate) fn follow_missing_group(&mut self) {
        let is_saving = self.groups.is_saving(About::Choice);
        let have_arrived = self
            .active_since
            .is_some_and(|since| self.now.saturating_sub(since) >= ALL_ARRIVED);
        let groups = &mut self.groups;
        let choice = groups
            .choice
            .as_ref()
            .filter(|_| have_arrived && !is_saving);
        let number = choice.and_then(Choice::number);
        if number.is_some_and(|number| groups.get(number).is_none())
            && let Some(choice) = &mut groups.choice
        {
            choice.make_new();
            groups.not_saved.take_if(|about| *about == About::Choice);
        }
    }

    pub(crate) fn group_step(&mut self, step: GroupStep) {
        match step {
            GroupStep::New if self.may_change_groups() => self.choose_for(Choice::new()),
            GroupStep::GoOn if self.may_change_groups() => self.go_on(),
            GroupStep::Change(number) if self.may_change_groups() => {
                let aside = self.groups.choice.as_ref().filter(|one| one.is_aside);
                if aside.and_then(Choice::number) == Some(number) {
                    return self.go_on();
                }
                let known = self.groups.get(number);
                if let Some(known) = known.filter(|_| !self.is_saving_group(number)) {
                    let choice = Choice::of(number, &known.group);
                    self.choose_for(choice);
                }
            }
            GroupStep::New | GroupStep::Change(_) | GroupStep::GoOn => {}
            GroupStep::Pick(pick) => self.pick(pick),
            GroupStep::Name => self.go(Some(Action::Group(step))),
            GroupStep::When(tells) => {
                if let Some(choice) = self.choice_to_change() {
                    choice.tells = Some(tells);
                }
            }
            GroupStep::Save => self.save_choice(),
            GroupStep::Cancel => {
                if self.choice_to_change().is_some() {
                    self.end_choice();
                }
            }
            GroupStep::AskToRemove(is_asked) => {
                if let Some(choice) = self.choice_to_change() {
                    choice.is_asked_to_remove = is_asked && choice.before.is_some();
                    self.list = Scroll::default();
                }
            }
            GroupStep::Remove => self.remove_group(),
            GroupStep::Tell(number, tells) => {
                let is_first = self
                    .groups
                    .get(number)
                    .is_some_and(|known| known.group.tells.is_none());
                let is_sent = is_first
                    && self.save_group(number, |group| {
                        group.tells = Some(tells);
                    });
                // So the person sees at once which contacts are open now.
                if is_sent && tells != Tells::Never {
                    self.groups.open = Some(number);
                }
            }
            GroupStep::Turn(number, contact) => {
                let Some(id) = self.things.id_of(contact).cloned() else {
                    return;
                };
                let known = self.groups.get(number);
                if known.is_some_and(|one| one.group.has(&id) && self.how(&one.group).watches) {
                    self.save_group(number, |group| turn(group, id));
                }
            }
            GroupStep::Show(number) => {
                let is_open = self.groups.open == Some(number);
                self.groups.open = (!is_open).then_some(number);
            }
        }
    }

    /// While something is saved, nothing changes below it.
    fn choice_to_change(&mut self) -> Option<&mut Choice> {
        let is_saving = self.groups.is_saving(About::Choice);
        let choice = self.groups.choice.as_mut();
        choice.filter(|choice| !is_saving && !choice.is_aside)
    }

    pub(crate) fn is_saving_group(&self, number: u32) -> bool {
        self.groups.is_saving(About::Group(number))
    }

    fn choose_for(&mut self, choice: Choice) {
        let has_focus = self.focus.is_some();
        self.groups.forget_choice();
        self.groups.choice = Some(choice);
        self.groups.was_removed = false;
        self.clear_search();
        if has_focus {
            self.go(Some(Action::Search));
        }
    }

    /// Back to the list, with the keyboard where the person came from.
    pub(crate) fn end_choice(&mut self) {
        let Some(choice) = &self.groups.choice else {
            return;
        };
        if choice.is_aside {
            // The person does something else now.
            return self.groups.forget_choice();
        }
        let from = match (choice.number(), &choice.sent) {
            (Some(number), _) => Some(number),
            // The new group.
            (None, Some(sent)) => {
                let mut all = self.groups.all().filter(|(_, known)| known.group == *sent);
                all.next().map(|(number, _)| number)
            }
            (None, None) => None,
        };
        let has_keyboard = choice.has_keyboard || self.focus.is_some();
        self.groups.to_show = from;
        self.groups.forget_choice();
        self.clear_search();
        if has_keyboard {
            let step = from.map_or(GroupStep::New, GroupStep::Change);
            self.go(Some(Action::Group(step)));
        }
    }

    fn pick(&mut self, pick: Pick) {
        let missing = match (pick, &self.groups.choice) {
            (Pick::Missing(place), Some(choice)) => choice.member_before(place).cloned(),
            _ => None,
        };
        let member = match pick {
            Pick::Thing(number) => self.things.id_of(number).cloned().map(Member::Thing),
            Pick::Value(number) => self.sensors.id_of(number).cloned().map(Member::Thing),
            Pick::Device(owner) => Some(Member::Device(owner)),
            Pick::Missing(_) => missing,
        };
        let Some(member) = member else {
            return;
        };
        // Whoever takes one thing out of a whole device wants the others to stay.
        let others: Vec<ThingId> = match &member {
            Member::Thing(id) => {
                let others = self.ids_of(id.owner).filter(|one| *one != id);
                others.cloned().collect()
            }
            Member::Device(_) => Vec::new(),
        };
        let Some(choice) = self.choice_to_change() else {
            return;
        };
        choice.is_stale = true;
        if choice.picked.remove(&member) {
            return;
        }
        match &member {
            Member::Thing(id) => {
                if choice.picked.remove(&Member::Device(id.owner)) {
                    choice.picked.extend(others.into_iter().map(Member::Thing));
                    return;
                }
            }
            Member::Device(owner) => choice.picked.retain(|one| !is_of(one, *owner)),
        }
        choice.picked.insert(member);
    }

    fn save_choice(&mut self) {
        self.refresh_choice();
        if self.why_not_saved().is_some() {
            return;
        }
        let Some(choice) = self.choice_to_change() else {
            return;
        };
        let (number, group) = (choice.number(), choice.group());
        let known = number.and_then(|number| self.groups.get(number));
        if known.is_some_and(|known| known.group == group) {
            return self.end_choice();
        }
        let id = self.next_id();
        let requests = self
            .groups
            .save(id, About::Choice, number, &group, self.now);
        self.effects.extend(requests);
        let has_keyboard = self.focus.is_some();
        if let Some(choice) = &mut self.groups.choice {
            // Without what has gone since it was selected.
            choice.picked = group.members.iter().cloned().collect();
            (choice.sent, choice.has_keyboard) = (Some(group), has_keyboard);
        }
    }

    fn remove_group(&mut self) {
        let Some(choice) = self.choice_to_change() else {
            return;
        };
        // Only after the question.
        let asked = choice.is_asked_to_remove.then(|| choice.number()).flatten();
        let Some(number) = asked.filter(|_| self.may_change_groups()) else {
            return;
        };
        let id = self.next_id();
        self.groups.begin(id, About::Choice, self.now);
        self.effects
            .push(AutomationRequest::RemoveGroup { id, number });
        let has_keyboard = self.focus.is_some();
        if let Some(choice) = &mut self.groups.choice {
            (choice.is_removing, choice.has_keyboard) = (true, has_keyboard);
        }
    }

    /// Saves one change of a group. Returns whether it goes on its way.
    fn save_group(&mut self, number: u32, change: impl FnOnce(&mut Group)) -> bool {
        if !self.may_change_groups() || self.is_saving_group(number) {
            return false;
        }
        let Some(known) = self.groups.get(number) else {
            return false;
        };
        let mut group = known.group.clone();
        change(&mut group);
        let (id, about) = (self.next_id(), About::Group(number));
        let requests = self.groups.save(id, about, Some(number), &group, self.now);
        self.effects.extend(requests);
        true
    }

    /// What the cell says about groups.
    pub(crate) fn learn_group(&mut self, data: &[u8], last: bool) {
        match self.groups.learn(data, last) {
            News::Nothing => return,
            News::Changed => {}
            News::Saved => self.end_choice(),
        }
        self.net.changed();
        self.forget_seen();
    }

    pub(crate) fn group_gone(&mut self, number: u32) {
        let choice = self.groups.choice.as_ref().filter(|one| !one.is_aside);
        let had_keyboard = choice.map(|one| one.has_keyboard || self.focus.is_some());
        self.groups.remove(number);
        // What a person wanted still happens.
        let runs = &mut self.groups.runs;
        runs.retain(|run| run.group != number || !run.waiting.is_empty());
        if let Some(had_keyboard) = had_keyboard
            && self.groups.choice.is_none()
        {
            self.clear_search();
            if had_keyboard {
                self.go(Some(Action::Group(GroupStep::New)));
            }
        }
        self.net.changed();
        self.forget_seen();
    }

    pub(crate) fn group_answered(&mut self, id: u32, is_saved: bool) {
        if self.groups.answered(id, is_saved) == Some(About::Choice) && is_saved {
            self.end_choice();
        }
    }

    /// Brings a group to the top of the list, once it is drawn. Returns whether the
    /// picture is another one now.
    pub(crate) fn show_group(&mut self) -> bool {
        let Some(number) = self.groups.to_show.take() else {
            return false;
        };
        let of_group = [GroupStep::Change(number), GroupStep::Show(number)].map(Action::Group);
        let mut stops = self.stops.iter();
        let Some(mut stop) = stops.find(|stop| of_group.contains(&stop.action)).copied() else {
            return false;
        };
        // Whatever is below the button belongs to the group.
        stop.area.height = stop.area.height.saturating_add(stop.clip.height);
        self.list.show(&stop);
        true
    }

    /// It was not saved, so the person can go on where they were.
    pub(crate) fn give_focus_back(&mut self) {
        let is_saving = self.groups.is_saving(About::Choice);
        let choice = self.groups.choice.as_mut();
        let Some(choice) = choice.filter(|one| !is_saving && !one.is_aside) else {
            return;
        };
        if core::mem::take(&mut choice.has_keyboard) && self.focus.is_none() {
            let step = if choice.is_asked_to_remove {
                GroupStep::AskToRemove(false)
            } else {
                GroupStep::Save
            };
            self.go(Some(Action::Group(step)));
        }
    }

    /// The search has other words now, but the selection stays.
    pub(crate) fn search_in_choice(&mut self) {
        if let Some(choice) = &mut self.groups.choice {
            choice.rows = None;
        }
    }

    pub(crate) fn edit_name(&mut self, fonts: &mut Fonts, edit: Edit) {
        let Some(choice) = self.choice_to_change() else {
            return;
        };
        let before = choice.name.text();
        choice.name.edit(fonts, edit);
        let name = choice.name.text();
        if name.len() > MAX_GROUP_NAME {
            // Letters can have several bytes.
            choice.name.set(&before);
        }
        choice.is_named |= name != before;
    }

    /// From the search to what it found, and from the name to the button that saves.
    pub(crate) fn enter_in_choice(&mut self) -> Option<Action> {
        let is_next = |action: Action| match self.focus {
            Some(Action::Search) => matches!(action, Action::Group(GroupStep::Pick(_))),
            _ => action == Action::Group(GroupStep::Save),
        };
        let mut stops = self.stops.iter();
        let next = stops.find(|stop| is_next(stop.action)).copied()?;
        self.go(Some(next.action));
        self.list.show(&next);
        None
    }

    /// Something came or went, or has another name. The places in the choice are others
    /// now.
    pub(crate) fn follow_things(&mut self) {
        if let Some(choice) = &mut self.groups.choice {
            choice.things_changed();
        }
    }
}

fn turn(group: &mut Group, contact: ThingId) {
    let turned = &mut group.turned;
    match turned.iter().position(|one| *one == contact) {
        Some(place) => _ = turned.remove(place),
        None => turned.push(contact),
    }
    clean(turned);
}

/// An editor that takes no more than a name may have.
pub(super) fn name_editor(name: &str) -> Editor {
    let mut editor = Editor::line(MAX_GROUP_NAME);
    editor.set(name);
    editor
}

/// What a person called two groups the same.
pub(super) fn is_same_name(one: &str, two: &str) -> bool {
    evolos_elements::names::same_letters(one, two) == Ordering::Equal
}

/// The words of the search in small letters.
pub(crate) fn search_words(search: &str) -> impl Iterator<Item = &str> {
    search.split_whitespace()
}

/// The search in small letters, to compare it with names.
pub(crate) fn small_search(search: &Editor) -> String {
    evolos_elements::names::small(&search.text()).collect()
}
