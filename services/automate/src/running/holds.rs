//! Plans that last as long as their start does.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{ControlProblem, ThingId};

use super::{AGAIN, OLD, REST, Running, World, jobs::Kind, starts::Known};

/// Only for `PlanDoes::While`.
#[derive(Default)]
pub(super) struct Hold {
    /// What the outputs were switched to last. `None` before anything was known.
    pub(super) applied: Option<bool>,
    /// Outputs that it has switched on. `false` once somebody else has switched them, or if
    /// it did not work.
    pub(super) held: BTreeMap<ThingId, bool>,
    /// When to try again.
    pub(super) again: BTreeMap<ThingId, Duration>,
    /// A person wanted to see it, so it goes on until its start is over, also if the plan is
    /// stopped or if it is not its time.
    pub(super) is_tried: bool,
    pub(super) unknown_since: Option<Duration>,
}

impl Running {
    /// Switches a plan that lasts as long as its start does. Returns when to look again.
    pub(super) fn look_at_hold(
        &mut self,
        number: u32,
        now: Duration,
        world: &impl World,
    ) -> Option<Duration> {
        let is_time = self.is_its_time(number, now);
        let known = self.known(number, now);
        let one = self.plans.get_mut(&number)?;
        let is_time = match world.has_start(&one.plan) {
            true => is_time,
            false => Some(false),
        };
        let hold = &mut one.hold;
        let is_on = hold.applied == Some(true);
        if !one.plan.runs && !hold.is_tried && !is_on {
            // Once it goes on, it begins anew.
            hold.applied = None;
            return None;
        }
        let since = match known {
            Known::Is(_) => None,
            Known::NotSince(at) => Some(at),
            Known::Never => Some(*hold.unknown_since.get_or_insert(now)),
        };
        if since.is_none() {
            hold.unknown_since = None;
        }
        let is_so = match (known, since) {
            (Known::Is(is_so), _) => Some(is_so),
            // Nobody would switch it off if its start never came back.
            (_, Some(at)) if is_on && now >= at + OLD => Some(false),
            _ => None,
        };
        if hold.is_tried && !is_on && is_so != Some(true) {
            // It was over before anything came of it.
            hold.is_tried = false;
            return None;
        }
        let wanted = if hold.is_tried {
            is_so
        } else if !one.plan.runs {
            Some(false)
        } else {
            match is_time {
                Some(true) => is_so,
                // At other times, it has no say.
                Some(false) if is_on => Some(false),
                Some(false) => {
                    hold.applied = Some(false);
                    return None;
                }
                // Nobody knows the time any more, but it still ends with its start.
                None => is_so.filter(|is_so| is_on && !is_so),
            }
        };
        let Some(wanted) = wanted.filter(|wanted| hold.applied != Some(*wanted)) else {
            // It can get old without another word.
            return since.filter(|_| is_on).map(|at| at + OLD);
        };
        if one.is_resting(now) {
            return one.switched_at.map(|at| at + REST);
        }
        let is_first = one.hold.applied.is_none();
        if wanted {
            self.hold_on(number, is_first, now, world);
        } else {
            self.hold_off(number, is_first, now, world);
        }
        None
    }

    /// With `is_first`, only what is not that way already is switched.
    pub(super) fn hold_on(
        &mut self,
        number: u32,
        is_first: bool,
        now: Duration,
        world: &impl World,
    ) {
        let Some(one) = self.plans.get_mut(&number) else {
            return;
        };
        one.hold.applied = Some(true);
        // What is not in the group any more still goes off with the others.
        one.hold.held.retain(|_, is_on| *is_on);
        one.hold.again.clear();
        let outputs = world.outputs(&one.plan);
        let is_on = |thing: &ThingId| {
            let output = world.output(thing);
            output.is_some_and(|output| output.is_on == Some(true) && output.is_harmless)
        };
        self.has_news = true;
        let (on, off): (Vec<ThingId>, Vec<ThingId>) =
            (outputs.into_iter()).partition(|thing| is_first && is_on(thing));
        let has_all = !on.is_empty() && off.is_empty();
        for thing in on {
            self.lasting.forget_of(&thing, number);
            self.keep(number, thing, now);
        }
        if has_all {
            return;
        }
        if let Some(one) = self.plans.get_mut(&number) {
            one.switched_at = Some(now);
        }
        let run = self.begin(number, now);
        let mut count = 0;
        for thing in off {
            if self.may_switch(number, &thing, world) {
                self.keep(number, thing.clone(), now);
                self.order(number, Kind::Start(run), thing, true, now);
                count += 1;
            } else if let Some(one) = self.plans.get_mut(&number) {
                one.hold.again.insert(thing, now + AGAIN);
            }
        }
        self.note_switch(number, true, count);
    }

    /// What it has switched on before keeps an end, in case the new order does not work.
    fn keep(&mut self, number: u32, thing: ThingId, now: Duration) {
        if let Some(one) = self.plans.get_mut(&number)
            && one.hold.held.insert(thing.clone(), true) == Some(true)
        {
            self.lasting.end(&thing, number, OLD, now);
        }
    }

    pub(super) fn hold_off(
        &mut self,
        number: u32,
        is_first: bool,
        now: Duration,
        world: &impl World,
    ) {
        let Some(one) = self.plans.get_mut(&number) else {
            return;
        };
        let hold = core::mem::take(&mut one.hold);
        one.hold.applied = Some(false);
        let is_off = |thing: &ThingId| {
            let output = world.output(thing);
            output.is_none_or(|output| output.is_on != Some(true))
        };
        self.has_news = true;
        // The group can have others now than when they were switched on.
        let held = hold.held.into_iter().filter(|(_, is_on)| *is_on);
        let mut things: BTreeSet<ThingId> = held.map(|(thing, _)| thing).collect();
        let outputs = world.outputs(&one.plan).into_iter();
        things.extend(outputs.filter(|thing| !is_first || !is_off(thing)));
        if !things.is_empty() {
            one.switched_at = Some(now);
        }
        for thing in things {
            self.lasting.end(&thing, number, OLD, now);
        }
        // What was on before a restart.
        self.lasting.end_all_of(number, now);
    }

    pub(super) fn end_hold(&mut self, number: u32, hold: &Hold, now: Duration) {
        for (thing, _) in hold.held.iter().filter(|(_, is_on)| **is_on) {
            self.lasting.end(thing, number, OLD, now);
            self.has_news = true;
        }
    }

    /// Outputs of a plan that should be on, and could not be switched.
    pub(super) fn try_again(
        &mut self,
        number: u32,
        now: Duration,
        world: &impl World,
    ) -> Option<Duration> {
        let one = self.plans.get_mut(&number)?;
        let due = one.hold.again.iter().filter(|(_, at)| now >= **at);
        let due: Vec<ThingId> = due.map(|(thing, _)| thing.clone()).collect();
        // Some can have left the net or the group since then.
        let outputs = match due.is_empty() {
            true => Vec::new(),
            false => world.outputs(&one.plan),
        };
        for thing in due {
            let may_switch = outputs.contains(&thing) && self.may_switch(number, &thing, world);
            let hold = &mut self.plans.get_mut(&number)?.hold;
            if may_switch {
                hold.again.remove(&thing);
                self.keep(number, thing.clone(), now);
                self.has_news = true;
                self.order(number, Kind::Again, thing, true, now);
            } else {
                hold.again.insert(thing, now + AGAIN);
            }
        }
        let again = &self.plans.get(&number)?.hold.again;
        again.values().min().copied()
    }

    pub(super) fn held(
        &mut self,
        plan: u32,
        thing: &ThingId,
        problem: Option<ControlProblem>,
        now: Duration,
    ) {
        let Some(problem) = problem else {
            return;
        };
        // A newer order for the same is open, and only that one says how it is.
        let mut jobs = self.jobs.values();
        if jobs.any(|job| job.plan == plan && job.on && job.thing == *thing) {
            return;
        }
        if let Some(one) = self.plans.get_mut(&plan)
            && let Some(is_on) = one.hold.held.get_mut(thing).filter(|is_on| **is_on)
        {
            // It can still have arrived, so it has to go off later.
            *is_on = problem == ControlProblem::Unconfirmed;
            one.hold.again.insert(thing.clone(), now + AGAIN);
        }
    }
}
