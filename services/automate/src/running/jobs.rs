//! What plans want to be switched, until it is known what became of it.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{ControlProblem, ThingId};

use super::{AGAIN, Run, Running, World};

/// Something that has to be switched.
pub struct Order {
    pub job: u32,
    pub thing: ThingId,
    pub on: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Of the run with this number.
    Start(u32),
    /// It did not work before.
    Again,
    /// Off, after it was on.
    End,
}

pub(super) struct Job {
    pub(super) plan: u32,
    pub(super) kind: Kind,
    pub(super) thing: ThingId,
    pub(super) on: bool,
    at: Duration,
    /// It stands in the queue for device management, but can still be taken back.
    is_taken: bool,
}

impl Running {
    pub(super) fn next_number(&mut self) -> u32 {
        // 0 is no number.
        self.last_number = self.last_number.checked_add(1).unwrap_or(1);
        self.last_number
    }

    /// Only the newest order for an output counts.
    pub(super) fn order(
        &mut self,
        plan: u32,
        kind: Kind,
        thing: ThingId,
        on: bool,
        at: Duration,
    ) -> u32 {
        let is_same = |job: &u32| self.jobs.get(job).is_some_and(|job| job.thing == thing);
        if let Some(place) = self.waiting.iter().position(is_same)
            && let Some(old) = self.waiting.remove(place)
        {
            self.replaced(old, at);
        }
        if let Kind::Start(_) = kind
            && let Some(run) = self.plans.get_mut(&plan).and_then(|one| one.run.as_mut())
        {
            run.open += 1;
        }
        let number = self.next_number();
        let job = Job {
            plan,
            kind,
            thing,
            on,
            at,
            is_taken: false,
        };
        self.jobs.insert(number, job);
        self.waiting.push_back(number);
        number
    }

    /// What it wanted and has not left yet does not happen. Only an end stays.
    pub(super) fn drop_waiting(&mut self, number: u32, now: Duration) {
        let is_start = |job: &&u32| {
            let job = self.jobs.get(job);
            job.is_some_and(|job| job.plan == number && job.kind != Kind::End)
        };
        let dropped: Vec<u32> = self.waiting.iter().filter(is_start).copied().collect();
        self.waiting.retain(|job| !dropped.contains(job));
        (dropped.into_iter()).for_each(|job| self.replaced(job, now));
    }

    /// The same for outputs that are not in the net or in the group any more.
    pub(super) fn drop_what_left(&mut self, now: Duration, world: &impl World) {
        let mut outputs: BTreeMap<u32, BTreeSet<ThingId>> = BTreeMap::new();
        let mut left = Vec::new();
        for number in &self.waiting {
            if let Some(job) = self.jobs.get(number).filter(|job| job.kind != Kind::End)
                && let Some(one) = self.plans.get(&job.plan)
            {
                let own = outputs.entry(job.plan);
                let own = own.or_insert_with(|| world.outputs(&one.plan).into_iter().collect());
                if !own.contains(&job.thing) {
                    left.push(*number);
                }
            }
        }
        for job in left {
            self.result(job, Err(ControlProblem::NotAllowed), now);
        }
    }

    /// A person, or somebody else, had a say in this output at that time. What a plan wanted
    /// before and has not left yet must not come after it. An end is tried again, unless
    /// [`Running::switched_elsewhere`] says that nobody needs it.
    pub fn give_way(&mut self, thing: &ThingId, at: Duration) {
        let is_older = |job: &Job| job.thing == *thing && (job.at <= at || job.kind == Kind::End);
        let mut waiting = self.waiting.iter();
        let job = waiting.find(|job| self.jobs.get(job).is_some_and(is_older));
        if let Some(job) = job.copied() {
            self.result(job, Err(ControlProblem::Busy), at);
        }
    }

    /// Another plan came first, which is no problem.
    fn replaced(&mut self, number: u32, now: Duration) {
        let Some(job) = self.jobs.remove(&number) else {
            return;
        };
        self.lasting.lose_job(&job.thing, number, now + AGAIN);
        if let Kind::Start(run) = job.kind {
            (self.lasting).began(&job.thing, run, Some(ControlProblem::Busy));
            if let Some(run) = self.run(job.plan, run) {
                run.open = run.open.saturating_sub(1);
            }
        }
    }

    fn run(&mut self, plan: u32, number: u32) -> Option<&mut Run> {
        let run = self.plans.get_mut(&plan)?.run.as_mut();
        run.filter(|run| run.number == number)
    }

    /// The next thing to switch. It has to be checked again right before that, and
    /// [`Running::is_waiting`] says whether it still counts.
    pub fn next_order(&mut self) -> Option<Order> {
        let is_new = |job: &&u32| self.jobs.get(job).is_some_and(|job| !job.is_taken);
        let number = *self.waiting.iter().find(is_new)?;
        let job = self.jobs.get_mut(&number)?;
        job.is_taken = true;
        Some(Order {
            job: number,
            thing: job.thing.clone(),
            on: job.on,
        })
    }

    pub fn is_waiting(&self, job: u32) -> bool {
        self.waiting.contains(&job)
    }

    /// It is on its way to the device, so nobody can take it back.
    pub fn left(&mut self, job: u32) {
        self.waiting.retain(|one| *one != job);
    }

    /// What became of an order.
    pub fn result(&mut self, job: u32, result: Result<(), ControlProblem>, now: Duration) {
        let Some(Job {
            plan,
            kind,
            thing,
            on,
            at,
            ..
        }) = self.jobs.remove(&job)
        else {
            return;
        };
        self.left(job);
        self.has_news = true;
        // It can have to be tried again, and only a look says when.
        self.deadline = Some(now);
        match (kind, result) {
            (Kind::End, result) => {
                let problem = result.err();
                self.lasting.ended(&thing, job, problem, now + AGAIN);
                let one = self.plans.get_mut(&plan);
                if let Some(run) = one.and_then(|one| one.run.as_mut()) {
                    run.late = problem;
                }
            }
            (Kind::Start(run), result) => {
                self.lasting.began(&thing, run, result.err());
                if !on && result.is_ok() {
                    self.let_go(&thing, at);
                }
                if let Some(run) = self.run(plan, run) {
                    run.open = run.open.saturating_sub(1);
                    if let Err(problem) = result {
                        run.problem.get_or_insert(problem);
                    }
                }
                self.held(plan, &thing, result.err(), now);
            }
            (Kind::Again, result) => {
                self.held(plan, &thing, result.err(), now);
                if let Some(one) = self.plans.get_mut(&plan)
                    && one.hold.again.is_empty()
                    && let Some(run) = &mut one.run
                {
                    run.problem = result.err();
                }
            }
        }
    }
}
