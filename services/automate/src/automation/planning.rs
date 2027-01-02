//! The nets and plans in Automation: what a person says about them, and what the plans
//! switch.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    AutomationRequest, ControlProblem, ControlRequest, DeviceSensor, DevicesState, Harm, Plan,
    PlanState, ThingId, ThingKind,
};

use super::Automation;
use crate::{
    Note,
    answers::About,
    around::Around,
    groups::Presence,
    kept::Kept,
    memory::Saved,
    placing::{self, Now, Wanted},
    planned::{MAX_ZONE, Planned},
    running::World,
    watching::Watching,
    wishes::{Wish, Wishes},
};

impl Automation {
    /// The clock says when the steady one began, in milliseconds since 1970.
    pub fn set_clock(&mut self, started: u64, now: Duration) {
        self.running.set_clock(started);
        self.run_plans(now);
    }

    /// As in [`Automation::chat`], for all requests about nets.
    pub(super) fn take_request_for_nets(
        &mut self,
        request: AutomationRequest,
        now: Duration,
    ) -> Option<Note> {
        let can_save = self.can_save();
        let (is_possible, no) = match request {
            AutomationRequest::SaveNet {
                id,
                number,
                data,
                last,
            } => {
                let arriving = &mut self.watching.nets.arriving;
                let net = arriving.add(id, number, &data, last)?;
                let is_possible = match net.ok().filter(|_| can_save) {
                    Some(net) => self.watching.save_net(id, number, net),
                    None => self.refuse(id),
                };
                (is_possible, Note::NetNotSaved)
            }
            AutomationRequest::RemoveNet { id, number } => {
                let is_possible = match can_save {
                    true => self.watching.remove_net(id, number),
                    false => self.refuse(id),
                };
                (is_possible, Note::NetNotSaved)
            }
            AutomationRequest::SavePlan { id, number, plan } => {
                let is_possible = match can_save {
                    true => self.save_plan(id, number, plan),
                    false => self.refuse(id),
                };
                (is_possible, Note::PlanNotSaved)
            }
            AutomationRequest::RemovePlan { id, number } => {
                let is_possible = match can_save {
                    true => self.watching.remove_plan(id, number),
                    false => self.refuse(id),
                };
                (is_possible, Note::PlanNotSaved)
            }
            AutomationRequest::SaveView { id, number, view } => {
                let is_possible = match can_save {
                    true => self.watching.save_view(id, number, view),
                    false => self.refuse(id),
                };
                (is_possible, Note::ViewNotSaved)
            }
            AutomationRequest::RemoveView { id, number } => {
                let is_possible = match can_save {
                    true => self.watching.remove_view(id, number),
                    false => self.refuse(id),
                };
                (is_possible, Note::ViewNotSaved)
            }
            AutomationRequest::TryPlan(number) => {
                let around = Around {
                    things: &self.things,
                    watching: &self.watching,
                    is_complete: self.is_complete,
                };
                self.running.attempt(number, can_save, now, &around);
                return None;
            }
            AutomationRequest::Zone(name) => {
                self.set_zone(name);
                return None;
            }
            _ => return None,
        };
        if is_possible {
            self.memory.changed();
        }
        (!is_possible).then_some(no)
    }

    fn refuse(&mut self, asked: u32) -> bool {
        self.watching.refuse(asked);
        false
    }

    fn save_plan(&mut self, asked: u32, number: Option<u32>, plan: Plan) -> bool {
        let (things, is_complete) = (&self.things, self.is_complete);
        let allows = |watching: &Watching, plan: &Plan, old: Option<&Plan>, all: &Saved| {
            let around = Around {
                things,
                watching,
                is_complete,
            };
            around.allows(plan, old, all)
        };
        self.watching.save_plan(asked, number, plan, allows)
    }

    /// One that nobody knows here says nothing.
    fn set_zone(&mut self, name: String) {
        let zone = evolos_zones::find(&name).filter(|_| name.len() <= MAX_ZONE);
        if zone.is_some() && name != self.zone {
            self.zone = name;
            self.running.set_zone(zone);
            self.memory.changed();
        }
    }

    /// What is saved of nets and plans, together with what only those that run know.
    pub(super) fn with_running(&self, planned: Planned) -> Planned {
        Planned {
            zone: self.zone.clone(),
            still: self.running.still(),
            ..planned
        }
    }

    /// This counts from now on.
    pub(super) fn remember_planned(&mut self, mut planned: Planned, now: Duration) {
        self.zone = core::mem::take(&mut planned.zone);
        self.running.set_zone(evolos_zones::find(&self.zone));
        let still = core::mem::take(&mut planned.still);
        self.running.remember(still, now);
        self.watching.nets.remember(planned);
    }

    /// Returns whether there is something new to save.
    pub(super) fn learn_sensor(&mut self, told: DeviceSensor, now: Duration) -> bool {
        let (id, measured) = (told.id.clone(), told.measured);
        let value = told.thousandths.filter(|_| told.is_reached);
        let is_news = self.watching.learn(told, now);
        // One without room is not there.
        if let Some(value) = value
            && self.watching.presence(&id) == Presence::There
        {
            self.running.value(&id, value, measured, now);
        }
        is_news
    }

    /// Whatever may have changed for a plan: does what is due.
    pub(super) fn run_plans(&mut self, now: Duration) {
        self.guess_devices();
        if core::mem::take(&mut self.watching.nets.has_new_plans) {
            self.running.follow(self.watching.nets.plans(), now);
        }
        let can_run = self.can_save();
        if can_run {
            self.look_at_places(now);
        }
        let around = Around {
            things: &self.things,
            watching: &self.watching,
            is_complete: self.is_complete,
        };
        self.running.look(can_run, now, &around);
        self.looked_at_plans = now;
        self.take_orders();
        self.remove_finished(now);
        if self.running.take_news() {
            self.memory.changed();
        }
        self.has_news_of_plans = true;
    }

    /// Moves what a device can do to that device, and leaves it alone here.
    fn look_at_places(&mut self, now: Duration) {
        let wanted = self.wanted_on_devices();
        let is = Measured {
            things: &self.things,
            watching: &self.watching,
            wishes: &self.wishes,
        };
        self.placing.look(&wanted, now, &is);
        let plans = self.watching.nets.plans();
        let elsewhere = plans.filter(|(number, plan)| !self.placing.runs_here(*number, plan));
        let elsewhere = elsewhere.map(|(number, _)| number).collect();
        self.running.leave_to_devices(elsewhere);
        if self.placing.take_news() {
            self.memory.changed();
        }
    }

    fn wanted_on_devices(&self) -> BTreeMap<ThingId, Wanted> {
        let around = Around {
            things: &self.things,
            watching: &self.watching,
            is_complete: self.is_complete,
        };
        let is_harmless = |id: &ThingId| {
            let output = around.output(id);
            output.is_some_and(|output| output.is_harmless)
        };
        placing::wanted(
            self.watching.nets.plans(),
            |plan| around.outputs(plan),
            is_harmless,
            |number| self.running.is_running(number),
        )
    }

    /// What a person wanted a single time is done, so it goes. If they have just changed it,
    /// that comes first.
    fn remove_finished(&mut self, now: Duration) {
        if !self.can_save() {
            return;
        }
        let mut finished = self.running.finished();
        if finished.is_empty() {
            return;
        }
        let said = self.watching.all_said().planned.plans;
        let known = self.watching.nets.known().plans;
        finished.retain(|number| said.get(number) == known.get(number));
        if finished.is_empty() {
            return;
        }
        for number in finished {
            self.watching.nets.set_plan(number, None);
        }
        self.watching.nets.has_new_plans = false;
        self.running.follow(self.watching.nets.plans(), now);
        self.memory.changed();
    }

    /// Puts what plans want into the queue of all wishes, and takes back what does not count
    /// any more.
    fn take_orders(&mut self) {
        let running = &self.running;
        (self.wishes).end_unsent_jobs(|job, _| !running.is_waiting(job));
        while self.can_save()
            && self.wishes.has_room_for_job()
            && let Some(order) = self.running.next_order()
        {
            let now = self.looked_at_plans;
            self.wishes.add_job(order.job, order.thing, order.on, now);
        }
    }

    pub(super) fn next_wish(&mut self) -> Option<ControlRequest> {
        self.take_orders();
        self.check_jobs();
        if !self.wishes.can_send(usize::from(self.placing.is_asking())) {
            return None;
        }
        let Some((wish, job)) = self.wishes.next() else {
            return self.next_place();
        };
        if let Some(job) = job {
            self.running.left(job);
        }
        Some(wish)
    }

    /// Whoever wants to switch something comes first.
    fn next_place(&mut self) -> Option<ControlRequest> {
        if !self.can_save() {
            return None;
        }
        let wanted = self.wanted_on_devices();
        let is = Measured {
            things: &self.things,
            watching: &self.watching,
            wishes: &self.wishes,
        };
        let request = self.placing.next(&wanted, &is);
        if self.placing.take_news() {
            self.memory.changed();
        }
        request
    }

    /// What became of a wish. With `is_elsewhere`, somebody has switched it after that.
    pub(super) fn tell_plans(
        &mut self,
        wish: &Wish,
        result: Result<bool, ControlProblem>,
        is_elsewhere: bool,
        now: Duration,
    ) {
        if matches!(result, Ok(_) | Err(ControlProblem::Unconfirmed)) || is_elsewhere {
            let kept = self.things.get(&wish.thing);
            let reported = kept.and_then(|kept| kept.thing.reported);
            let is_known = wish.has_news || result.is_ok_and(|on| reported == Some(on));
            self.placing.switched(&wish.thing, !is_known);
        }
        match (wish.job, result) {
            // It answered, but did something else.
            (Some(job), Ok(on)) if on != wish.on => {
                self.running.result(job, Err(ControlProblem::Refused), now);
            }
            (Some(job), result) => self.running.result(job, result.map(drop), now),
            (None, Ok(_)) => self.running.switched_elsewhere(&wish.thing, wish.at),
            (None, Err(_)) => {}
        }
        if is_elsewhere {
            self.running.switched_elsewhere(&wish.thing, now);
        }
    }

    /// An older device management names no devices, so they follow from their things.
    fn guess_devices(&mut self) {
        let Automation {
            things, watching, ..
        } = self;
        if !watching.nets.devices.is_guessed() {
            return;
        }
        let mut devices = core::mem::take(&mut watching.nets.devices);
        let of_things = things.values().map(|kept| {
            let thing = &kept.thing;
            (thing.id.owner, thing.from.as_str(), thing.room.as_deref())
        });
        devices.guess(of_things.chain(watching.places()));
        watching.nets.devices = devices;
    }

    /// Takes back what a plan wanted and may not have any more, right before it leaves.
    fn check_jobs(&mut self) {
        let is_active = self.state() == DevicesState::Active;
        let things = &self.things;
        let may_not = |_, id: &_| {
            let thing = things.get(id).map(|kept| &kept.thing);
            let is_fit = |thing: &evolos_protocol::Thing| {
                thing.kind == ThingKind::Output && thing.harm == Harm::Harmless
            };
            !is_active || !thing.is_some_and(is_fit)
        };
        for wish in self.wishes.end_unsent_jobs(may_not) {
            if let Some(job) = wish.job {
                let problem = match is_active {
                    true => ControlProblem::NotAllowed,
                    false => ControlProblem::Unreachable,
                };
                self.running.result(job, Err(problem), self.looked_at_plans);
                self.has_news_of_plans = true;
            }
        }
    }

    /// For the chat, right before it hears of them.
    pub(super) fn look_how_plans_go(&mut self, now: Duration) {
        if !core::mem::take(&mut self.has_news_of_plans) {
            return;
        }
        let around = Around {
            things: &self.things,
            watching: &self.watching,
            is_complete: self.is_complete,
        };
        let plans = self.watching.nets.plans();
        let states = plans.map(|(number, plan)| {
            let state = match around.state(number, plan, &self.running, now) {
                PlanState::Ready if self.placing.is_on_device(plan) => PlanState::OnDevice,
                PlanState::Ready | PlanState::Stopped if self.placing.is_behind(number, plan) => {
                    PlanState::NotTaken
                }
                state => state,
            };
            (number, state, self.running.last(number))
        });
        let states: Vec<_> = states.collect();
        for (number, state, last) in states {
            self.watching.nets.goes(number, state, last);
        }
    }

    /// An answer of a person is saved.
    pub(super) fn note_saved(&mut self, about: Option<About>) -> Note {
        match about {
            Some(About::Group) => Note::Groups(self.watching.groups.counted()),
            Some(About::Net | About::Plan) => {
                let (nets, plans) = self.watching.nets.counted();
                Note::Nets(nets, plans)
            }
            Some(About::View) => Note::Views(self.watching.nets.views().len()),
            Some(About::Sensor) | None => Note::Watches(self.watching.known().len()),
        }
    }
}

/// What is measured, for the rules on devices.
struct Measured<'a> {
    things: &'a BTreeMap<ThingId, Kept>,
    watching: &'a Watching,
    wishes: &'a Wishes,
}

impl Now for Measured<'_> {
    fn is_on(&self, output: &ThingId) -> Option<bool> {
        let thing = &self.things.get(output)?.thing;
        thing.reported.filter(|_| thing.is_reached)
    }

    fn value(&self, sensor: &ThingId) -> Option<i32> {
        self.watching.value(sensor)
    }

    fn is_switching(&self, output: &ThingId) -> bool {
        self.wishes.is_open(output)
    }
}

pub(super) fn not_saved(about: Option<About>) -> Note {
    match about {
        Some(About::Group) => Note::GroupNotSaved,
        Some(About::Net) => Note::NetNotSaved,
        Some(About::Plan) => Note::PlanNotSaved,
        Some(About::View) => Note::ViewNotSaved,
        Some(About::Sensor) | None => Note::NotSaved,
    }
}
