//! What plans have switched on and have to switch off again, each with its end. An end is
//! never forgotten: what cannot be reached then is tried until it is off, and what is
//! still on when EvolOS stops goes off after the next start.

use alloc::{collections::BTreeMap, vec::Vec};
use core::time::Duration;
use evolos_protocol::{ControlProblem, LONGEST, ThingId};

use crate::planned::{Still, Stills};

struct Lasting {
    plan: u32,
    /// The numbers of its starts that nobody has answered yet.
    starts: Vec<u32>,
    /// Its last start.
    began: Duration,
    ends: Duration,
    /// At most so many seconds after a restart.
    lasts: u32,
    /// From before a restart, in seconds since 1970, until somebody knows the time.
    unix: Option<u64>,
    /// It was switched on, as far as anybody knows.
    is_on: bool,
    /// Its number, if it is about to go off.
    job: Option<u32>,
    /// It did not go off, so it is tried again then.
    again: Option<Duration>,
}

impl Lasting {
    fn new(plan: u32, ends: Duration, lasts: u32, now: Duration) -> Lasting {
        Lasting {
            plan,
            starts: Vec::new(),
            began: now,
            ends,
            lasts,
            unix: None,
            is_on: true,
            job: None,
            again: None,
        }
    }

    fn due(&self) -> Option<Duration> {
        self.job.is_none().then(|| self.again.unwrap_or(self.ends))
    }
}

/// At most one for each output.
#[derive(Default)]
pub struct Lastings(BTreeMap<ThingId, Lasting>);

impl Lastings {
    /// Goes on now, and off after this time. What another plan keeps on for longer stays,
    /// and is the end of this start too.
    pub fn begin(&mut self, thing: &ThingId, plan: u32, run: u32, seconds: u32, now: Duration) {
        let ends = now + Duration::from_secs(seconds.into());
        if let Some(old) = self.0.get_mut(thing)
            && old.plan != plan
            && old.ends > ends
        {
            old.began = now;
            old.starts.push(run);
            return;
        }
        let old = self.0.remove(thing);
        let (is_on, mut starts) = old.map_or((false, Vec::new()), |old| (old.is_on, old.starts));
        starts.push(run);
        let new = Lasting {
            starts,
            is_on,
            ..Lasting::new(plan, ends, seconds, now)
        };
        self.0.insert(thing.clone(), new);
    }

    /// What came of the start with this number. One that works is enough for an end.
    pub fn began(&mut self, thing: &ThingId, run: u32, problem: Option<ControlProblem>) {
        let Some(one) = self.0.get_mut(thing) else {
            return;
        };
        let Some(at) = one.starts.iter().position(|start| *start == run) else {
            return;
        };
        one.starts.remove(at);
        one.is_on |= matches!(problem, None | Some(ControlProblem::Unconfirmed));
        if !one.is_on && one.starts.is_empty() {
            self.0.remove(thing);
        }
    }

    /// The plan does not want it to be on any more. What another plan keeps on stays, and
    /// goes off with that one, also if its own start does not work.
    pub fn end(&mut self, thing: &ThingId, plan: u32, lasts: Duration, now: Duration) {
        let lasts = lasts.as_secs() as u32;
        match self.0.get_mut(thing) {
            Some(one) if one.plan != plan && one.ends > now => {
                (one.began, one.is_on) = (now, true);
            }
            // What is about to go off can have been told that before it went on again.
            _ => {
                let one = Lasting::new(plan, now, lasts, now);
                self.0.insert(thing.clone(), one);
            }
        }
    }

    pub fn end_all_of(&mut self, plan: u32, now: Duration) {
        let own = self.0.values_mut().filter(|one| one.plan == plan);
        for one in own.filter(|one| one.ends > now) {
            (one.ends, one.unix) = (now, None);
        }
    }

    pub fn forget(&mut self, thing: &ThingId) {
        self.0.remove(thing);
    }

    /// The plan holds it itself now. A start that nobody has answered yet can switch it on
    /// later, and still needs the end.
    pub fn forget_of(&mut self, thing: &ThingId, plan: u32) {
        let is_it = |one: &Lasting| one.plan == plan && one.starts.is_empty();
        if self.0.get(thing).is_some_and(is_it) {
            self.0.remove(thing);
        }
    }

    /// Somebody else switched it at this time. Returns whether that is news.
    pub fn forget_older(&mut self, thing: &ThingId, at: Duration) -> bool {
        let is_older = self.0.get(thing).is_some_and(|one| one.began < at);
        is_older && self.0.remove(thing).is_some()
    }

    /// This job never happens, because a newer one takes its place. If that does not work,
    /// it is tried again at that time.
    pub fn lose_job(&mut self, thing: &ThingId, job: u32, again: Duration) {
        if let Some(one) = self.0.get_mut(thing).filter(|one| one.job == Some(job)) {
            (one.job, one.again) = (None, Some(again));
        }
    }

    /// It cannot end yet, so it is looked at again at that time.
    pub fn postpone(&mut self, thing: &ThingId, again: Duration) {
        if let Some(one) = self.0.get_mut(thing) {
            one.again = Some(again);
        }
    }

    /// All that have to go off now, each with its plan and whether it was tried before.
    pub fn over(&self, now: Duration) -> Vec<(ThingId, u32, bool)> {
        let over = self.0.iter();
        let over = over.filter(|(_, one)| one.due().is_some_and(|at| now >= at));
        over.map(|(thing, one)| (thing.clone(), one.plan, one.again.is_some()))
            .collect()
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.0.values().filter_map(Lasting::due).min()
    }

    pub fn set_job(&mut self, thing: &ThingId, job: u32) {
        if let Some(one) = self.0.get_mut(thing) {
            one.job = Some(job);
        }
    }

    /// What came of its job. If it can still work, it is tried again at that time.
    pub fn ended(
        &mut self,
        thing: &ThingId,
        job: u32,
        problem: Option<ControlProblem>,
        again: Duration,
    ) {
        let Some(one) = self.0.get_mut(thing).filter(|one| one.job == Some(job)) else {
            return;
        };
        match problem {
            None
            | Some(
                ControlProblem::Unknown
                | ControlProblem::NotAnOutput
                | ControlProblem::NotAllowed
                | ControlProblem::Declined,
            ) => _ = self.0.remove(thing),
            Some(_) => (one.job, one.again) = (None, Some(again)),
        }
    }

    pub fn knows(&self, thing: &ThingId) -> bool {
        self.0.contains_key(thing)
    }

    pub fn has(&self, plan: u32) -> bool {
        self.0.values().any(|one| one.plan == plan && one.is_on)
    }

    /// `started` as in [`evolos_protocol::TimeEvent::Time`].
    pub fn still(&self, started: Option<u64>) -> Stills {
        let all = self.0.iter().map(|(thing, one)| {
            let ends = started.map(|started| {
                let ends = u64::try_from(one.ends.as_millis()).unwrap_or(u64::MAX);
                started.saturating_add(ends).div_ceil(1000)
            });
            let still = Still {
                plan: one.plan,
                ends: one.unix.or(ends).unwrap_or_default(),
                lasts: one.lasts,
            };
            (thing.clone(), still)
        });
        all.collect()
    }

    /// These are from before a restart or from another EvolOS, unless they are known here.
    pub fn remember(&mut self, still: Stills, started: Option<u64>, now: Duration) {
        for (thing, still) in still {
            let lasts = still.lasts.min(LONGEST);
            let ends = now + Duration::from_secs(lasts.into());
            let new = Lasting {
                unix: (still.ends > 0).then_some(still.ends),
                ..Lasting::new(still.plan, ends, lasts, now)
            };
            self.0.entry(thing).or_insert(new);
        }
        if let Some(started) = started {
            self.set_clock(started);
        }
    }

    /// Now it is known when those from before a restart end.
    pub fn set_clock(&mut self, started: u64) {
        for one in self.0.values_mut() {
            if let Some(unix) = one.unix.take() {
                let ends = unix.saturating_mul(1000).saturating_sub(started);
                one.ends = one.ends.min(Duration::from_millis(ends));
            }
        }
    }
}
