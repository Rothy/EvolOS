//! The list of things. Decides what the chat and device management hear next, and
//! always tells the newest state, however slow the other side is.

mod planning;

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use core::time::Duration;
use evolos_device::MAX_NAME;
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlEvent, ControlProblem, ControlRequest, DeviceThing,
    DevicesState, MAX_THINGS, Member, TaskEvent, TaskRequest, ThingId, ThingKind,
};

use crate::{
    Note,
    chores::Chores,
    kept::{Kept, of_owner},
    memory::{Memory, Saved, Wanted},
    placing::Placing,
    planned::Planned,
    running::Running,
    watching::Watching,
    wishes::{Wish, Wishes},
};
use planning::not_saved;

/// What could not be saved is tried again after this time.
const AGAIN: Duration = Duration::from_secs(60);
/// How often the tasks are compared with how it goes.
const CHORES: Duration = Duration::from_secs(10);
/// If device management says nothing for so long after the word that this EvolOS is
/// active, nothing was saved.
const NO_STATE: Duration = Duration::from_secs(5);
/// Things that come together are one line in the log.
const QUIET: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Automation {
    things: BTreeMap<ThingId, Kept>,
    wishes: Wishes,
    memory: Memory,
    watching: Watching,
    running: Running,
    placing: Placing,
    /// The time zone that a person chose, or empty.
    zone: String,
    /// It can go in another way with a plan than the chat knows.
    has_news_of_plans: bool,
    looked_at_plans: Duration,
    save_again: Option<Duration>,
    /// The chat knows that another version wrote what is saved.
    told_unreadable: bool,
    chores: Chores,
    look_at_chores: Option<Duration>,
    /// What device management said about itself on this channel.
    is_active: Option<bool>,
    is_complete: bool,
    /// Another EvolOS ran Automation, also if the channel changed since then.
    was_passive: bool,
    /// Until then, a state can still come that nobody knows here. Nothing may replace it.
    no_state_at: Option<Duration>,
    /// One line in the log is enough.
    has_ignored: bool,
    /// How many things there were in the last line about it.
    counted: usize,
    /// When to count again, if there are others since then.
    count_at: Option<Duration>,
    /// The last state that the chat heard.
    told: Option<DevicesState>,
    /// On the list, and changed since the chat heard of them.
    changed: BTreeSet<ThingId>,
    /// Not on the list any more, but the chat still knows them. It hears of them
    /// before it learns new ones, so there are never more than on a full list.
    gone: BTreeSet<ThingId>,
    answers: VecDeque<(ThingId, AutomationEvent)>,
}

impl Automation {
    /// A new channel. What device management knew before can be out of date.
    pub fn devices_connected(&mut self, now: Duration) {
        self.devices_lost(now);
        self.has_ignored = false;
    }

    /// The things stay, with what is desired.
    pub fn devices_lost(&mut self, now: Duration) {
        self.watching.disconnected(now);
        self.lose_devices(now);
    }

    fn lose_devices(&mut self, now: Duration) {
        self.memory.disconnected();
        self.save_again = None;
        for (id, kept) in &mut self.things {
            let before = kept.thing.clone();
            kept.lose();
            if kept.thing != before {
                self.changed.insert(id.clone());
            }
        }
        for wish in self.wishes.end_sent() {
            self.failed(wish, ControlProblem::Unconfirmed, now);
        }
        for wish in self.wishes.end_unsent() {
            self.failed(wish, ControlProblem::Unreachable, now);
        }
        self.running.disconnected(now);
        self.placing.disconnected();
        // Not before that, because a passive one takes no notes.
        self.is_active = None;
        self.is_complete = false;
        self.no_state_at = None;
    }

    pub fn devices(&mut self, event: ControlEvent, now: Duration) -> Option<Note> {
        let before = self.things.len();
        let note = self.hear(event, now);
        if let Some(Note::Devices(_, count)) = note {
            (self.counted, self.count_at) = (count, None);
        } else if self.things.len() != before {
            self.count_at = Some(now + QUIET);
        }
        self.run_plans(now);
        note
    }

    /// Device management has saved the oldest state that it was given, or it could not.
    pub fn saved(&mut self, is_saved: bool, now: Duration) -> Option<Note> {
        let about = self.watching.about();
        let answers = self.watching.kept(is_saved, now);
        if !is_saved {
            self.save_again = Some(now + AGAIN);
        }
        if answers == 0 {
            return None;
        }
        // The watch may know more by now than when it was sent.
        self.memory.changed();
        self.run_plans(now);
        if !is_saved {
            return Some(not_saved(about));
        }
        Some(self.note_saved(about))
    }

    /// What only time brings: how many things there are, once their number has changed
    /// and it is quiet, or how many sensors or groups need a person.
    pub fn look(&mut self, now: Duration) -> Option<Note> {
        if self.save_again.take_if(|at| now >= *at).is_some() {
            self.memory.not_kept();
        }
        self.no_state_at.take_if(|at| now >= *at);
        self.look_at_devices(now);
        self.look_at_chores(now);
        self.run_plans(now);
        let about = self.watching.about();
        if self.watching.give_up(now) {
            self.memory.changed();
            return Some(not_saved(about));
        }
        self.count(now)
            .or_else(|| self.watching.count().map(Note::Sensors))
            .or_else(|| self.watching.groups.count().map(Note::Groups))
            .or_else(|| self.watching.look(now).map(Note::Needs))
            .or_else(|| self.watching.groups.look(now).map(Note::GroupsNeed))
            .or_else(|| {
                let count = self.watching.nets.count();
                count.map(|(nets, plans)| Note::Nets(nets, plans))
            })
            .or_else(|| self.running.next_note())
    }

    fn reach_groups(&mut self, now: Duration) {
        let named = self.things.iter().filter(|(_, kept)| kept.is_named);
        let reached = named.map(|(id, kept)| (id.owner, kept.thing.is_reached));
        self.watching.reach_groups(reached, now);
    }

    /// What became of them can change how all groups go.
    fn look_at_devices(&mut self, now: Duration) {
        if core::mem::take(&mut self.watching.groups.reach_changed) {
            self.reach_groups(now);
        }
        self.watching
            .check_members(|member| has(&self.things, member));
    }

    pub fn tasks_connected(&mut self) {
        self.chores.connected();
    }

    pub fn tasks(&mut self, event: TaskEvent) {
        self.chores.hear(event);
    }

    pub fn next_for_tasks(&mut self) -> Option<TaskRequest> {
        self.chores.next()
    }

    /// Only while it is known who has the devices. A passive one has no tasks,
    /// because the active one makes them.
    fn look_at_chores(&mut self, now: Duration) {
        if self.look_at_chores.is_some_and(|at| now < at) {
            return;
        }
        self.look_at_chores = Some(now + CHORES);
        if self.state() != DevicesState::Missing {
            let groups = self.watching.groups.findings(now);
            self.chores.look(self.watching.findings(now), groups, now);
        }
    }

    fn count(&mut self, now: Duration) -> Option<Note> {
        self.count_at.take_if(|at| now >= *at)?;
        let (state, count) = (self.state(), self.things.len());
        let is_new = state != DevicesState::Missing && count != self.counted;
        is_new.then(|| {
            self.counted = count;
            Note::Devices(state, count)
        })
    }

    /// When [`Automation::look`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let times = [
            self.count_at,
            self.save_again,
            self.no_state_at,
            self.watching.deadline(),
            self.watching.groups.deadline(),
            self.running.deadline(),
            self.placing.deadline(self.looked_at_plans),
        ];
        times.into_iter().flatten().min()
    }

    fn hear(&mut self, event: ControlEvent, now: Duration) -> Option<Note> {
        // The state comes right after that word, so with anything else, there is none.
        let is_start = matches!(event, ControlEvent::Active(true));
        self.no_state_at = is_start.then_some(now + NO_STATE);
        match event {
            ControlEvent::Active(is_active) => {
                let before = self.state();
                self.is_active = Some(is_active);
                if !is_active {
                    self.was_passive = true;
                    self.save_again = None;
                    self.watching.end_role();
                    self.running.end_role(now);
                    self.placing.end_role();
                    self.forget_wanted(now);
                } else if core::mem::take(&mut self.was_passive) {
                    self.watching.groups.windows.begin(now);
                    self.reach_groups(now);
                }
                self.note_state(before)
            }
            ControlEvent::Complete => {
                let before = self.state();
                self.is_complete = true;
                self.memory.waiting.clear();
                self.memory.changed();
                self.forget_unnamed();
                self.watching.complete(now);
                self.reach_groups(now);
                self.note_state(before)
            }
            ControlEvent::Thing(told) => self.learn(told, now),
            ControlEvent::Gone(id) => {
                self.forget(&id);
                None
            }
            ControlEvent::Waiting { id } => {
                let wish = self.wishes.waits(id)?;
                let (asked, thing) = (wish.asked, wish.thing.clone());
                self.answer(asked, thing, |id| AutomationEvent::Waiting { id });
                Some(Note::Waiting)
            }
            ControlEvent::Ruled { id } => {
                let is_new = self.placing.is_moving();
                self.placing.answered(id, Ok(()), now);
                is_new.then(|| Note::OnDevices(self.placing.places().len()))
            }
            ControlEvent::Failed { id, problem }
                if self.placing.answered(id, Err(problem), now) =>
            {
                Some(Note::NotOnDevice(problem))
            }
            ControlEvent::Rule {
                output,
                rule,
                waits,
            } => {
                self.placing.told(output, rule, waits);
                None
            }
            ControlEvent::Switched { id, on } => {
                let wish = self.wishes.end(id)?;
                Some(self.switched(wish, on, now))
            }
            ControlEvent::Failed { id, problem } => {
                let wish = self.wishes.end(id)?;
                self.failed(wish, problem, now);
                Some(Note::NotSwitched(problem))
            }
            ControlEvent::State { data, last } => self.remember(&data, last, now),
            ControlEvent::Away => {
                let before = self.state();
                self.watching.away(now);
                self.lose_devices(now);
                self.note_state(before)
            }
            ControlEvent::Sensor(told) => {
                // Whether something has settled is worth saving.
                if self.learn_sensor(told, now) {
                    self.memory.changed();
                }
                None
            }
            ControlEvent::SensorGone(id) => {
                self.running.forget_value(&id);
                self.watching.gone(&id);
                None
            }
            ControlEvent::Bus { owner, is_accepted } => {
                self.watching.bus(owner, is_accepted, now);
                None
            }
            ControlEvent::Kept(result) => self.saved(result.is_ok(), now),
            ControlEvent::Device(device) => {
                self.watching.nets.devices.told(device);
                None
            }
            ControlEvent::DeviceGone(owner) => {
                self.watching.nets.devices.gone(owner);
                None
            }
        }
    }

    /// The parts of one state follow each other directly.
    pub fn next_for_devices(&mut self) -> Option<ControlRequest> {
        if !self.memory.is_leaving() {
            if let Some(wish) = self.next_wish() {
                return Some(wish);
            }
            self.keep();
        }
        self.memory.next()
    }

    /// More parts of a state have to follow. Without them, device management would
    /// take the next one for the rest of it.
    pub fn is_keeping(&self) -> bool {
        self.memory.is_leaving()
    }

    /// The same for a group or a net on its way to the chat.
    pub fn is_telling_group(&self) -> bool {
        self.watching.groups.is_telling() || self.watching.nets.is_telling()
    }

    /// A new channel. The chat on it knows nothing yet.
    pub fn chat_connected(&mut self, now: Duration) {
        self.chat_lost(now);
        self.watching.chat_connected();
        self.told = None;
        self.told_unreadable = false;
        self.has_news_of_plans = true;
        self.gone.clear();
        self.changed = self.things.keys().cloned().collect();
        for kept in self.things.values_mut() {
            kept.is_told = false;
        }
    }

    /// Nobody waits for the answers any more, so what was not sent yet does not
    /// happen. Plans go on.
    pub fn chat_lost(&mut self, now: Duration) {
        self.wishes.forget_chat();
        for wish in self.wishes.end_unsent_of_chat() {
            self.failed(wish, ControlProblem::Unreachable, now);
        }
        self.answers.clear();
        self.watching.chat_lost();
    }

    pub fn chat(&mut self, request: AutomationRequest, now: Duration) -> Option<Note> {
        let note = self.take_request(request, now);
        self.run_plans(now);
        note
    }

    fn take_request(&mut self, request: AutomationRequest, now: Duration) -> Option<Note> {
        let can_save = self.can_save();
        let (id, thing, on) = match request {
            AutomationRequest::Switch { id, thing, on } => (id, thing, on),
            AutomationRequest::Choose {
                id,
                sensor,
                what_for,
            } => {
                if !can_save {
                    self.watching.refuse(id);
                    return Some(Note::NotSaved);
                }
                let is_possible = self.watching.choose(id, sensor, what_for);
                self.memory.changed();
                return (!is_possible).then_some(Note::NotSaved);
            }
            AutomationRequest::Prove(sensor) => {
                self.watching.prove(&sensor, now);
                return None;
            }
            AutomationRequest::Quiet { sensor, is_quiet } => {
                if can_save && self.watching.quiet(&sensor, is_quiet) {
                    self.memory.changed();
                }
                return None;
            }
            AutomationRequest::SaveGroup {
                id,
                number,
                data,
                last,
            } => {
                let groups = &mut self.watching.groups;
                let group = groups.receive(id, number, &data, last)?;
                let group = group.ok().filter(|_| can_save);
                let is_possible = match group {
                    Some(group) => {
                        let things = |member: &Member| has(&self.things, member);
                        self.watching.save_group(id, number, group, things)
                    }
                    None => {
                        self.watching.refuse(id);
                        false
                    }
                };
                return self.said_about_group(is_possible);
            }
            AutomationRequest::RemoveGroup { id, number } => {
                let is_possible = can_save && self.watching.remove_group(id, number);
                if !can_save {
                    self.watching.refuse(id);
                }
                return self.said_about_group(is_possible);
            }
            other => return self.take_request_for_nets(other, now),
        };
        let kind = self.things.get(&thing).map(|kept| kept.thing.kind);
        let problem = match (self.state(), kind) {
            (DevicesState::Missing, _) => ControlProblem::Unreachable,
            (DevicesState::Passive, _) => ControlProblem::Passive,
            (_, None) => ControlProblem::Unknown,
            (_, Some(ThingKind::Contact)) => ControlProblem::NotAnOutput,
            // Whether it is allowed, only device management knows.
            _ if self.wishes.add(id, thing.clone(), on, now) => {
                self.running.give_way(&thing, now);
                return None;
            }
            _ => ControlProblem::Busy,
        };
        self.answer(Some(id), thing, |id| AutomationEvent::Failed {
            id,
            problem,
        });
        Some(Note::NotSwitched(problem))
    }

    /// Only once it is known what was saved, or this could replace it.
    fn can_save(&self) -> bool {
        self.state() == DevicesState::Active
            && self.no_state_at.is_none()
            && !self.memory.is_arriving()
            && !self.memory.is_foreign()
    }

    fn said_about_group(&mut self, is_possible: bool) -> Option<Note> {
        if is_possible {
            self.memory.changed();
        }
        (!is_possible).then_some(Note::GroupNotSaved)
    }

    /// The state comes first, and an answer comes after what it changed. The parts of a
    /// group follow each other directly.
    pub fn next_for_chat(&mut self, now: Duration) -> Option<AutomationEvent> {
        let part = self.watching.groups.next_part();
        if let Some(part) = part.or_else(|| self.watching.nets.next_part()) {
            return Some(part);
        }
        self.look_at_devices(now);
        let state = self.state_for_chat();
        if self.told != Some(state) {
            self.told = Some(state);
            return Some(AutomationEvent::Devices(state));
        }
        let is_unreadable = self.is_active == Some(true) && self.memory.is_foreign();
        if self.told_unreadable != is_unreadable {
            self.told_unreadable = is_unreadable;
            return Some(AutomationEvent::Unreadable(is_unreadable));
        }
        if let Some(id) = self.gone.pop_first() {
            return Some(AutomationEvent::Gone(id));
        }
        let id = match self.answers.front() {
            Some((id, _)) if self.changed.contains(id) => id.clone(),
            Some(_) => return self.answers.pop_front().map(|(_, answer)| answer),
            None => match self.changed.first() {
                Some(id) => id.clone(),
                None => {
                    self.look_how_plans_go(now);
                    return self.watching.next_for_chat(now);
                }
            },
        };
        self.changed.remove(&id);
        let kept = self.things.get_mut(&id)?;
        kept.is_told = true;
        Some(AutomationEvent::Thing(kept.thing.clone()))
    }

    #[cfg(test)]
    pub fn list(&self) -> impl Iterator<Item = &evolos_protocol::Thing> {
        self.things.values().map(|kept| &kept.thing)
    }

    fn state(&self) -> DevicesState {
        match self.is_active {
            Some(true) if self.is_complete => DevicesState::Active,
            Some(false) if self.is_complete => DevicesState::Passive,
            _ => DevicesState::Missing,
        }
    }

    /// The things are ready for the chat only once it has all of them.
    fn state_for_chat(&self) -> DevicesState {
        let is_ready = !matches!(self.told, None | Some(DevicesState::Missing));
        if is_ready || self.changed.is_empty() {
            self.state()
        } else {
            DevicesState::Missing
        }
    }

    fn note_state(&self, before: DevicesState) -> Option<Note> {
        let state = self.state();
        (state != before).then_some(Note::Devices(state, self.things.len()))
    }

    /// Asks for nothing. What was wanted is only compared with what is measured next.
    fn remember(&mut self, data: &[u8], last: bool, now: Duration) -> Option<Note> {
        if self.is_active != Some(true) {
            return None;
        }
        let saved = self.memory.receive(data, last)?;
        let note = match &saved {
            Ok(saved) => Note::Remembers(saved.notes.len(), saved.purposes.len()),
            Err(_) => Note::CannotRemember,
        };
        let own = core::mem::take(&mut self.memory.waiting).into_iter();
        let own = Saved {
            notes: own.chain(wanted(self.things.iter())).collect(),
            planned: self.with_running(self.watching.nets.known()),
            places: self.placing.places().clone(),
            ..self.watching.known_said()
        };
        // Usually, it comes before all things are named. After a time without the
        // role, nothing own is left.
        let is_late = self.is_complete;
        let saved = saved.unwrap_or_default();
        let last = Saved {
            last_group: saved.last_group,
            planned: Planned {
                last_net: saved.planned.last_net,
                last_plan: saved.planned.last_plan,
                last_view: saved.planned.last_view,
                ..Planned::default()
            },
            ..Saved::default()
        };
        let saved = self.memory.take(saved, own, is_late);
        self.watching.remember(saved.purposes, now);
        let groups = &mut self.watching.groups;
        groups.remember(saved.groups, saved.last_group);
        self.remember_planned(saved.planned, now);
        self.placing.remember(saved.places);
        self.watching.check_waiting(&last);
        let mut notes = saved.notes;
        for (id, kept) in &mut self.things {
            let before = kept.thing.desired;
            kept.remember(notes.get(id).copied());
            // It can be another kind of thing once it is named again.
            if kept.is_named {
                notes.remove(id);
            }
            if kept.thing.desired != before {
                self.changed.insert(id.clone());
            }
        }
        // On a channel where all things are named already, nothing would end the wait.
        if !self.is_complete {
            self.memory.waiting = notes;
        }
        Some(note)
    }

    /// Another EvolOS has the devices, and what was left here says nothing any more.
    fn forget_wanted(&mut self, now: Duration) {
        self.memory.forget();
        self.watching.remember(BTreeMap::new(), now);
        self.watching.groups.remember(BTreeMap::new(), 0);
        self.watching.nets.remember(Planned::default());
        for (id, kept) in &mut self.things {
            let before = kept.thing.clone();
            kept.remember(None);
            kept.thing.changed_elsewhere = None;
            if kept.thing != before {
                self.changed.insert(id.clone());
            }
        }
    }

    /// Only while active, because the notes of the active one count for all.
    fn keep(&mut self) {
        if !self.can_save() || !self.memory.is_stale() {
            return;
        }
        let mut all = Saved {
            notes: wanted(self.things.iter()).collect(),
            places: self.placing.places().clone(),
            ..self.watching.all_said()
        };
        all.planned = self.with_running(core::mem::take(&mut all.planned));
        if self.memory.keep(all, self.watching.is_waiting()) {
            self.watching.sent();
        }
    }

    fn learn(&mut self, told: DeviceThing, now: Duration) -> Option<Note> {
        let id = told.id.clone();
        self.placing.measured(&id);
        if !self.has_room(&id) {
            let is_first = !self.has_ignored;
            self.has_ignored = true;
            return is_first.then_some(Note::Ignored);
        }
        if told.on.is_some() && told.measured.is_none() {
            self.wishes.measured(&id);
        }
        let groups = &mut self.watching.groups;
        if told.kind == ThingKind::Contact {
            let on = told.on.filter(|_| told.is_reached);
            groups.learn(&id, on, told.measured, now);
            self.running.contact(&id, on, told.measured, now);
        } else {
            groups.forget(&id);
            self.running.forget_contact(&id);
        }
        let known = self.things.get(&id).filter(|kept| kept.is_named);
        if known.is_none_or(|kept| kept.thing.is_reached != told.is_reached) {
            groups.reach_changed = true;
        }
        if !self.things.contains_key(&id) {
            groups.members_changed();
        }
        let is_same = |kept: &Kept| kept.is_from(&told);
        self.watching.nets.devices.is_unchecked |= !self.things.get(&id).is_some_and(is_same);
        let waiting = self.memory.waiting.remove(&id);
        let Some(kept) = self.things.get_mut(&id) else {
            let mut kept = Kept::new(told);
            kept.remember(waiting);
            if self.placing.does_itself(&id) {
                kept.follow_rule();
            }
            let is_elsewhere = !self.wishes.is_open(&id) && kept.compare(now);
            self.things.insert(id.clone(), kept);
            if is_elsewhere {
                self.running.switched_elsewhere(&id, now);
            }
            self.changed.insert(id);
            return is_elsewhere.then_some(Note::ChangedElsewhere);
        };
        let (before, wanted) = (kept.thing.clone(), kept.wanted());
        kept.learn(told);
        if waiting.is_some() {
            kept.remember(waiting);
        }
        if self.placing.does_itself(&id) {
            kept.follow_rule();
        }
        let is_elsewhere = !self.wishes.is_open(&id) && kept.compare(now);
        if kept.wanted() != wanted {
            self.memory.changed();
        }
        if is_elsewhere {
            self.running.switched_elsewhere(&id, now);
        }
        if kept.thing != before {
            self.changed.insert(id);
        }
        is_elsewhere.then_some(Note::ChangedElsewhere)
    }

    fn has_room(&mut self, id: &ThingId) -> bool {
        if id.name.len() > MAX_NAME {
            return false;
        }
        if self.things.contains_key(id) || self.things.len() < MAX_THINGS {
            return true;
        }
        // Old ones that nobody named again must not keep out the new ones, but they can
        // still be named.
        let mut waiting = core::mem::take(&mut self.memory.waiting);
        let unnamed = self.things.iter().filter(|(_, kept)| !kept.is_named);
        waiting.extend(wanted(unnamed));
        self.forget_unnamed();
        self.memory.waiting = waiting;
        self.things.len() < MAX_THINGS
    }

    fn forget_unnamed(&mut self) {
        let unnamed = self.things.iter().filter(|(_, kept)| !kept.is_named);
        let unnamed: Vec<ThingId> = unnamed.map(|(id, _)| id.clone()).collect();
        unnamed.iter().for_each(|id| self.forget(id));
    }

    fn forget(&mut self, id: &ThingId) {
        self.memory.waiting.remove(id);
        self.memory.changed();
        self.changed.remove(id);
        self.running.forget_contact(id);
        self.placing.gone(id);
        self.watching.nets.devices.is_unchecked = true;
        self.watching.groups.forget(id);
        self.watching.groups.members_changed();
        self.watching.groups.reach_changed = true;
        if self.things.remove(id).is_some_and(|kept| kept.is_told) {
            self.gone.insert(id.clone());
        }
    }

    fn switched(&mut self, wish: Wish, on: bool, now: Duration) -> Note {
        let is_open = self.wishes.is_open(&wish.thing);
        let is_passive = self.is_active == Some(false);
        let mut is_elsewhere = false;
        if let Some(kept) = self.things.get_mut(&wish.thing) {
            if !is_passive {
                kept.want(wish.on, Some(on));
                self.memory.changed();
            }
            // Without news, the last state can be from before the wish.
            is_elsewhere = !is_open && wish.has_news && kept.compare(now);
            self.changed.insert(wish.thing.clone());
        }
        self.tell_plans(&wish, Ok(on), is_elsewhere, now);
        self.answer(wish.asked, wish.thing, |id| AutomationEvent::Switched {
            id,
            on,
        });
        if on == wish.on {
            Note::Measured(on)
        } else {
            Note::NotAsWanted
        }
    }

    fn failed(&mut self, wish: Wish, problem: ControlProblem, now: Duration) {
        let is_open = self.wishes.is_open(&wish.thing);
        let is_passive = self.is_active == Some(false);
        let mut is_elsewhere = false;
        if let Some(kept) = self.things.get_mut(&wish.thing) {
            let before = kept.thing.clone();
            // Nothing else reached the device, so what was desired before stays.
            // Automation never hears of a yes, only what came of it.
            if problem == ControlProblem::Unconfirmed && !wish.is_waiting && !is_passive {
                kept.want(wish.on, None);
            }
            is_elsewhere = !is_open && kept.compare(now);
            self.memory.changed();
            if kept.thing != before {
                self.changed.insert(wish.thing.clone());
            }
        }
        self.tell_plans(&wish, Err(problem), is_elsewhere, now);
        self.answer(wish.asked, wish.thing, |id| AutomationEvent::Failed {
            id,
            problem,
        });
    }

    fn answer(
        &mut self,
        asked: Option<u32>,
        thing: ThingId,
        event: impl FnOnce(u32) -> AutomationEvent,
    ) {
        if let Some(id) = asked {
            self.answers.push_back((thing, event(id)));
        }
    }
}

/// Whether this is one of the things, or a device that has some.
fn has(things: &BTreeMap<ThingId, Kept>, member: &Member) -> bool {
    match member {
        Member::Thing(id) => things.contains_key(id),
        Member::Device(owner) => of_owner(things, *owner).next().is_some(),
    }
}

fn wanted<'a>(
    things: impl Iterator<Item = (&'a ThingId, &'a Kept)>,
) -> impl Iterator<Item = (ThingId, Wanted)> {
    things.filter_map(|(id, kept)| Some((id.clone(), kept.wanted()?)))
}
