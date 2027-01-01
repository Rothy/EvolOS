//! What a person does in the net, without drawing it.

use alloc::vec::Vec;
use core::{mem::take, time::Duration};
use evolos_elements::flow::{Scroll, Stop};
use evolos_protocol::{AutomationRequest, PlanStart, Shown};
use evolos_setup::key_of;
use evolos_zones::Zone;

use super::{
    devices::{EditStep, NetEdit},
    draft::{Draft, DraftStep},
    kind::Kind,
    model::{End, Key, Model, Source},
    now::Sight,
    screens::{Own, step_of},
    words::{self, Clock},
};
use crate::{
    nets::About,
    state::{Action, Automation},
};

/// What a person does in the net. A node has a number that it keeps whatever changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The page with everything that is there, room by room.
    Things,
    /// The same page, for whoever has read that something there needs them.
    Notice,
    ToNet,
    /// The rooms, and how it is there now.
    Now,
    /// Shows the kept view of the rooms with this number, or everything.
    Show(Option<u32>),
    /// Keeps the view of the rooms, or keeps it no longer.
    Keep,
    Drop,
    /// The page that says where the kept view is shown.
    Screens,
    /// What this EvolOS should do with it. The program around the view carries it out.
    Assign(Shown),
    /// Says first what kiosk mode means.
    AskForKiosk,
    /// Shows the net with this number.
    Net(u32),
    NewNet,
    Devices,
    Starts(Option<Kind>),
    Everywhere,
    Effects(Option<Kind>),
    Node(u64),
    MoreRooms,
    /// One automation of several.
    Pick(Source),
    New,
    Change,
    Try,
    Runs(bool),
    AskToRemove(bool),
    Remove,
    /// Goes from an automation without a sentence to change to its card.
    ShowThing,
    /// Leaves what was opened last.
    Back,
    Draft(DraftStep),
    Edit(EditStep),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Net,
    Things,
    /// A net that a person makes or changes.
    Devices,
    /// How it is now, room by room.
    Now,
    /// Where a kept view of the rooms is shown.
    Screens,
}

/// The columns of the net.
pub(super) const COLUMNS: usize = 3;

#[derive(Default)]
pub(crate) struct NetView {
    pub(crate) page: Page,
    pub(super) model: Model,
    /// Something has changed since the model was made.
    is_stale: bool,
    /// What the person wants to see.
    pub(super) starts: Option<Kind>,
    pub(super) place: Option<Key>,
    pub(super) effects: Option<Kind>,
    pub(super) all_rooms: bool,
    /// The start or the effect that the person has selected.
    pub(super) selected: Option<u64>,
    /// One automation, if there are several with what is selected.
    pub(super) source: Option<Source>,
    /// The plan that the person perhaps wants to remove.
    pub(crate) asked: Option<u32>,
    pub(crate) draft: Option<Draft>,
    pub(crate) edit: Option<NetEdit>,
    /// Of each column, of the sentences, and of a whole page.
    pub(super) columns: [Scroll; COLUMNS],
    pub(super) foot: Scroll,
    pub(super) list: Scroll,
    pub(super) now: Scroll,
    pub(super) sight: Sight,
    pub(crate) own: Own,
    /// The height of the bar with the sentence in the last picture.
    pub(super) foot_height: i32,
    pub(super) is_small: bool,
    /// The automation that is in sight, and how high the net was then.
    pub(super) in_sight: Option<(u64, i32)>,
    pointer: (i32, i32),
    /// Where the Tab key goes first, after something was proposed.
    pub(crate) next: Option<Step>,
    /// The time on the wall and the steady clock at the same moment.
    wall: Option<(Duration, Duration)>,
}

impl NetView {
    /// What it shows is another one now, or has another state.
    pub fn changed(&mut self) {
        self.is_stale = true;
        if let Some(draft) = &mut self.draft {
            draft.things_changed();
        }
        if let Some(edit) = &mut self.edit {
            edit.things_changed();
        }
    }

    /// Whoever opens the view again begins with the net. What they have not saved stays.
    pub fn close(&mut self) {
        self.page = Page::Net;
        self.sight = Sight::default();
        self.foot_height = 0;
        self.look_away();
    }

    pub fn look_away(&mut self) {
        (self.starts, self.place, self.effects) = (None, None, None);
        self.all_rooms = false;
        self.next = None;
        self.forget_selection();
        self.begin_columns();
        self.changed();
    }

    pub fn point(&mut self, place: (i32, i32)) {
        self.pointer = place;
    }

    fn scrolls(&mut self) -> Vec<&mut Scroll> {
        if self.page == Page::Devices {
            return self.edit.iter_mut().map(|edit| &mut edit.scroll).collect();
        }
        if self.page == Page::Now {
            return Vec::from([&mut self.now]);
        }
        let choices = self.draft.iter_mut().map(|draft| &mut draft.scroll);
        let mut all: Vec<&mut Scroll> = choices.collect();
        if self.is_small {
            all.push(&mut self.list);
        } else {
            all.push(&mut self.foot);
            all.extend(&mut self.columns);
        }
        all
    }

    /// Scrolls what is below the pointer.
    pub fn wheel(&mut self, steps: i32) {
        let pointer = self.pointer;
        let mut all = self.scrolls().into_iter();
        if let Some(scroll) = all.find(|one| one.area.contains(pointer) && one.limit > 0) {
            scroll.wheel(steps);
        }
    }

    pub(super) fn page_by(&mut self, down: bool) {
        let mut all = self.scrolls().into_iter();
        if let Some(scroll) = all.find(|one| one.limit > 0) {
            scroll.page(down);
        }
    }

    /// Brings what has the focus now into sight.
    pub fn show(&mut self, stop: &Stop<Action>) {
        for scroll in self.scrolls() {
            scroll.show(stop);
        }
    }

    pub(super) fn clock(&self, now: Duration) -> Clock {
        let wall = self.wall;
        Clock {
            now,
            wall: wall.map(|(wall, then)| wall + now.saturating_sub(then)),
        }
    }

    /// Where all automations of the open net come from.
    #[cfg(test)]
    pub(crate) fn sources(&self) -> Vec<Source> {
        self.model.paths.iter().map(|path| path.source).collect()
    }

    /// Whether the automation that the person chose is still there. It can be gone by itself,
    /// and after a restart of Automation, it comes back.
    fn shows_source(&self) -> bool {
        self.source
            .is_some_and(|source| self.model.path(source).is_some())
    }

    /// The same for a start or an effect.
    fn shows_selected(&self) -> bool {
        self.selected
            .is_some_and(|selected| self.model.find(selected).is_some())
    }

    /// The same for a room.
    pub(super) fn shows_place(&self) -> bool {
        let place = self.place.as_ref();
        place.is_some_and(|place| self.model.place(place).is_some())
    }

    fn forget_selection(&mut self) {
        (self.selected, self.source, self.asked) = (None, None, None);
        self.foot = Scroll::default();
    }

    fn begin_columns(&mut self) {
        self.columns = Default::default();
        (self.list, self.now) = (Scroll::default(), Scroll::default());
    }
}

impl Automation {
    /// What a clock on the wall shows at the moment of the last tick, in
    /// milliseconds since 1970. Without it, the net says how long ago something was.
    pub fn set_clock(&mut self, on_the_wall: Option<u64>) {
        let before = self.today();
        let wall = on_the_wall.map(Duration::from_millis);
        self.net.wall = wall.map(|wall| (wall, self.now));
        if self.today() != before {
            // What was tomorrow is today.
            self.net.changed();
        }
    }

    /// The day since 1970 and its minute, as a clock on the wall shows them.
    pub(super) fn day_and_minute(&self) -> Option<(u32, u16)> {
        let wall = self.net.clock(self.now).wall?.as_secs();
        let day = u32::try_from(wall / 86_400).ok()?;
        Some((day, (wall % 86_400 / 60) as u16))
    }

    pub(super) fn today(&self) -> Option<u32> {
        self.day_and_minute().map(|(day, _)| day)
    }

    fn place(&self) -> Option<&'static Zone> {
        evolos_zones::find(self.nets.zone()?)
    }

    /// Whether anybody knows when the sun rises and sets here.
    pub(super) fn has_sun(&self) -> bool {
        self.place().is_some_and(Zone::has_sun)
    }

    /// The day and the minute on the wall that are so many minutes after the sun sets on
    /// this day, or rises. In the far north, it can be the day after.
    pub(super) fn by_sun(&self, day: u32, sets: bool, after: i16) -> Option<(u32, u16)> {
        let place = self.place()?;
        let at = place.sun(day.into(), sets)? + i64::from(after);
        let offset = place.local(u64::try_from(at).ok()? * 60_000).offset_minutes;
        let local = u64::try_from(at + i64::from(offset)).ok()?;
        Some((u32::try_from(local / 1440).ok()?, (local % 1440) as u16))
    }

    /// When a time or the sun starts something next. Days are as in [`PlanStart::At`].
    pub(super) fn next_time(&self, start: &PlanStart) -> Option<(u32, u16)> {
        let now = self.day_and_minute()?;
        let days = match *start {
            PlanStart::At { days, .. } | PlanStart::Sun { days, .. } => days,
            _ => return None,
        };
        let is_on = |day: &u32| days >> words::weekday(u64::from(*day)) & 1 == 1;
        let some = (now.0.saturating_sub(1)..=now.0 + 7).filter(is_on);
        let mut times = some.filter_map(|day| match *start {
            PlanStart::Sun { sets, after, .. } => self.by_sun(day, sets, after),
            PlanStart::At { minute, .. } => Some((day, minute)),
            _ => None,
        });
        times.find(|time| *time > now)
    }

    /// The net or the devices in it, and not the list of things.
    pub(crate) fn is_net_shown(&self) -> bool {
        self.net.page != Page::Things && !self.is_empty()
    }

    pub(crate) fn is_picture_shown(&self) -> bool {
        self.net.page == Page::Net && !self.is_empty()
    }

    pub(crate) fn refresh_net(&mut self) {
        if take(&mut self.net.is_stale) {
            self.check_sight();
            self.net.model = self.make_model();
        }
    }

    pub(super) fn selected_end(&self) -> Option<&End> {
        self.net.model.find(self.net.selected?)
    }

    /// Makes sure that the filters show the automation that is meant.
    pub(super) fn show_source(&mut self) {
        self.net.changed();
        self.refresh_net();
        let net = &self.net;
        let path = net.source.and_then(|source| net.model.path(source));
        if path.is_some_and(|path| !net.shows(path)) {
            (self.net.starts, self.net.place, self.net.effects) = (None, None, None);
            self.net.changed();
        }
    }

    pub(crate) fn foot_height(&self) -> i32 {
        if self.is_net_shown() {
            self.net.foot_height
        } else {
            0
        }
    }

    /// The one plan that is meant now. `None` as long as the person makes or changes
    /// something: then the draft is meant.
    pub(crate) fn meant_plan(&self) -> Option<u32> {
        match self.net.meant()[..] {
            [path] => match self.net.model.paths[path].source {
                Source::Plan(number) => Some(number),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn step(&mut self, step: Step) {
        let had_focus = self.focus.is_some();
        self.net.next = None;
        self.refresh_net();
        let next = match step {
            Step::Draft(did) => return self.draft_step(did),
            Step::Edit(did) => return self.edit_step(did),
            Step::New => return self.begin_draft(),
            Step::NewNet => return self.begin_net(None),
            Step::Devices => {
                let open = self.nets.open().map(|(number, _)| number);
                return self.begin_net(open);
            }
            Step::Back => {
                self.step_back();
                return;
            }
            Step::Things | Step::Notice | Step::ShowThing => {
                if step == Step::ShowThing
                    && let Some(Source::Group(number)) = self.meant_source()
                {
                    self.groups.to_show = Some(number);
                }
                self.net.page = Page::Things;
                self.net.asked = None;
                self.list = Scroll::default();
                self.hover = None;
                Step::ToNet
            }
            Step::Now => {
                // "What is on" means everything, also for somebody who is there already.
                if self.net.page == Page::Now {
                    self.show_view(None);
                }
                self.net.page = Page::Now;
                (self.net.starts, self.net.place, self.net.effects) = (None, None, None);
                self.filtered();
                self.put_choice_aside();
                self.hover = None;
                Step::ToNet
            }
            Step::Show(number) => self.show_view(number),
            Step::Keep => {
                self.keep(None);
                return;
            }
            Step::Drop => {
                self.drop_view();
                return;
            }
            Step::Screens => {
                if self.net.sight.of.is_none() && self.net.sight.sent.is_none() {
                    return;
                }
                self.net.page = Page::Screens;
                self.net.own.is_asked = false;
                self.hover = None;
                Step::Show(self.net.sight.of)
            }
            Step::AskForKiosk => {
                self.net.own.is_asked = true;
                Step::Assign(Shown::Forced)
            }
            Step::Assign(shown) => {
                self.net.own.is_asked = false;
                step_of(shown)
            }
            Step::ToNet => {
                let was_now = self.net.page == Page::Now;
                self.net.sight.came = None;
                self.net.page = Page::Net;
                self.net.changed();
                self.put_choice_aside();
                self.hover = None;
                if was_now { Step::Now } else { Step::Things }
            }
            Step::Net(number) => {
                if self.nets.get(number).is_none() {
                    return;
                }
                self.forget_untouched_draft();
                self.nets.choose(number);
                self.net.all_rooms = false;
                (self.net.starts, self.net.place, self.net.effects) = (None, None, None);
                self.filtered();
                step
            }
            Step::Starts(kind) => {
                self.net.starts = kind;
                self.filtered();
                step
            }
            Step::Effects(kind) => {
                self.net.effects = kind;
                self.filtered();
                step
            }
            Step::Everywhere => {
                (self.net.place, self.net.all_rooms) = (None, false);
                self.filtered();
                step
            }
            Step::MoreRooms => {
                self.net.all_rooms = true;
                self.net.columns[1] = Scroll::default();
                Step::Everywhere
            }
            Step::Node(id) => match self.select_node(id) {
                Some(step) => step,
                None => return,
            },
            Step::Pick(source) => {
                self.net.source = (self.net.source != Some(source)).then_some(source);
                self.net.asked = None;
                self.net.foot = Scroll::default();
                match self.net.source {
                    Some(Source::Plan(_)) => Step::Change,
                    Some(_) => Step::ShowThing,
                    None => step,
                }
            }
            Step::Change => {
                if self.show_unsaved() {
                    return;
                }
                let known = self.meant_plan().and_then(|number| self.nets.plan(number));
                if let Some(known) = known.filter(|_| self.may_change_nets()) {
                    let draft = Draft::of(known);
                    self.net.source = None;
                    self.open_draft(draft);
                }
                return;
            }
            Step::Try => {
                let plan = self.meant_plan().filter(|_| self.may_change_nets());
                if let Some(number) = plan.filter(|&number| !self.nets.is_tried(number)) {
                    self.nets.begin_trial(number, self.now);
                    self.effects.push(AutomationRequest::TryPlan(number));
                }
                return;
            }
            Step::Runs(runs) => {
                self.let_run(runs);
                return;
            }
            Step::AskToRemove(is_asked) => {
                self.net.asked = self.meant_plan().filter(|_| is_asked);
                if !is_asked {
                    self.go_on_with_draft();
                }
                Step::AskToRemove(!is_asked)
            }
            Step::Remove => {
                let number = self.net.asked.filter(|_| self.may_change_nets());
                if let Some(number) = number.filter(|one| Some(*one) == self.meant_plan()) {
                    let id = self.next_id();
                    self.nets.begin(id, About::Gone(number), self.now);
                    self.effects
                        .push(AutomationRequest::RemovePlan { id, number });
                }
                self.net.asked = None;
                self.go_on_with_draft();
                Step::New
            }
        };
        // Whoever uses the mouse sees no focus.
        if had_focus {
            self.go(Some(Action::Net(next)));
        }
    }

    /// A question came while the person made something. It is still there.
    fn go_on_with_draft(&mut self) {
        if self.net.draft.is_some() {
            self.net.forget_selection();
            self.net.changed();
        }
    }

    pub(super) fn filtered(&mut self) {
        self.net.forget_selection();
        self.net.begin_columns();
        self.net.changed();
    }

    /// The one automation that is meant, wherever it comes from.
    pub(super) fn meant_source(&self) -> Option<Source> {
        match self.net.meant()[..] {
            [path] => Some(self.net.model.paths[path].source),
            _ => None,
        }
    }

    fn let_run(&mut self, runs: bool) {
        let known = self.meant_plan().and_then(|number| self.nets.plan(number));
        let Some(known) = known.filter(|_| self.may_change_nets()) else {
            return;
        };
        let about = About::Runs(known.number);
        if known.plan.runs == runs || self.nets.is_saving(about) {
            return;
        }
        let (number, mut plan) = (known.number, known.plan.clone());
        plan.runs = runs;
        let id = self.next_id();
        let request = self.nets.save_plan(id, about, Some(number), plan, self.now);
        self.effects.push(request);
    }

    /// A room, a type, or something that starts or happens. Returns where the keyboard
    /// goes, or nothing if it is not there.
    fn select_node(&mut self, id: u64) -> Option<Step> {
        use super::arrange::What;
        let step = Step::Node(id);
        let model = &self.net.model;
        if let Some(place) = model.places.iter().find(|place| place.id == id) {
            let is_same = self.net.place.as_ref() == Some(&place.key);
            self.net.place = (!is_same).then(|| place.key.clone());
            self.filtered();
            return Some(step);
        }
        if let Some(end) = model.find(id) {
            let (key, is_start) = (end.key.clone(), model.is_start(id));
            if self.fill_draft(&key, is_start) {
                return None;
            }
            let is_same = self.net.selected == Some(id) && self.net.source.is_none();
            self.net.forget_selection();
            self.net.selected = (!is_same).then_some(id);
            // A bundle can stand there with the one that was meant before.
            self.net.changed();
            return Some(step);
        }
        match self.net.bundle(id)? {
            What::Starts(kind) => {
                self.net.starts = Some(kind);
                self.filtered();
                Some(Step::Starts(Some(kind)))
            }
            What::Effects(kind) => {
                self.net.effects = Some(kind);
                self.filtered();
                Some(Step::Effects(Some(kind)))
            }
            What::StartRoom(place) | What::EffectRoom(place) => {
                self.net.place = Some(self.net.model.places.get(place)?.key.clone());
                self.filtered();
                Some(Step::Everywhere)
            }
            _ => None,
        }
    }

    /// Each time closes what was opened last.
    fn step_back(&mut self) {
        let has_focus = self.focus.is_some();
        if self.net.page == Page::Devices {
            return self.edit_step(EditStep::Cancel);
        }
        if self.net.page == Page::Screens {
            self.net.page = Page::Now;
            return self.go(has_focus.then_some(Action::Net(Step::Screens)));
        }
        if self.net.page == Page::Now && !self.net.shows_place() {
            let is_changed = self.is_sight_changed();
            return self.step(if is_changed {
                Step::Show(self.net.sight.came)
            } else {
                Step::ToNet
            });
        }
        let draft = self.draft().filter(|_| self.net.page == Page::Net);
        let open = draft.map(|draft| draft.open);
        let next = match open {
            Some(Some(part)) => return self.draft_step(DraftStep::Open(part)),
            // Only "Cancel" gives up what the person has made.
            Some(None) if self.has_unsaved() => return,
            Some(None) => return self.draft_step(DraftStep::Cancel),
            None if self.net.asked.is_some() => {
                self.net.asked = None;
                self.go_on_with_draft();
                Step::AskToRemove(true)
            }
            None if self.net.shows_source() => {
                let source = self.net.source.take();
                self.net.changed();
                match (source, self.net.selected) {
                    (_, None) | (None, _) => Step::New,
                    (Some(source), _) => Step::Pick(source),
                }
            }
            None if self.net.shows_selected() => {
                let selected = self.net.selected;
                self.net.forget_selection();
                self.net.changed();
                selected.map_or(Step::New, Step::Node)
            }
            None if self.net.shows_place() => {
                let place = self.net.place.take();
                self.filtered();
                place.map_or(Step::New, |place| Step::Node(place.id()))
            }
            None if self.net.starts.or(self.net.effects).is_some() || self.net.all_rooms => {
                (self.net.starts, self.net.effects) = (None, None);
                self.net.all_rooms = false;
                self.filtered();
                Step::Starts(None)
            }
            None => return,
        };
        if has_focus {
            self.go(Some(Action::Net(next)));
        }
    }

    /// Whether there is something that Escape closes before the view itself. Only what the
    /// person can see counts, or the key would seem to do nothing.
    pub(super) fn can_go_back(&self) -> bool {
        let net = &self.net;
        if net.page == Page::Net
            && let Some(draft) = self.draft()
        {
            // It is still there when the person comes back.
            return draft.open.is_some() || !self.has_unsaved();
        }
        matches!(net.page, Page::Devices | Page::Screens)
            || net.page == Page::Now && !self.is_as_it_came()
            || net.asked.is_some()
            || net.shows_source()
            || net.shows_selected()
            || net.shows_place()
            || net.starts.or(net.effects).is_some()
            || net.all_rooms
    }

    /// What a step means now, for somebody who sees an older picture.
    pub(crate) fn about_net_step(&self, step: Step) -> u64 {
        let net = &self.net;
        let plan = || {
            let source = self.meant_source();
            let plan = self.meant_plan().and_then(|number| self.nets.plan(number));
            key_of(&(source, plan.map(|known| &known.plan), net.asked))
        };
        let name = |number: u32| self.nets.get(number).map(|net| &net.name);
        match step {
            // The second click takes back the first one.
            Step::Node(id) => {
                let is_place = net.place.as_ref().is_some_and(|place| place.id() == id);
                key_of(&(net.selected == Some(id), is_place))
            }
            Step::Net(number) => key_of(&name(number)),
            Step::Show(_)
            | Step::Keep
            | Step::Drop
            | Step::Screens
            | Step::Assign(_)
            | Step::AskForKiosk => self.about_view_step(step),
            Step::Devices | Step::New => key_of(&self.nets.open().map(|(_, net)| &net.name)),
            Step::Pick(source) => {
                let path = net.model.path(source);
                key_of(&(net.source == Some(source), path.map(|path| path.sentence())))
            }
            Step::Change
            | Step::Try
            | Step::Runs(_)
            | Step::AskToRemove(_)
            | Step::Remove
            | Step::ShowThing => plan(),
            Step::Back => key_of(&(net.page as u8, net.selected, net.source, net.asked)),
            Step::Draft(did) => self.about_draft(did),
            Step::Edit(did) => self.about_edit(did),
            Step::Things
            | Step::Notice
            | Step::ToNet
            | Step::Now
            | Step::NewNet
            | Step::Starts(_)
            | Step::Everywhere
            | Step::Effects(_)
            | Step::MoreRooms => 0,
        }
    }

    fn about_draft(&self, step: DraftStep) -> u64 {
        let Some(draft) = &self.net.draft else {
            return 0;
        };
        let of = (draft.net, draft.number());
        match step {
            DraftStep::Contact(number) | DraftStep::Output(number) => {
                key_of(&(of, self.things.id_of(number)))
            }
            DraftStep::Value(number) => key_of(&(of, self.sensors.id_of(number))),
            DraftStep::Group(number) => {
                let known = self.groups.get(number);
                key_of(&(
                    of,
                    known.map(|known| (&known.group.name, &known.group.members)),
                ))
            }
            // This opens and closes, and a day goes on and off.
            DraftStep::Open(part) => key_of(&(of, draft.open == Some(part))),
            DraftStep::Day(_) | DraftStep::Save => {
                key_of(&(of, draft.plan(), draft.is_new_elsewhere, draft.is_gone))
            }
            _ => key_of(&(of, draft.open)),
        }
    }

    /// The question that is open in the net, if there is one.
    pub(crate) fn question_in_net(&self) -> Option<u64> {
        if self.net.page == Page::Devices {
            let edit = self.net.edit.as_ref()?;
            return Some(key_of(&("net", edit.number(), edit.is_asked)));
        }
        if self.net.page == Page::Now {
            return None;
        }
        if let Some(draft) = self.draft() {
            return Some(key_of(&("plan", draft.net, draft.number())));
        }
        let number = self
            .net
            .asked
            .filter(|one| Some(*one) == self.meant_plan())?;
        Some(key_of(&("remove", number)))
    }
}
