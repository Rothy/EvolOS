//! Carries out the plans: knows when each one starts, what it switches, and what has to go
//! off again. It talks to nobody, so everything in it can be tried with invented times.

mod holds;
mod jobs;
mod starts;

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{ControlProblem, LONGEST, LastRun, Plan, PlanDoes, PlanStart, ThingId};
use evolos_zones::Zone;

use crate::{
    Note,
    lasting::Lastings,
    planned::{Still, Stills},
    purpose::MINUTE,
    times::{self, Place},
};
use holds::Hold;
use jobs::{Job, Kind};
use starts::{Contact, Known, Value};

pub use starts::margin;

/// A value or a contact that nobody could measure for so long says nothing about now. In a
/// large home, a value comes only every four to five minutes, so one may be missing.
pub const OLD: Duration = Duration::from_secs(10 * MINUTE as u64);
/// What did not work is tried again after this time, if it still has to be.
const AGAIN: Duration = Duration::from_secs(60);
/// A plan starts only once in this time, so nothing can flicker.
const REST: Duration = Duration::from_secs(2);
/// Minutes that are still looked at if nobody did before.
const MOST_MINUTES: i64 = 10;
/// Days on which a plan has started, in case somebody sets the clock back.
const MOST_DAYS: usize = 4;
/// Minutes. If the clock goes back by more, those days are still to come.
const MOST_BACK: i64 = 12 * 60;
/// Lines for the log that wait.
const MOST_NOTES: usize = 32;

/// What there is outside of the plans.
pub trait World {
    /// All outputs that the plan acts on and that are in its net now.
    fn outputs(&self, plan: &Plan) -> Vec<ThingId>;
    /// Whether its start is in its net. A time always is.
    fn has_start(&self, plan: &Plan) -> bool;
    /// `None` if there is no such output.
    fn output(&self, id: &ThingId) -> Option<Output>;
}

#[derive(Clone, Copy, Debug)]
pub struct Output {
    /// As far as anybody knows.
    pub is_on: Option<bool>,
    /// A person said that it cannot do harm.
    pub is_harmless: bool,
}

struct One {
    plan: Plan,
    /// Since when it can start.
    since: Duration,
    /// When it switched something last.
    switched_at: Option<Duration>,
    run: Option<Run>,
    /// The last days on which its time came. They are not saved: in autumn, one hour comes
    /// twice, and after a restart between the two, a plan starts in the second one too.
    days: VecDeque<i64>,
    /// The value is beyond the limit, and was not back by the margin since then.
    is_beyond: Option<bool>,
    hold: Hold,
    /// It has already started before a restart, because something was still on then.
    has_begun: bool,
}

/// What became of the last start.
struct Run {
    number: u32,
    at: Duration,
    /// Answers that are missing.
    open: usize,
    problem: Option<ControlProblem>,
    /// Something could not be switched off again until now.
    late: Option<ControlProblem>,
}

#[derive(Default)]
pub struct Running {
    plans: BTreeMap<u32, One>,
    contacts: BTreeMap<ThingId, Contact>,
    values: BTreeMap<ThingId, Value>,
    lasting: Lastings,
    jobs: BTreeMap<u32, Job>,
    /// Jobs that have not left yet, at most one for each output.
    waiting: VecDeque<u32>,
    last_number: u32,
    /// Plans with a contact or a value that just got that way.
    begun: BTreeSet<u32>,
    /// Their devices carry them out, so nothing starts them here.
    elsewhere: BTreeSet<u32>,
    started: Option<u64>,
    zone: Option<&'static Zone>,
    /// The last minute that plans were started for.
    looked_at: Option<i64>,
    /// The next one with something to do, as seen from that minute.
    next_minute: Option<(i64, Option<i64>)>,
    deadline: Option<Duration>,
    notes: VecDeque<Note>,
    /// What is still on is something else than before.
    has_news: bool,
}

impl One {
    fn new(plan: Plan, now: Duration) -> One {
        One {
            plan,
            since: now,
            switched_at: None,
            run: None,
            days: VecDeque::new(),
            is_beyond: None,
            hold: Hold::default(),
            has_begun: false,
        }
    }

    fn is_resting(&self, now: Duration) -> bool {
        self.switched_at.is_some_and(|at| now < at + REST)
    }
}

/// What a person said.
impl Running {
    /// These plans count now. What the others have switched on goes off.
    pub fn follow<'a>(&mut self, plans: impl Iterator<Item = (u32, &'a Plan)>, now: Duration) {
        self.next_minute = None;
        let mut old = core::mem::take(&mut self.plans);
        for (number, plan) in plans {
            let mut one = One::new(plan.clone(), now);
            if let Some(mut before) = old.remove(&number) {
                let is_same = Plan {
                    runs: plan.runs,
                    ..before.plan.clone()
                } == *plan;
                if !is_same || !plan.runs {
                    self.drop_waiting(number, now);
                }
                if is_same {
                    if !before.plan.runs {
                        before.hold.begin_anew();
                    }
                    let since = match before.plan.runs {
                        true => before.since,
                        false => now,
                    };
                    one = One {
                        plan: plan.clone(),
                        since,
                        ..before
                    };
                } else {
                    self.begun.remove(&number);
                    if before.plan.start == plan.start {
                        one.days = before.days;
                    }
                    one.switched_at = before.switched_at;
                    self.end_hold(number, &before.hold, now);
                    one.run = before.run;
                }
            }
            if one.is_beyond.is_none()
                && let PlanStart::Value { sensor, .. } = &plan.start
                && let Some(value) = self.values.get(sensor)
                && now < value.at + OLD
            {
                one.compare(value.thousandths);
            }
            one.has_begun |= self.lasting.has(number);
            self.plans.insert(number, one);
        }
        for (number, one) in old {
            self.begun.remove(&number);
            self.drop_waiting(number, now);
            self.end_hold(number, &one.hold, now);
        }
    }

    /// Somebody else has switched it, and wanted that at this time. It stays that way until
    /// the next start or change.
    pub fn switched_elsewhere(&mut self, thing: &ThingId, at: Duration) {
        self.give_way(thing, at);
        self.let_go(thing, at);
    }

    /// What was started before that has nothing to end there any more.
    fn let_go(&mut self, thing: &ThingId, at: Duration) {
        self.has_news |= self.lasting.forget_older(thing, at);
        let older = |one: &&mut One| one.switched_at.is_none_or(|switched| switched < at);
        for one in self.plans.values_mut().filter(older) {
            if let Some(is_on) = one.hold.held.get_mut(thing) {
                self.has_news |= core::mem::take(is_on);
            }
            one.hold.again.remove(thing);
        }
    }

    /// Does it now. Of a plan that lasts as long as its start does, there is nothing to see
    /// unless that is so now.
    pub fn attempt(&mut self, number: u32, can_run: bool, now: Duration, world: &impl World) {
        let Some(one) = self.plans.get_mut(&number) else {
            return;
        };
        if one.is_resting(now) {
            return;
        }
        if !can_run {
            one.run = Some(Run {
                number: 0,
                at: now,
                open: 0,
                problem: Some(ControlProblem::Unreachable),
                late: None,
            });
            return;
        }
        if one.plan.does != PlanDoes::While {
            self.start(number, now, world);
        } else if matches!(self.known(number, now), Known::Is(true)) {
            let one = self.plans.get_mut(&number);
            let Some(one) = one.filter(|one| world.has_start(&one.plan)) else {
                return;
            };
            if one.hold.applied == Some(true) {
                self.hold_on(number, false, now, world);
            } else {
                one.hold.is_tried = true;
            }
        }
    }

    /// These plans are carried out by their devices from now on, and all others here.
    pub fn leave_to_devices(&mut self, plans: BTreeSet<u32>) {
        for number in self.elsewhere.symmetric_difference(&plans) {
            if let Some(one) = self.plans.get_mut(number) {
                one.hold.begin_anew();
            }
        }
        self.elsewhere = plans;
    }

    pub fn set_zone(&mut self, zone: Option<&'static Zone>) {
        self.change_place(|running| running.zone = zone);
    }

    /// The clock learned when the steady one began.
    pub fn set_clock(&mut self, started: u64) {
        self.change_place(|running| running.started = Some(started));
        self.lasting.set_clock(started);
    }

    /// The first clock can be wrong by days, and a person can go around the world.
    fn change_place(&mut self, change: impl FnOnce(&mut Running)) {
        let began = |running: &Running| {
            let place = running.place()?;
            Some(place.local(place.minute(Duration::ZERO)))
        };
        let before = began(self);
        change(self);
        self.next_minute = None;
        let both = before.zip(began(self));
        if both.is_some_and(|(before, after)| after + MOST_BACK < before) {
            self.plans.values_mut().for_each(|one| one.days.clear());
        }
    }
}

/// What device management says.
impl Running {
    /// Everything comes again, and the first state of each start is only learned.
    pub fn disconnected(&mut self, now: Duration) {
        self.contacts.clear();
        self.values.clear();
        self.begun.clear();
        for one in self.plans.values_mut() {
            (one.is_beyond, one.hold.unknown_since) = (None, None);
        }
        for job in core::mem::take(&mut self.waiting) {
            self.result(job, Err(ControlProblem::Unreachable), now);
        }
    }

    /// Another EvolOS carries the plans out now, and knows what is still on.
    pub fn end_role(&mut self, now: Duration) {
        for one in self.plans.values_mut() {
            *one = One::new(one.plan.clone(), now);
        }
        self.lasting = Lastings::default();
        self.jobs.clear();
        self.waiting.clear();
        self.begun.clear();
        self.looked_at = None;
        self.deadline = None;
    }
}

/// What stays after a restart.
impl Running {
    pub fn still(&self) -> Stills {
        let mut still = self.lasting.still(self.started);
        for (number, one) in &self.plans {
            let held = one.hold.held.iter().filter(|(_, is_on)| **is_on);
            for (thing, _) in held {
                // After a restart, its start has so long to say that it goes on.
                still.entry(thing.clone()).or_insert(Still {
                    plan: *number,
                    ends: 0,
                    lasts: OLD.as_secs() as u32,
                });
            }
        }
        still
    }

    /// These are still on as well.
    pub fn remember(&mut self, still: Stills, now: Duration) {
        let is_held = |thing: &ThingId| {
            let mut plans = self.plans.values();
            plans.any(|one| one.hold.held.get(thing) == Some(&true))
        };
        let new = still.into_iter().filter(|(thing, _)| !is_held(thing));
        self.lasting.remember(new.collect(), self.started, now);
        for (number, one) in &mut self.plans {
            one.has_begun |= self.lasting.has(*number);
        }
    }

    /// Whether [`Running::still`] says something new since the last time.
    pub fn take_news(&mut self) -> bool {
        core::mem::take(&mut self.has_news)
    }
}

/// When something happens.
impl Running {
    /// Does what is due. `can_run` is false while nobody knows which plans count, or while
    /// another EvolOS carries them out.
    pub fn look(&mut self, can_run: bool, now: Duration, world: &impl World) {
        self.deadline = None;
        if !can_run {
            self.begun.clear();
            return;
        }
        self.drop_what_left(now, world);
        self.look_at_minutes(now, world);
        for number in core::mem::take(&mut self.begun) {
            let Some(one) = self.plans.get(&number) else {
                continue;
            };
            let is_here = !self.elsewhere.contains(&number);
            let can_start = is_here && one.plan.runs && world.has_start(&one.plan);
            let is_moment = can_start && one.plan.does != PlanDoes::While;
            if is_moment && self.is_its_time(number, now) == Some(true) {
                self.start(number, now, world);
            }
        }
        let holds = |one: &One| one.plan.does == PlanDoes::While;
        let is_here = |number: &u32| !self.elsewhere.contains(number);
        let holding = self.plans.iter();
        let holding = holding.filter(|(number, one)| holds(one) && is_here(number));
        let holding: Vec<u32> = holding.map(|(number, _)| *number).collect();
        let mut times = Vec::new();
        for number in holding {
            times.extend(self.look_at_hold(number, now, world));
            times.extend(self.try_again(number, now, world));
        }
        self.end_what_is_over(now, world);
        times.extend(self.lasting.deadline());
        times.extend(self.values_get_old(now));
        times.extend(self.next_minute());
        self.deadline = times.into_iter().min();
    }

    /// When [`Running::look`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let has_notes = !self.notes.is_empty();
        has_notes.then_some(Duration::ZERO).or(self.deadline)
    }

    fn place(&self) -> Option<Place> {
        let (started, zone) = (self.started?, self.zone?);
        Some(Place { started, zone })
    }

    pub fn has_time(&self) -> bool {
        self.place().is_some()
    }

    /// Whether anybody knows when the sun rises and sets. UTC is no place on earth.
    pub fn has_sun(&self) -> bool {
        self.place().is_some_and(|place| place.zone.has_sun())
    }

    /// Whether a plan may start now. `None` if nobody knows how late it is.
    fn is_its_time(&self, number: u32, now: Duration) -> Option<bool> {
        match self.plans.get(&number)?.plan.between {
            None => Some(true),
            Some(range) => self.place().map(|place| place.is_between(now, range)),
        }
    }

    /// Each minute since the last look, but not those from before a long sleep. The minute
    /// of the first look is only learned, because its plans can have started before a
    /// restart.
    fn look_at_minutes(&mut self, now: Duration, world: &impl World) {
        let Some(place) = self.place() else {
            return;
        };
        let minute = place.minute(now);
        let Some(last) = self.looked_at.replace(minute) else {
            return;
        };
        for minute in (last + 1).max(minute - MOST_MINUTES + 1)..=minute {
            let begins = place.begins(minute);
            for local in place.reached(minute) {
                let (day, time) = (times::day(local), times::time(local));
                let is_due = |start: &PlanStart| match *start {
                    PlanStart::At { minute, days } => minute == time && times::is_on(day, days),
                    PlanStart::Once { day: only, minute } => {
                        minute == time && i64::from(only) == day
                    }
                    _ => false,
                };
                let due = |start: &PlanStart| is_due(start).then_some(day);
                self.start_due(due, begins, now, world);
            }
            // The sun does not care for the clock.
            let due = |start: &PlanStart| match *start {
                PlanStart::Sun { sets, after, days } => {
                    let day = place.day_by_sun(minute, sets, after);
                    day.filter(|day| times::is_on(*day, days))
                }
                _ => None,
            };
            self.start_due(due, begins, now, world);
        }
    }

    /// `day_of` says for which day a start comes in the minute that begins then.
    fn start_due(
        &mut self,
        day_of: impl Fn(&PlanStart) -> Option<i64>,
        begins: Duration,
        now: Duration,
        world: &impl World,
    ) {
        let mut due = Vec::new();
        for (number, one) in &mut self.plans {
            let Some(day) = day_of(&one.plan.start) else {
                continue;
            };
            // Nobody wants what was over when they said it.
            let counts = one.plan.runs && begins > one.since;
            if counts && !one.days.contains(&day) {
                one.days.push_back(day);
                if one.days.len() > MOST_DAYS {
                    one.days.pop_front();
                }
                due.push(*number);
            }
        }
        if !due.is_empty() {
            self.next_minute = None;
        }
        for number in due {
            self.start(number, now, world);
        }
    }

    fn next_minute(&mut self) -> Option<Duration> {
        let (place, looked_at) = (self.place()?, self.looked_at?);
        let next = match self.next_minute {
            Some((at, next)) if at == looked_at => next,
            _ => {
                let plans = self.plans.values().filter(|one| one.plan.runs);
                let next = plans.filter_map(|one| match (&one.plan.start, one.plan.between) {
                    (PlanStart::At { minute, days }, _) => {
                        let is_done = |day| one.days.contains(&day);
                        place.next(looked_at, *minute, *days, is_done)
                    }
                    (&PlanStart::Sun { sets, after, days }, _) => {
                        let is_done = |day| one.days.contains(&day);
                        place.next_by_sun(looked_at, (sets, after, days), is_done)
                    }
                    (PlanStart::Once { day, minute }, _) => {
                        let next = place.once(*day, *minute);
                        next.filter(|minute| *minute > looked_at)
                    }
                    (_, Some(range)) if one.plan.does == PlanDoes::While => {
                        place.next_edge(looked_at, range)
                    }
                    _ => None,
                });
                next.min()
            }
        };
        self.next_minute = Some((looked_at, next));
        next.map(|minute| place.begins(minute))
    }
}

/// What it switches.
impl Running {
    /// Everything but [`PlanDoes::While`]. [`PlanDoes::Turns`] goes by what is known now, so
    /// if it starts again before a slow lamp has answered, it switches on once more.
    fn start(&mut self, number: u32, now: Duration, world: &impl World) {
        let Some(one) = self.plans.get_mut(&number) else {
            return;
        };
        if one.is_resting(now) {
            return;
        }
        one.switched_at = Some(now);
        let does = one.plan.does;
        if does == PlanDoes::Tells {
            // The chat sees in the last run that there is something to tell.
            self.begin(number, now);
            self.note(Note::PlanTells(number));
            return;
        }
        let outputs = world.outputs(&one.plan);
        let is_on = |thing: &ThingId| {
            let output = world.output(thing);
            output.is_some_and(|output| output.is_on == Some(true))
        };
        let on = match does {
            PlanDoes::TurnsOn | PlanDoes::OnFor(_) | PlanDoes::While => true,
            PlanDoes::TurnsOff => false,
            PlanDoes::Turns => !outputs.iter().any(is_on),
            PlanDoes::Tells => return,
        };
        let run = self.begin(number, now);
        let mut count = 0;
        for thing in outputs {
            if !self.may_switch(number, &thing, world) {
                continue;
            }
            match does {
                PlanDoes::OnFor(seconds) => {
                    self.lasting.begin(&thing, number, run, seconds, now);
                }
                // What stays on needs no end any more. What goes off keeps it until that
                // has worked.
                _ if on => self.lasting.forget(&thing),
                _ => {}
            }
            if !on {
                let plans = self.plans.values_mut();
                plans.for_each(|one| _ = one.hold.again.remove(&thing));
            }
            self.order(number, Kind::Start(run), thing, on, now);
            count += 1;
        }
        self.has_news = true;
        self.note_switch(number, on, count);
    }

    fn begin(&mut self, number: u32, now: Duration) -> u32 {
        let run = self.next_number();
        if let Some(one) = self.plans.get_mut(&number) {
            one.run = Some(Run {
                number: run,
                at: now,
                open: 0,
                problem: None,
                late: None,
            });
        }
        run
    }

    /// If not, the last run of the plan says so.
    fn may_switch(&mut self, number: u32, thing: &ThingId, world: &impl World) -> bool {
        let problem = match world.output(thing) {
            Some(output) if output.is_harmless => return true,
            Some(_) => ControlProblem::NotAllowed,
            None => ControlProblem::Unknown,
        };
        let one = self.plans.get_mut(&number);
        if let Some(run) = one.and_then(|one| one.run.as_mut()) {
            run.problem.get_or_insert(problem);
        }
        false
    }

    fn note_switch(&mut self, number: u32, on: bool, count: usize) {
        if count > 0 {
            self.note(Note::PlanSwitches(number, on, count));
            return;
        }
        let one = self.plans.get_mut(&number);
        if let Some(run) = one.and_then(|one| one.run.as_mut()) {
            run.problem.get_or_insert(ControlProblem::Unknown);
        }
        self.note(Note::PlanCannot(number));
    }

    fn note(&mut self, note: Note) {
        if self.notes.len() < MOST_NOTES {
            self.notes.push_back(note);
        }
    }

    pub fn next_note(&mut self) -> Option<Note> {
        self.notes.pop_front()
    }

    fn end_what_is_over(&mut self, now: Duration, world: &impl World) {
        let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
        for (thing, number, is_retry) in self.lasting.over(now) {
            let mut plans = self.plans.values();
            let is_held = plans.any(|one| one.hold.held.get(&thing) == Some(&true));
            let mut jobs = self.jobs.values();
            if is_held && jobs.any(|job| job.on && job.thing == thing) {
                // If that does not work, nobody else would switch it off.
                self.lasting.postpone(&thing, now + AGAIN);
                continue;
            }
            if is_held || !self.may_switch_off(number, &thing, world) {
                self.lasting.forget(&thing);
                self.has_news = true;
                continue;
            }
            let job = self.order(number, Kind::End, thing.clone(), false, now);
            self.lasting.set_job(&thing, job);
            if !is_retry {
                *counts.entry(number).or_default() += 1;
            }
        }
        for (number, count) in counts {
            self.note(Note::PlanSwitches(number, false, count));
        }
    }

    /// If a person said meanwhile that it can do harm, or it is gone, only they can do it.
    fn may_switch_off(&mut self, number: u32, thing: &ThingId, world: &impl World) -> bool {
        let problem = match world.output(thing) {
            Some(output) if output.is_harmless => return true,
            Some(_) => ControlProblem::NotAllowed,
            None => ControlProblem::Unknown,
        };
        let one = self.plans.get_mut(&number);
        if let Some(run) = one.and_then(|one| one.run.as_mut()) {
            run.late = Some(problem);
        }
        false
    }
}

/// How it goes.
impl Running {
    /// It has switched something on that it will switch off again.
    pub fn is_running(&self, number: u32) -> bool {
        let hold = self.plans.get(&number).map(|one| &one.hold);
        let is_held = hold.is_some_and(|hold| hold.held.values().any(|is_on| *is_on));
        is_held || self.lasting.has(number)
    }

    /// When the single time of a plan was, if it is over.
    fn was_at(&self, one: &One) -> Option<Duration> {
        let PlanStart::Once { day, minute } = one.plan.start else {
            return None;
        };
        let place = self.place()?;
        let minute = place.once(day, minute)?;
        (self.looked_at? >= minute).then(|| place.begins(minute))
    }

    /// Its single time is over, and it did not start. A try before that says nothing.
    pub fn is_missed(&self, number: u32) -> bool {
        self.plans.get(&number).is_some_and(|one| {
            let has_run = |at| one.run.as_ref().is_some_and(|run| run.at >= at);
            let was_at = self.was_at(one);
            was_at.is_some_and(|at| !one.has_begun && !has_run(at))
        })
    }

    /// Plans for a single time that have worked, so nobody needs them any more. One that
    /// tells something waits until the person has seen it, and they remove it.
    pub fn finished(&self) -> Vec<u32> {
        let is_finished = |(number, one): &(&u32, &One)| {
            let tells = one.plan.does == PlanDoes::Tells;
            self.was_at(one).filter(|_| !tells).is_some_and(|at| {
                let has_worked = match &one.run {
                    Some(run) if run.at >= at => {
                        run.open == 0 && run.problem.or(run.late).is_none()
                    }
                    _ => one.has_begun,
                };
                has_worked && !self.is_running(**number)
            })
        };
        let finished = self.plans.iter().filter(is_finished);
        finished.map(|(number, _)| *number).collect()
    }

    pub fn last(&self, number: u32) -> Option<LastRun> {
        let run = self.plans.get(&number)?.run.as_ref()?;
        let problem = run.problem.or(run.late);
        Some(LastRun {
            at: run.at,
            result: (run.open == 0).then_some(problem.map_or(Ok(()), Err)),
        })
    }
}

const _: () = assert!(OLD.as_secs() <= LONGEST as u64);
