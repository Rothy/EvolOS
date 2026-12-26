//! Lets time pass, and runs what a view does every few seconds.

use alloc::rc::Rc;
use evolos_script::{Budget, EVENT_STEPS};

use super::{Live, Outcome, act, look::Look};
use crate::LONGEST_BREAK;

const SHORTEST: f64 = 0.02;
const LONGEST: f64 = 86_400.0;
/// What could not be done in time is left out.
const MOST_RUNS: usize = 10;

#[derive(Debug)]
pub struct Beat {
    /// When it ran, or when it began. Nothing if it begins with the next tick.
    last: Option<f64>,
    seconds: f64,
    is_on: bool,
    /// It stopped with a fault, and waits until something changes.
    pub is_broken: bool,
}

impl Beat {
    pub fn new() -> Self {
        Beat {
            last: None,
            seconds: 1.0,
            is_on: false,
            is_broken: false,
        }
    }

    fn due(&self) -> Option<f64> {
        let last = self.last.filter(|_| self.is_on && !self.is_broken);
        last.map(|last| last + self.seconds)
    }
}

impl Live {
    /// Finds out which beats go on, and how fast.
    pub(super) fn set_beats(&mut self) {
        let view = Rc::clone(&self.view);
        let Some(machine) = &mut self.machine else {
            return;
        };
        let mut look = Look::new(&view, machine, &self.chosen, None, &mut self.paths);
        for (beat, every) in self.beats.iter_mut().zip(&view.view().every) {
            let is_on = look.is_true(every.condition.as_ref());
            if is_on && !beat.is_on {
                beat.last = None;
            }
            beat.is_on = is_on;
            let seconds = look.number(&every.seconds, every.code.line);
            beat.seconds = seconds.unwrap_or(1.0).clamp(SHORTEST, LONGEST);
        }
        let problem = look.problems.into_iter().next();
        self.problem = self.problem.take().or(problem);
    }

    pub fn tick(&mut self, now: f64) {
        if !now.is_finite() {
            return;
        }
        let before = self.clock.now.get();
        let passed = now - before;
        for beat in &mut self.beats {
            if passed < 0.0 {
                beat.last = None;
            } else if passed > LONGEST_BREAK && beat.due().is_some_and(|due| due < now) {
                beat.last = Some(now - beat.seconds);
            }
        }
        self.run_beats(before, now);
        self.clock.now.set(now);
        for beat in &mut self.beats {
            let is_late = beat.due().is_some_and(|due| due <= now);
            if beat.last.is_none() || is_late {
                beat.last = Some(now);
            }
        }
        if self.shows_time && libm::floor(before) != libm::floor(now) {
            self.is_stale = true;
        }
    }

    fn run_beats(&mut self, before: f64, now: f64) {
        let mut budget = Budget::new(EVENT_STEPS);
        for _ in 0..MOST_RUNS {
            let due = self.beats.iter().enumerate();
            let due = due.filter_map(|(at, beat)| Some((at, beat.due()?)));
            let next = due.min_by(|one, other| one.1.total_cmp(&other.1));
            let Some((at, due)) = next.filter(|(_, due)| *due <= now) else {
                return;
            };
            self.clock.now.set(due.clamp(before.min(now), now));
            self.beats[at].last = Some(due);
            let program = Rc::clone(&self.view.view().every[at].code);
            let outcome = self.attempt(&mut budget, |machine, budget| {
                act::run(machine, &program, &[], budget)
            });
            match outcome {
                Outcome::Same => {}
                Outcome::Changed => self.set_beats(),
                Outcome::Failed => self.beats[at].is_broken = true,
            }
            if budget.steps < EVENT_STEPS / 2 {
                return;
            }
        }
    }

    /// Seconds until something changes by itself.
    pub fn rest(&self) -> Option<f64> {
        let now = self.clock.now.get();
        let beats = self
            .beats
            .iter()
            .filter(|beat| beat.is_on && !beat.is_broken);
        let beats = beats.map(|beat| beat.due().map_or(0.0, |due| (due - now).max(0.0)));
        let second = self.shows_time.then(|| 1.0 - (now - libm::floor(now)));
        beats.chain(second).min_by(f64::total_cmp)
    }
}
