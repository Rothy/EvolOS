//! What a person does with a draft, and what becomes of it once it is saved or somebody
//! else changes the same automation.

use core::mem::take;
use evolos_elements::flow::Scroll;
use evolos_protocol::{
    EVERY_DAY, Harm, KnownPlan, PlanDoes, PlanStart, Senseless, Side, Target, ThingId, ThingKind,
};

use super::{
    draft::{Dial, Draft, DraftStep, next_day, step},
    kind::Kind,
    model::{Key, Source},
    sentence::Part,
    state::{Page, Step},
    words,
};
use crate::{
    groups::Part as Member,
    nets::About,
    state::{Action, Automation},
};

/// A new automation begins with this time of day.
const MORNING: u16 = 8 * 60;
const EVENING: (u16, u16) = (22 * 60, 6 * 60);
/// How long something stays on at first.
const A_WHILE: u32 = 10 * 60;

impl Automation {
    /// Whether a person can make and change automations and nets here now.
    pub(crate) fn may_change_nets(&self) -> bool {
        self.may_change_groups() && self.nets.open().is_some()
    }

    /// The draft of the net that is shown.
    pub(super) fn draft(&self) -> Option<&Draft> {
        let open = self.nets.open().map(|(number, _)| number);
        let draft = self.net.draft.as_ref();
        // A question whether to remove something comes first.
        draft.filter(|draft| Some(draft.net) == open && self.net.asked.is_none())
    }

    /// Whoever makes an automation selects its start and what it switches also in the net.
    /// Returns whether somebody makes one.
    pub(super) fn fill_draft(&mut self, key: &Key, is_start: bool) -> bool {
        if self.draft().is_none() {
            return false;
        }
        if self.nets.is_saving(About::Draft) {
            return true;
        }
        let start = match key.clone() {
            Key::Time(minute, days) => Some(PlanStart::At { minute, days }),
            Key::Once(day, minute) => Some(PlanStart::Once { day, minute }),
            Key::Sun(sets, after, days) => Some(PlanStart::Sun { sets, after, days }),
            Key::Contact(id) => Some(self.start_with(id)),
            Key::Value(sensor, side, at) => Some(PlanStart::Value { sensor, side, at }),
            Key::Measured(id) => self.limit_near(&id),
            _ => None,
        };
        let target = match key.clone() {
            Key::Output(id) => {
                let number = self.things.number_of(&id);
                let is_good = number.is_some_and(|number| self.is_harmless(number));
                is_good.then_some(Target::Output(id))
            }
            Key::Group(number) if self.is_group_harmless(number) => Some(Target::Group(number)),
            _ => None,
        };
        let has_focus = self.focus.is_some();
        let is_you = matches!(key, Key::You);
        let Some(draft) = &mut self.net.draft else {
            return false;
        };
        let part = match (start, target) {
            (Some(start), _) => {
                draft.begin_with(start);
                draft.missing()
            }
            (_, Some(target)) => {
                draft.switch(target);
                draft.missing()
            }
            _ if is_you => {
                draft.tell_you();
                draft.missing()
            }
            // The list says why this one does not switch by itself.
            _ if is_start => Some(Part::Start),
            _ => Some(Part::Target),
        };
        draft.show(part);
        self.net.changed();
        if has_focus {
            self.go(Some(match part {
                Some(part) => step(DraftStep::Open(part)),
                None => step(DraftStep::Save),
            }));
        }
        true
    }

    /// Whether an output may switch by itself.
    pub(super) fn is_harmless(&self, number: u32) -> bool {
        let one = self.things.get(number);
        one.is_some_and(|one| {
            one.kind == ThingKind::Output && one.may_switch && one.harm == Harm::Harmless
        })
    }

    /// The same for all outputs of a group.
    pub(super) fn is_group_harmless(&self, number: u32) -> bool {
        let Some(known) = self.groups.get(number) else {
            return false;
        };
        let mut has_any = false;
        let is_good = self.parts_of(&known.group.members).iter().all(|part| {
            let &Member::Thing(number, one) = part else {
                return true;
            };
            if one.kind != ThingKind::Output {
                return true;
            }
            has_any = true;
            self.is_harmless(number)
        });
        has_any && is_good
    }

    /// Whether there is one that the person would miss, in whatever net.
    pub(super) fn has_unsaved(&self) -> bool {
        let draft = self.net.draft.as_ref();
        self.nets.is_saving(About::Draft) || draft.is_some_and(Draft::is_in_the_way)
    }

    /// Whether a sentence can be about the draft that the person sees.
    pub(crate) fn has_draft_to_change(&self) -> bool {
        let draft = self.draft();
        draft.is_some_and(|draft| draft.start.is_some() || draft.target.is_some())
    }

    /// Whoever begins something else sees first what they have not saved yet. Returns
    /// whether there is something.
    pub(super) fn show_unsaved(&mut self) -> bool {
        if !self.has_unsaved() {
            return false;
        }
        let is_shown = self.draft().is_some();
        let Some(draft) = &mut self.net.draft else {
            return false;
        };
        draft.was_left = !is_shown;
        let (net, part) = (draft.net, draft.open);
        self.nets.choose(net);
        self.net.page = Page::Net;
        self.net.asked = None;
        self.net.changed();
        if self.focus.is_some() {
            self.go(Some(step(part.map_or(DraftStep::Save, DraftStep::Open))));
        }
        true
    }

    /// A new one, with whatever the person has selected.
    pub(super) fn begin_draft(&mut self) {
        if self.show_unsaved() {
            return;
        }
        let Some((net, _)) = self.nets.open().filter(|_| self.may_change_nets()) else {
            return;
        };
        if self.nets.is_full() {
            return;
        }
        let mut draft = Draft::new(net);
        let key = self.selected_end().map(|end| end.key.clone());
        match key {
            Some(Key::Time(minute, days)) => draft.start = Some(PlanStart::At { minute, days }),
            Some(Key::Once(day, minute)) => draft.start = Some(PlanStart::Once { day, minute }),
            Some(Key::Sun(sets, after, days)) => {
                draft.start = Some(PlanStart::Sun { sets, after, days });
            }
            Some(Key::Contact(id)) => draft.start = Some(self.start_with(id)),
            Some(Key::Value(sensor, side, at)) => {
                draft.start = Some(PlanStart::Value { sensor, side, at });
            }
            Some(Key::Measured(sensor)) => draft.start = self.limit_near(&sensor),
            Some(Key::Output(id)) => {
                let number = self.things.number_of(&id);
                if number.is_some_and(|number| self.is_harmless(number)) {
                    draft.switch(Target::Output(id));
                }
            }
            Some(Key::Group(number)) if self.is_group_harmless(number) => {
                draft.switch(Target::Group(number));
            }
            Some(Key::You) => draft.tell_you(),
            _ => {}
        }
        let part = draft.missing();
        draft.show(part);
        self.open_draft(draft);
    }

    /// Everything about the old one is over.
    pub(super) fn open_draft(&mut self, mut draft: Draft) {
        draft.begin_here();
        self.nets.forget_failure(About::Draft);
        self.net.asked = None;
        let part = draft.open;
        self.net.draft = Some(draft);
        self.net.changed();
        if self.focus.is_some() {
            self.go(Some(part.map_or(step(DraftStep::Save), |part| {
                step(DraftStep::Open(part))
            })));
        }
    }

    /// A window that opens says more than one that closes, and a button that is pressed
    /// more than one that is not.
    fn start_with(&self, thing: ThingId) -> PlanStart {
        let on = self.open_while(&thing).unwrap_or(true);
        PlanStart::Contact { thing, on }
    }

    /// Above what is measured now.
    fn limit_near(&self, sensor: &ThingId) -> Option<PlanStart> {
        let (_, one) = self.sensors.find(sensor)?;
        let now = one.thousandths.unwrap_or_default();
        let at = (now.div_euclid(1000).saturating_add(1)).saturating_mul(1000);
        Some(PlanStart::Value {
            sensor: sensor.clone(),
            side: Side::Above,
            at,
        })
    }

    pub(super) fn draft_step(&mut self, did: DraftStep) {
        match did {
            DraftStep::Save => return self.save_draft(),
            DraftStep::Cancel => return self.cancel_draft(),
            _ => {}
        }
        if self.nets.is_saving(About::Draft) || self.draft().is_none() {
            return;
        }
        let begin = match did {
            DraftStep::Contact(number) => {
                let id = self.things.id_of(number).cloned();
                id.map(|id| self.start_with(id))
            }
            DraftStep::Value(number) => {
                let id = self.sensors.id_of(number).cloned();
                id.and_then(|id| self.limit_near(&id))
            }
            _ => None,
        };
        let target = match did {
            DraftStep::Output(number) if self.is_harmless(number) => {
                self.things.id_of(number).cloned().map(Target::Output)
            }
            DraftStep::Group(number) if self.is_group_harmless(number) => {
                Some(Target::Group(number))
            }
            _ => None,
        };
        let has_focus = self.focus.is_some();
        let now = self.day_and_minute();
        let has_sun = self.has_sun();
        // Whoever wants a time in place of the sun begins with the one that they see.
        let start = self
            .net
            .draft
            .as_ref()
            .and_then(|draft| draft.start.as_ref());
        let by_sun = match (start, now) {
            (Some(start @ &PlanStart::Sun { sets, after, .. }), Some(now)) => {
                let today = self.by_sun(now.0, sets, after);
                today.map(|(_, minute)| (minute, self.next_time(start)))
            }
            _ => None,
        };
        let Some(draft) = &mut self.net.draft else {
            return;
        };
        draft.was_left = false;
        let mut next = None;
        match did {
            DraftStep::Open(part) => {
                let is_open = draft.open == Some(part);
                draft.show((!is_open).then_some(part));
            }
            DraftStep::Begins(Kind::Times) => {
                // Whoever has chosen one already keeps it.
                let is_time = draft.start.as_ref().is_some_and(PlanStart::is_time);
                let morning = (!is_time).then_some(PlanStart::At {
                    minute: MORNING,
                    days: EVERY_DAY,
                });
                if let Some(morning) = morning {
                    draft.begin_with(morning);
                }
                draft.show(Some(Part::Time));
                let dial = match draft.start {
                    Some(PlanStart::Sun { .. }) => Dial::Sun,
                    _ => Dial::Hour,
                };
                next = Some(step(DraftStep::Dial(dial)));
            }
            DraftStep::Begins(kind) => {
                (draft.begins, draft.rows) = (Some(kind), None);
                draft.scroll = Scroll::default();
            }
            DraftStep::Contact(_) | DraftStep::Value(_) => {
                let Some(start) = begin else {
                    return;
                };
                let part = match start {
                    PlanStart::Value { .. } => Some(Part::Limit),
                    _ => draft.target.is_none().then_some(Part::Target),
                };
                draft.begin_with(start);
                draft.show(part);
            }
            DraftStep::Output(_) | DraftStep::Group(_) => {
                let Some(target) = target else {
                    return;
                };
                draft.switch(target);
                let part = draft.missing();
                draft.show(part);
            }
            DraftStep::You => {
                draft.tell_you();
                let part = draft.missing();
                draft.show(part);
            }
            DraftStep::On(new) => {
                if let Some(PlanStart::Contact { on, .. }) = &mut draft.start {
                    *on = new;
                }
                next = draft.go_on(Part::On);
            }
            DraftStep::Above(is_above) => {
                if let Some(PlanStart::Value { side, .. }) = &mut draft.start {
                    *side = if is_above { Side::Above } else { Side::Below };
                }
            }
            DraftStep::Does(does) => {
                let is_time = draft.start.as_ref().is_some_and(PlanStart::is_time);
                let is_told = draft.does == PlanDoes::Tells;
                if does == PlanDoes::While && is_time || is_told {
                    return;
                }
                draft.does = match does {
                    PlanDoes::OnFor(_) => PlanDoes::OnFor(A_WHILE),
                    does => does,
                };
                if let PlanDoes::OnFor(_) = does {
                    draft.show(Some(Part::For));
                } else {
                    next = draft.go_on(Part::Does);
                }
            }
            DraftStep::Turn(dial, up) => draft.turn(dial, up),
            DraftStep::Day(chosen) => match (&mut draft.start, now) {
                (Some(PlanStart::At { days, .. } | PlanStart::Sun { days, .. }), _) => {
                    *days ^= 1 << chosen.min(6);
                }
                (Some(PlanStart::Once { day, minute }), Some(now)) => {
                    *day = next_day(now, *minute, Some(chosen.min(6)));
                }
                _ => {}
            },
            DraftStep::Days(new) => match &mut draft.start {
                Some(PlanStart::Sun { days, .. }) => *days = new,
                Some(PlanStart::At { minute, .. } | PlanStart::Once { minute, .. }) => {
                    let (minute, days) = (*minute, new);
                    draft.start = Some(PlanStart::At { minute, days });
                }
                _ => {}
            },
            DraftStep::Once => {
                let once = match (&draft.start, now) {
                    (Some(PlanStart::At { minute, .. }), Some(now)) => {
                        Some((next_day(now, *minute, None), *minute))
                    }
                    _ => by_sun.and_then(|(_, next)| next),
                };
                if let Some((day, minute)) = once {
                    draft.start = Some(PlanStart::Once { day, minute });
                }
            }
            DraftStep::Sun(sets) => {
                let (days, after) = match draft.start {
                    Some(PlanStart::At { days, .. }) => (days, 0),
                    Some(PlanStart::Sun { days, after, .. }) => (days, after),
                    _ => (EVERY_DAY, 0),
                };
                if has_sun {
                    draft.start = Some(PlanStart::Sun { sets, after, days });
                }
            }
            DraftStep::Clock => {
                if let Some(PlanStart::Sun { days, .. }) = draft.start {
                    let minute = by_sun.map_or(MORNING, |(minute, _)| minute);
                    draft.start = Some(PlanStart::At { minute, days });
                }
            }
            DraftStep::Long(seconds) => {
                draft.does = PlanDoes::OnFor(seconds);
                next = draft.go_on(Part::For);
            }
            DraftStep::AnyTime => {
                draft.between = None;
                next = draft.go_on(Part::Between);
            }
            DraftStep::Done => {
                draft.agree();
                let part = draft.open;
                next = part.and_then(|part| draft.go_on(part));
            }
            DraftStep::Dial(_) => next = Some(step(did)),
            DraftStep::Search | DraftStep::Words => next = Some(step(did)),
            DraftStep::Save | DraftStep::Cancel => {}
        }
        // Whoever opens it wants to say from when to when.
        if did == DraftStep::Open(Part::Between) {
            draft.suggest_between(EVENING);
        }
        let part = draft.open;
        // There is nothing else to do there.
        let begins_words = part == Some(Part::Words) && did != DraftStep::Words;
        if begins_words {
            next = Some(step(DraftStep::Words));
        }
        self.net.changed();
        // A person who writes needs the focus, whatever they used before.
        let writes = begins_words
            || matches!(
                did,
                DraftStep::Dial(_) | DraftStep::Search | DraftStep::Words
            );
        if writes || has_focus && next.is_some() {
            return self.go(next);
        }
        let changes_part = matches!(
            did,
            DraftStep::Contact(_)
                | DraftStep::Value(_)
                | DraftStep::Output(_)
                | DraftStep::Group(_)
                | DraftStep::You
        );
        if has_focus && (changes_part || matches!(did, DraftStep::Does(_))) {
            self.go(Some(match part {
                Some(part) => step(DraftStep::Open(part)),
                None => step(DraftStep::Save),
            }));
        }
    }

    /// Why the draft cannot be saved now, if there is a reason to tell.
    pub(super) fn why_not_draft(&self, draft: &Draft) -> Option<&'static str> {
        if !self.may_change_nets() {
            return Some(words::NOT_NOW);
        }
        if draft.number().is_none() && self.nets.is_full() {
            return Some(words::FULL);
        }
        if !draft.has_number() {
            return Some(match draft.open {
                Some(Part::For) => words::TOO_LONG,
                _ => words::NO_NUMBER,
            });
        }
        let Some(plan) = draft.plan() else {
            return Some(words::NOT_WHOLE);
        };
        let is_over = |now| match plan.start {
            PlanStart::Once { day, minute } => (day, minute) <= now,
            _ => false,
        };
        if matches!(plan.start, PlanStart::Sun { .. }) && !self.has_sun() {
            return Some(words::NO_PLACE);
        }
        match plan.check() {
            Ok(()) if self.day_and_minute().is_some_and(is_over) => Some(words::IS_OVER),
            Ok(()) => None,
            Err(Senseless::NoDay) => Some(words::NO_DAY),
            Err(Senseless::Words) => Some(words::NO_WORDS),
            Err(Senseless::Between) => Some(words::SAME_TIME),
            Err(_) => Some(words::SENSELESS),
        }
    }

    fn save_draft(&mut self) {
        let Some(draft) = self.draft() else {
            return;
        };
        let is_saving = self.nets.is_saving(About::Draft);
        if is_saving || self.why_not_draft(draft).is_some() {
            return;
        }
        let (Some(plan), number) = (draft.plan(), draft.number()) else {
            return;
        };
        let is_same = draft
            .before
            .as_ref()
            .is_some_and(|(_, before)| *before == plan);
        if is_same && !draft.is_new_elsewhere {
            return self.end_draft(number);
        }
        let id = self.next_id();
        let sent = plan.clone();
        let request = self
            .nets
            .save_plan(id, About::Draft, number, plan, self.now);
        self.effects.push(request);
        let has_keyboard = self.focus.is_some();
        if let Some(draft) = &mut self.net.draft {
            // The person sees the times and saves them.
            draft.agree();
            draft.show(None);
            draft.was_left = false;
            (draft.sent, draft.has_keyboard) = (Some(sent), has_keyboard);
        }
    }

    fn cancel_draft(&mut self) {
        if !self.nets.is_saving(About::Draft) {
            let number = self.net.draft.as_ref().and_then(Draft::number);
            self.end_draft(number);
        }
    }

    /// Back to the net, with the automation selected that was changed.
    fn end_draft(&mut self, number: Option<u32>) {
        let Some(draft) = self.net.draft.take() else {
            return;
        };
        self.nets.forget_failure(About::Draft);
        let has_keyboard = draft.has_keyboard || self.focus.is_some();
        self.net.changed();
        if let Some(number) = number {
            self.select_plan(number);
        }
        if has_keyboard {
            let next = if number.is_some() {
                Step::Change
            } else {
                Step::New
            };
            self.go(Some(Action::Net(next)));
        }
    }

    /// Nothing is lost if the person has done nothing with it.
    pub(super) fn forget_untouched_draft(&mut self) {
        let is_saving = self.nets.is_saving(About::Draft);
        let draft = self.net.draft.as_ref();
        if draft.is_some_and(|draft| draft.is_untouched() && !is_saving) {
            self.net.draft = None;
            self.net.changed();
        }
    }

    /// The answer of the cell.
    pub(crate) fn draft_answered(&mut self, is_saved: bool) {
        let Some(draft) = &mut self.net.draft else {
            return;
        };
        if is_saved {
            let sent = draft.sent.take();
            let same = |net: u32| {
                let mut all = self.nets.plans_of(net);
                let known = all.find(|known| Some(&known.plan) == sent.as_ref());
                known.map(|known| known.number)
            };
            let number = draft.number().or_else(|| same(draft.net));
            return self.end_draft(number);
        }
        if take(&mut draft.has_keyboard) && self.focus.is_none() {
            self.go(Some(step(DraftStep::Save)));
        }
    }

    /// Before the news about a plan are taken: whether they say something about the draft.
    pub(crate) fn follow_plan(&mut self, known: &KnownPlan) {
        let is_saving = self.nets.is_saving(About::Draft);
        let is_new = self.nets.plan(known.number).is_none();
        let Some(draft) = &mut self.net.draft else {
            return;
        };
        let is_it = match draft.number() {
            Some(number) => number == known.number,
            None => is_new && draft.sent.is_some(),
        };
        if !is_it {
            return;
        }
        if draft.sent.as_ref() == Some(&known.plan) {
            // While it is saved, the answer comes next. Otherwise it was lost.
            if !is_saving && draft.plan().as_ref() == Some(&known.plan) {
                self.end_draft(Some(known.number));
            }
            return;
        }
        let Some((_, before)) = &draft.before else {
            return;
        };
        if *before == known.plan {
            return;
        }
        if draft.is_untouched() {
            draft.take(&known.plan);
        } else {
            draft.is_new_elsewhere = true;
        }
        draft.before = Some((known.number, known.plan.clone()));
    }

    /// Somebody removed the plan. What the person wants can still be saved.
    pub(crate) fn follow_gone_plan(&mut self, number: u32) {
        let gone = Source::Plan(number);
        self.net.source.take_if(|source| *source == gone);
        let draft = self.net.draft.as_mut();
        if let Some(draft) = draft.filter(|draft| draft.number() == Some(number)) {
            draft.before = None;
            (draft.is_gone, draft.is_new_elsewhere) = (true, false);
        }
    }

    /// Its net is gone, so it moves to the one that is shown now.
    pub(crate) fn follow_gone_net(&mut self, number: u32) {
        let open = self.nets.open().map(|(number, _)| number);
        if let (Some(draft), Some(open)) = (&mut self.net.draft, open)
            && draft.net == number
        {
            draft.net = open;
        }
    }

    /// The path of the draft or of a plan is selected.
    pub(super) fn select_plan(&mut self, number: u32) {
        self.net.source = Some(Source::Plan(number));
        self.net.selected = None;
        self.show_source();
    }
}
