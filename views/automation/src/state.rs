//! What the view knows and what a person does in it, without drawing it.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::{mem::take, time::Duration};
use evolos_actions::Layout;
use evolos_elements::{
    editor::{Edit, Editor},
    flow::{Scroll, Stop, is_at_end, next_stop},
    font::Fonts,
    paint::Rect,
    scene::hit_at,
};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlProblem, DevicesState, Key, ThingId, ThingKind, Use,
    keys,
};
use evolos_setup::keyboard;

use crate::{
    alerts::{Cause, Over, Seen},
    apart::Runs,
    groups::{GroupStep, Groups},
    net::{NetView, Step, Told},
    nets::{About, Nets},
    rooms::Shown,
    sensors::Sensors,
    things::{Answer, Kept, Things},
    words::full_name,
};

/// Letters in the search.
const MAX_SEARCH: usize = 40;
/// A question belongs to what a person wanted just now, not long ago.
const JUST: Duration = Duration::from_secs(30);
/// Longer than device management needs for a question or for a device that does not
/// answer. A cell that hangs would otherwise hold back a new version of EvolOS.
const PATIENCE: Duration = Duration::from_secs(90);

/// A thing is named by the number that it has in this view, and a group by its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Search,
    Switch(u32, bool),
    /// All outputs of a group. The program does it, because it asks first: see
    /// [`Automation::outputs_to_switch`] and [`Automation::switch_group`].
    SwitchGroup(u32, bool),
    /// Everything else about groups.
    Group(GroupStep),
    /// The person says what a sensor is for.
    Choose(u32, Use),
    /// Ends the automation of a sensor.
    End(u32),
    /// Whether the person wants no alerts about a sensor.
    Quiet(u32, bool),
    /// Asks once more what a sensor is for, or leaves it.
    Change(u32),
    /// The person holds a sensor in the hand.
    Prove(u32),
    /// Opens the devices. The program does it.
    ShowDevices,
    /// Opens the cells. The program does it.
    ShowCells,
    /// Automation runs on this EvolOS again. The program does it.
    RunHere,
    /// Asks whether to forget what this version cannot read, or stops asking.
    AskToForget(bool),
    /// Forgets it. The program does it.
    Forget,
    /// Everything in the net, and the way to it and from it.
    Net(Step),
}

impl Action {
    fn number(self) -> Option<u32> {
        match self {
            Action::Switch(number, _) => Some(number),
            _ => None,
        }
    }

    /// What is at the same place once it has worked.
    fn turned(self) -> Option<Action> {
        match self {
            Action::Switch(number, on) => Some(Action::Switch(number, !on)),
            Action::SwitchGroup(number, on) => Some(Action::SwitchGroup(number, !on)),
            _ => None,
        }
    }
}

/// What the program knows about the devices of this EvolOS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paired {
    #[default]
    Nothing,
    /// There are some, but nothing is connected to them.
    NothingConnected,
    /// Their functions wait for a person who accepts them.
    NothingAccepted,
    Accepted,
}

/// Something that a person wanted and that has no answer yet.
pub(crate) struct Wish {
    id: u32,
    pub number: u32,
    pub on: bool,
    at: Duration,
    /// When it last went on, as far as this program can see.
    went_on: Duration,
    /// Device management has asked the person about it.
    was_asked: bool,
    /// The person has to answer.
    pub waits: bool,
    /// What the person said, or `false` if they said nothing in time.
    pub agreed: Option<bool>,
    /// The group whose switch the person used.
    pub group: Option<u32>,
    /// The program expects a question about it.
    pub needs_yes: bool,
}

pub struct Automation {
    pub(crate) things: Things,
    pub(crate) sensors: Sensors,
    pub(crate) groups: Groups,
    /// The alerts that a person has seen, while their reason lasts.
    pub(crate) seen: Vec<Seen>,
    /// The alerts that ended before a person saw them.
    pub(crate) over: Vec<Over>,
    /// What automations have told the person, and the person has seen.
    pub(crate) told_seen: BTreeMap<u32, Told>,
    /// The last alert that the person has seen, so that they can look at its reason.
    pub(crate) seen_last: Option<Cause>,
    /// `None` after a change, until somebody looks at the list.
    pub(crate) shown: Option<Shown>,
    pub(crate) devices: DevicesState,
    /// Since when Automation can say everything.
    pub(crate) active_since: Option<Duration>,
    /// The cell with the things is there.
    pub(crate) is_there: bool,
    /// Another version wrote what is saved.
    pub(crate) is_unreadable: bool,
    pub(crate) is_asked_to_forget: bool,
    pub(crate) paired: Paired,
    pub(crate) runs: Runs,
    pub(crate) wishes: Vec<Wish>,
    last_id: u32,
    /// The names of things whose wishes were lost with the cell, and what is known
    /// about these.
    pub(crate) unanswered: Vec<(ControlProblem, String)>,
    pub(crate) now: Duration,
    pub(crate) effects: Vec<AutomationRequest>,

    pub(crate) search: Editor,
    pub(crate) focus: Option<Action>,
    /// What the person went to. The focus differs from it if a measurement has
    /// turned the switch below it. Enter must not do the opposite then.
    meant: Option<Action>,
    /// What the person did with Enter. Once it has worked, they mean the way back.
    did: Option<Action>,
    pub(crate) hover: Option<Action>,
    pub(crate) pressed: Option<Action>,
    button: bool,
    pub(crate) hits: Vec<(Rect, Action)>,
    pub(crate) stops: Vec<Stop<Action>>,
    pub(crate) list: Scroll,
    pub(crate) nets: Nets,
    pub(crate) net: NetView,
}

impl Default for Automation {
    fn default() -> Self {
        Automation {
            things: Things::default(),
            sensors: Sensors::default(),
            groups: Groups::default(),
            seen: Vec::new(),
            over: Vec::new(),
            told_seen: BTreeMap::new(),
            seen_last: None,
            shown: None,
            devices: DevicesState::Missing,
            active_since: None,
            is_there: false,
            is_unreadable: false,
            is_asked_to_forget: false,
            paired: Paired::Nothing,
            runs: Runs::Here,
            wishes: Vec::new(),
            last_id: 0,
            unanswered: Vec::new(),
            now: Duration::ZERO,
            effects: Vec::new(),
            search: Editor::new(MAX_SEARCH),
            focus: None,
            meant: None,
            did: None,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            list: Scroll::default(),
            nets: Nets::default(),
            net: NetView::default(),
        }
    }
}

/// What the cells say.
impl Automation {
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        self.sensors.tick(now);
        self.groups.tick(now);
        self.nets.tick(now);
        while let Some(id) = self.nets.late(now) {
            self.answered(id, false);
        }
        self.follow_missing_group();
        while let Some(place) = self.wishes.iter().position(|wish| wish.is_late(now)) {
            let wish = self.wishes.remove(place);
            self.fail_wish(&wish, wish.without_answer());
        }
        self.end_late_groups();
        self.go_on_with_groups();
    }

    pub fn set_paired(&mut self, paired: Paired) {
        self.paired = paired;
    }

    pub fn set_runs(&mut self, runs: Runs) {
        let was_elsewhere = matches!(self.runs, Runs::Elsewhere { .. });
        self.runs = runs;
        if was_elsewhere && !matches!(self.runs, Runs::Elsewhere { .. }) {
            self.things.forget_passive();
        }
    }

    /// A new cell sends everything again.
    pub fn connected(&mut self) {
        self.lost();
        self.is_there = true;
        self.tell_zone();
    }

    /// The cell is gone, and with it every answer.
    pub fn lost(&mut self) {
        self.is_there = false;
        (self.devices, self.active_since) = (DevicesState::Missing, None);
        let lost = self.wishes.iter().filter_map(|wish| {
            let one = self.things.get(wish.number)?;
            Some((wish.without_answer(), full_name(one)))
        });
        self.unanswered.extend(lost);
        let waiting = self.groups.runs.iter().flat_map(|run| &run.waiting);
        let not_sent = waiting.filter_map(|(number, _)| {
            let one = self.things.get(*number)?;
            Some((ControlProblem::Busy, full_name(one)))
        });
        self.unanswered.extend(not_sent);
        self.wishes.clear();
        self.effects.clear();
        self.things.clear();
        self.sensors.clear();
        self.groups.clear();
        self.nets.clear();
        self.over.clear();
        (self.is_unreadable, self.is_asked_to_forget) = (false, false);
        self.net.changed();
        self.shown = None;
    }

    pub fn event(&mut self, event: AutomationEvent) {
        match event {
            AutomationEvent::Devices(state) => {
                self.devices = state;
                if state == DevicesState::Active {
                    self.active_since.get_or_insert(self.now);
                    self.things.forget_passive();
                } else {
                    self.active_since = None;
                }
            }
            AutomationEvent::Thing(thing) => {
                let has_changed = self.things.learn(thing, self.now);
                self.follow_dropped();
                self.follow(has_changed);
            }
            AutomationEvent::Gone(id) => {
                let has_changed = self.things.remove(&id);
                self.follow(has_changed);
            }
            AutomationEvent::Waiting { id } => {
                let wish = self.wishes.iter_mut().find(|wish| wish.id == id);
                if let Some(wish) = wish.filter(|wish| wish.agreed.is_none()) {
                    wish.waits = true;
                }
            }
            AutomationEvent::Switched { id, on } => self.switched(id, on),
            AutomationEvent::Sensor(sensor) => {
                self.follow_alert(&sensor);
                if self.sensors.learn(sensor) {
                    self.follow_things();
                }
                self.net.changed();
                self.forget_seen();
            }
            AutomationEvent::SensorGone(id) => {
                self.sensors.remove(&id);
                self.follow_things();
                self.net.changed();
                self.forget_seen();
            }
            AutomationEvent::Chosen { id } => {
                self.answered(id, true);
            }
            AutomationEvent::NotChosen { id } => {
                self.answered(id, false);
            }
            AutomationEvent::Group { data, last } => self.learn_group(&data, last),
            AutomationEvent::GroupGone(number) => self.group_gone(number),
            AutomationEvent::Net { data, last } => {
                if let Some(number) = self.nets.learn(&data, last) {
                    self.follow_net(number);
                }
                self.net.changed();
            }
            AutomationEvent::NetGone(number) => {
                self.nets.remove(number);
                self.follow_gone_net(number);
                self.follow_gone_net_page(number);
                self.net.changed();
            }
            AutomationEvent::Plan(known) => {
                self.follow_plan(&known);
                self.nets.learn_plan(known);
                self.net.changed();
            }
            AutomationEvent::PlanGone(number) => {
                self.follow_gone_plan(number);
                self.nets.remove_plan(number);
                self.told_seen.remove(&number);
                self.net.asked.take_if(|asked| *asked == number);
                self.net.changed();
            }
            AutomationEvent::View { number, view } => self.follow_view(number, view),
            AutomationEvent::ViewGone(number) => self.follow_gone_view(number),
            AutomationEvent::NetDevice(device) => {
                self.nets.learn_device(device);
                self.net.changed();
            }
            AutomationEvent::NetDeviceGone(owner) => {
                self.nets.remove_device(&owner);
                self.net.changed();
            }
            AutomationEvent::Unreadable(is_unreadable) => {
                (self.is_unreadable, self.is_asked_to_forget) = (is_unreadable, false);
            }
            AutomationEvent::Failed { id, problem } => {
                if let Some(wish) = self.end_wish(id) {
                    let problem = match problem {
                        ControlProblem::Unconfirmed => wish.without_answer(),
                        _ => problem,
                    };
                    self.fail_wish(&wish, problem);
                    self.go_on_with_groups();
                }
            }
        }
    }
}

/// Things, wishes and their questions.
impl Automation {
    /// Something was saved, or not.
    fn answered(&mut self, id: u32, is_saved: bool) {
        self.sensors.chosen(id, is_saved);
        self.group_answered(id, is_saved);
        match self.nets.answered(id, is_saved) {
            Some(About::Draft) => self.draft_answered(is_saved),
            Some(About::Net) => self.net_answered(is_saved),
            Some(About::View) => self.view_answered(),
            Some(About::Runs(_) | About::Gone(_)) | None => {}
        }
    }

    /// The list is another one now, perhaps without what somebody wanted.
    fn follow(&mut self, has_changed: bool) {
        self.net.changed();
        if has_changed {
            self.shown = None;
            let things = &self.things;
            self.wishes.retain(|wish| things.get(wish.number).is_some());
            self.follow_things();
            self.go_on_with_groups();
        }
    }

    fn end_wish(&mut self, id: u32) -> Option<Wish> {
        let place = self.wishes.iter().position(|wish| wish.id == id)?;
        Some(self.wishes.remove(place))
    }

    /// The state itself arrives with the thing, but only with the right to see it.
    fn switched(&mut self, id: u32, on: bool) {
        let now = self.now;
        let Some(wish) = self.end_wish(id) else {
            return;
        };
        let one = self.things.get_mut(wish.number);
        if let Some(one) = one.filter(|one| one.reported.is_none()) {
            one.answer = Some(Answer {
                wanted: wish.on,
                measured: on,
                at: now,
            });
        }
        self.go_on_with_groups();
    }

    fn fail_wish(&mut self, wish: &Wish, problem: ControlProblem) {
        if let Some(group) = wish.group {
            self.note_failure(group, wish.number);
        }
        self.fail(wish.number, problem);
    }

    pub(crate) fn fail(&mut self, number: u32, problem: ControlProblem) {
        let is_same = |did: &mut Action| did.number() == Some(number);
        self.did.take_if(is_same);
        if let Some(one) = self.things.get_mut(number) {
            one.problem = Some(problem);
        }
    }

    pub(crate) fn wish_for(&self, number: u32) -> Option<&Wish> {
        self.wishes.iter().find(|wish| wish.number == number)
    }

    /// Whether a person waits for an answer.
    pub fn is_waiting(&self) -> bool {
        !self.wishes.is_empty()
            || self.is_switching_any()
            || self.sensors.is_waiting()
            || self.groups.is_waiting()
            || self.nets.is_waiting()
    }

    /// Whether the person wanted exactly this just now. A wish can have only one
    /// question, so a second one gets no.
    pub fn may_ask(&mut self, thing: &ThingId, on: bool) -> bool {
        let (number, now) = (self.things.number_of(thing), self.now);
        let mut wishes = self.wishes.iter_mut();
        let wish = wishes.find(|wish| {
            let is_new = !wish.was_asked && now.saturating_sub(wish.at) <= JUST;
            Some(wish.number) == number && wish.on == on && is_new
        });
        if let Some(wish) = wish {
            (wish.was_asked, wish.went_on) = (true, now);
            return true;
        }
        false
    }

    /// The question about this thing is over. Without an answer, nobody agreed.
    pub fn end_question(&mut self, thing: &ThingId, agreed: bool) {
        let (number, now) = (self.things.number_of(thing), self.now);
        for wish in &mut self.wishes {
            if Some(wish.number) == number && wish.was_asked {
                (wish.waits, wish.agreed) = (false, Some(agreed));
                wish.went_on = now;
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.things.is_empty() && self.sensors.is_empty()
    }

    pub(crate) fn may_switch(&self, one: &Kept) -> bool {
        let is_active = self.devices == DevicesState::Active;
        is_active && one.kind == ThingKind::Output && one.is_reached && one.may_switch
    }
}

/// What a person does. The program around it carries out what these return.
impl Automation {
    pub fn take_effects(&mut self) -> Vec<AutomationRequest> {
        take(&mut self.effects)
    }

    /// What `Close` and the other views mean is up to the program around it.
    pub fn act(&mut self, action: Action) {
        match action {
            Action::Search => self.go(Some(action)),
            Action::Switch(number, on) => self.switch(number, on),
            Action::Choose(number, what_for) => {
                let id = self.next_id();
                let wish = self.sensors.choose(id, number, Some(what_for), self.now);
                self.effects.extend(wish);
            }
            Action::End(number) => {
                let id = self.next_id();
                let wish = self.sensors.choose(id, number, None, self.now);
                self.effects.extend(wish);
            }
            Action::Quiet(number, is_quiet) => {
                self.effects.extend(self.sensors.quiet(number, is_quiet));
            }
            Action::Change(number) => self.sensors.change(number),
            Action::Prove(number) => self.effects.extend(self.sensors.prove(number)),
            Action::Group(step) => self.group_step(step),
            Action::Close => {
                self.unanswered.clear();
                self.put_choice_aside();
                self.groups.was_removed = false;
                self.net.close();
                self.leave_focus();
                self.sensors.show_none_first();
            }
            Action::Net(step) => self.step(step),
            Action::AskToForget(is_asked) => self.is_asked_to_forget = is_asked,
            Action::Forget => self.is_asked_to_forget = false,
            Action::SwitchGroup(..) | Action::ShowDevices | Action::ShowCells | Action::RunHere => {
            }
        }
    }

    fn switch(&mut self, number: u32, on: bool) {
        let Some(one) = self.things.get(number) else {
            return;
        };
        // One wish after the other, or nobody knows which one an answer means.
        if self.wish_for(number).is_some() || !self.may_switch(one) {
            return;
        }
        // What the person wants now counts, and not what they wanted of the group.
        self.forget_in_runs(|one| one == number);
        if !self.send_wish(number, on, None, false) {
            return;
        }
        self.unanswered.clear();
        self.did_with(Action::Switch(number, on));
        if let Some(one) = self.things.get_mut(number) {
            (one.problem, one.answer) = (None, None);
        }
    }

    /// If it was done with Enter, the person means the way back once it has worked.
    pub(crate) fn did_with(&mut self, action: Action) {
        self.did = (self.focus == Some(action)).then_some(action);
    }

    /// No answer of the cell fits to two requests.
    pub(crate) fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    /// The time for a question begins now. Returns whether the thing is there.
    pub(crate) fn send_wish(
        &mut self,
        number: u32,
        on: bool,
        group: Option<u32>,
        needs_yes: bool,
    ) -> bool {
        let Some(thing) = self.things.id_of(number).cloned() else {
            return false;
        };
        let id = self.next_id();
        self.wishes.push(Wish {
            id,
            number,
            on,
            at: self.now,
            went_on: self.now,
            was_asked: false,
            waits: false,
            agreed: None,
            group,
            needs_yes,
        });
        self.effects
            .push(AutomationRequest::Switch { id, thing, on });
        true
    }

    pub(crate) fn clear_search(&mut self) {
        self.search = Editor::new(MAX_SEARCH);
        self.list = Scroll::default();
        self.shown = None;
    }

    pub fn wheel(&mut self, steps: i32) {
        if self.is_net_shown() {
            return self.net.wheel(steps);
        }
        self.list.wheel(steps);
    }

    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        let hit = hit_at(&self.hits, place);
        self.hover = hit;
        let was_pressed = core::mem::replace(&mut self.button, button);
        if button && !was_pressed {
            self.pressed = hit;
        }
        self.net.point(place);
        if button || !was_pressed {
            return None;
        }
        let action = self.pressed.take().filter(|&action| hit == Some(action))?;
        self.go(None);
        if self.point_in_field(fonts, action, place) {
            return None;
        }
        let name = self.groups.choice.as_mut().map(|choice| &mut choice.name);
        let editor = match action {
            Action::Search => Some(&mut self.search),
            Action::Group(GroupStep::Name) => name,
            _ => None,
        };
        if let Some(editor) = editor {
            editor.point(fonts, place);
            self.go(Some(action));
            return None;
        }
        Some(action)
    }

    /// Something above the view gets the pointer now, also the end of a click.
    pub fn let_go(&mut self) {
        (self.button, self.pressed, self.hover) = (false, None, None);
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> Option<Action> {
        if self.is_net_shown() {
            return self.key_in_net(fonts, key, layout);
        }
        let writes = self.writes();
        let is_choosing = self.is_choosing();
        match key.usage {
            keys::ESCAPE if is_choosing => return Some(Action::Group(GroupStep::Cancel)),
            // Without anything, there is only one page.
            keys::ESCAPE if self.is_empty() => return Some(Action::Close),
            keys::ESCAPE => return Some(Action::Net(Step::ToNet)),
            keys::TAB => self.move_focus(!key.shift),
            keys::PAGE_UP | keys::PAGE_DOWN => self.list.page(key.usage == keys::PAGE_DOWN),
            keys::UP | keys::DOWN => self.move_focus(key.usage == keys::DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if writes && is_choosing => {
                return self.enter_in_choice();
            }
            // From the search to what it found.
            keys::ENTER | keys::KEYPAD_ENTER if writes => self.move_focus(true),
            keys::LEFT | keys::RIGHT if !writes => self.move_focus(key.usage == keys::RIGHT),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !writes => return self.enter(),
            _ => {
                if let Some(edit) = keyboard::edit(layout, key) {
                    self.edit(fonts, edit);
                }
            }
        }
        None
    }

    pub fn write(&mut self, fonts: &mut Fonts, letter: char) {
        if self.is_net_shown() {
            return self.letter_in_net(fonts, letter);
        }
        self.edit(fonts, Edit::Insert(letter));
    }

    /// Whoever just begins to write means the search.
    fn edit(&mut self, fonts: &mut Fonts, edit: Edit) {
        if self.focus == Some(Action::Group(GroupStep::Name)) {
            return self.edit_name(fonts, edit);
        }
        let writes = self.focus == Some(Action::Search);
        let begins = matches!(edit, Edit::Insert(_)) && !self.is_empty();
        if !writes && !begins {
            return;
        }
        self.go(Some(Action::Search));
        self.search.edit(fonts, edit);
        self.shown = None;
        self.search_in_choice();
        self.list = Scroll::default();
    }

    /// Whether letters go to the search or to a name.
    pub(crate) fn writes(&self) -> bool {
        let is_text = |action| matches!(action, Action::Search | Action::Group(GroupStep::Name));
        self.focus.is_some_and(is_text)
    }

    /// Whether the Tab key would leave the view.
    pub fn is_at_end(&self, forward: bool) -> bool {
        is_at_end(&self.stops, self.focus, forward)
    }

    /// Something around the view has the focus now.
    pub fn leave_focus(&mut self) {
        self.go(None);
    }

    pub fn move_focus(&mut self, forward: bool) {
        let offered = self.net.next.take();
        let offered = offered.filter(|_| forward && self.focus.is_none() && self.is_net_shown());
        if let Some(action) = offered.map(Action::Net)
            && let Some(stop) = self
                .stops
                .iter()
                .find(|stop| stop.action == action)
                .copied()
        {
            self.go(Some(action));
            return self.net.show(&stop);
        }
        if let Some(stop) = next_stop(&self.stops, self.focus, forward) {
            self.go(Some(stop.action));
            if self.is_net_shown() {
                self.net.show(&stop);
            } else {
                self.list.show(&stop);
            }
        }
    }

    /// The person puts the focus here.
    pub(crate) fn go(&mut self, focus: Option<Action>) {
        (self.focus, self.meant, self.did) = (focus, focus, None);
    }

    /// If the switch has turned below the focus, the first Enter only says that the
    /// person has seen it.
    pub(crate) fn enter(&mut self) -> Option<Action> {
        if self.focus == self.meant {
            return self.focus;
        }
        self.meant = self.focus;
        None
    }

    /// The person has seen what the focus is on now, also if a switch has turned below it.
    pub fn knows_focus(&mut self) {
        self.meant = self.focus;
    }

    /// Keeps the focus at the same thing if its switch is another one now. Returns
    /// whether it changed.
    pub(crate) fn settle_focus(&mut self) -> bool {
        let is_there = |focus: &Action| self.stops.iter().any(|stop| stop.action == *focus);
        let turned = self.focus.and_then(Action::turned);
        // Once a question is answered, its buttons are gone, and another one is there.
        let next = match self.focus {
            Some(Action::Group(GroupStep::Tell(number, _))) => Some(GroupStep::Show(number)),
            Some(Action::Group(GroupStep::GoOn)) => Some(GroupStep::New),
            _ => None,
        };
        let next = next.map(Action::Group);
        let places = [self.meant, self.focus, turned, next];
        let found = places.into_iter().flatten().find(is_there);
        if found == self.focus {
            return false;
        }
        self.focus = found;
        if found.is_none() || found == next || (self.did.is_some() && self.did == self.meant) {
            // What the person wanted has worked, so they know that it turned.
            (self.meant, self.did) = (found, None);
        }
        true
    }
}

impl Wish {
    fn is_late(&self, now: Duration) -> bool {
        now.saturating_sub(self.went_on) >= PATIENCE
    }

    /// Its question is open.
    pub fn is_asked_now(&self) -> bool {
        (self.was_asked || self.waits) && self.agreed.is_none()
    }

    /// What is known if no answer comes any more. Nothing goes to a device before the
    /// person has agreed.
    fn without_answer(&self) -> ControlProblem {
        if (self.was_asked || self.waits) && self.agreed != Some(true) {
            ControlProblem::Declined
        } else {
            ControlProblem::Unconfirmed
        }
    }
}
