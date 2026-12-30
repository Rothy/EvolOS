//! What plans want to be switched, until it is known what became of it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{ControlProblem, ThingId};

use super::{AGAIN, Run, Running};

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
}

impl Running {
    pub(super) fn next_number(&mut self) -> u32 {
        // 0 is no number.
        self.last_number = self.last_number.checked_add(1).unwrap_or(1);
        self.last_number
    }

    /// Only the newest order for an output counts.
    pub(super) fn order(&mut self, plan: u32, kind: Kind, thing: ThingId, on: bool) -> u32 {
        let is_same = |job: &u32| self.jobs.get(job).is_some_and(|job| job.thing == thing);
        if let Some(at) = self.waiting.iter().position(is_same)
            && let Some(old) = self.waiting.remove(at)
        {
            self.replaced(old);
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
        };
        self.jobs.insert(number, job);
        self.waiting.push_back(number);
        number
    }

    /// What it wanted and nobody has taken yet does not happen. Only an end stays.
    pub(super) fn drop_waiting(&mut self, number: u32) {
        let is_start = |job: &&u32| {
            let job = self.jobs.get(job);
            job.is_some_and(|job| job.plan == number && job.kind != Kind::End)
        };
        let dropped: Vec<u32> = self.waiting.iter().filter(is_start).copied().collect();
        self.waiting.retain(|job| !dropped.contains(job));
        for job in dropped {
            if let Some(Job {
                kind: Kind::Start(run),
                thing,
                ..
            }) = self.jobs.get(&job)
            {
                self.lasting.began(thing, *run, Some(ControlProblem::Busy));
            }
            self.replaced(job);
        }
    }

    /// Another plan came first, which is no problem.
    fn replaced(&mut self, number: u32) {
        let Some(job) = self.jobs.remove(&number) else {
            return;
        };
        self.lasting.forget_job(&job.thing, number);
        if let Kind::Start(run) = job.kind
            && let Some(run) = self.run(job.plan, run)
        {
            run.open = run.open.saturating_sub(1);
        }
    }

    fn run(&mut self, plan: u32, number: u32) -> Option<&mut Run> {
        let run = self.plans.get_mut(&plan)?.run.as_mut();
        run.filter(|run| run.number == number)
    }

    /// The next thing to switch. It has to be checked again right before that.
    pub fn next_order(&mut self) -> Option<Order> {
        let number = self.waiting.pop_front()?;
        let job = self.jobs.get(&number)?;
        Some(Order {
            job: number,
            thing: job.thing.clone(),
            on: job.on,
        })
    }

    /// What became of an order.
    pub fn result(&mut self, job: u32, result: Result<(), ControlProblem>, now: Duration) {
        let Some(Job {
            plan, kind, thing, ..
        }) = self.jobs.remove(&job)
        else {
            return;
        };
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
