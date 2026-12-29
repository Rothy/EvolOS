//! Notices a cell that hangs: it runs, but does not answer any more. Says when to
//! ask it, when to end it, and when that does not help.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::CellState;

/// From an answer to the next question.
const PERIOD: Duration = Duration::from_secs(5);
/// Much longer than any turn of the display or the chat takes. The longest one of
/// the chat tries a view that a model wrote. On a fast PC, that took up to eleven
/// seconds, so the chat gives a sign before each step of it. The slowest step took
/// three seconds, which leaves enough for a PC that is twenty times slower.
const PATIENCE: Duration = Duration::from_secs(60);
/// So often within [`MEMORY`], a cell that hangs starts again.
const MOST: usize = 3;
const MEMORY: Duration = Duration::from_secs(10 * 60);

/// What the manager has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Ask(u32),
    /// It hangs and has to start again.
    End,
    /// It hangs again and again. Starting it does not help, so it stays as it is.
    GiveUp,
}

#[derive(Default)]
pub struct Health {
    state: State,
    /// The number of the last question.
    asked: u32,
    /// When it had to end.
    ends: Vec<Duration>,
    /// A message to it got lost, so it can only go on after a new start.
    missed_something: bool,
}

#[derive(Default)]
enum State {
    /// It does not run, or it was just ended.
    #[default]
    Ended,
    /// It answered. The next question comes at this time.
    Fine {
        next: Duration,
    },
    /// The last question is open.
    Waiting {
        silent: Duration,
        last: Duration,
    },
    GivenUp,
}

impl Health {
    /// What happened to it before still counts.
    pub fn started(&mut self, now: Duration) {
        self.state = State::Fine { next: now };
        self.missed_something = false;
    }

    pub fn ended(&mut self) {
        self.state = State::Ended;
    }

    /// Other programs run from now on, in this cell or beside it, so what happened
    /// before says nothing any more.
    pub fn forget(&mut self) {
        self.ends.clear();
    }

    pub fn is_given_up(&self) -> bool {
        matches!(self.state, State::GivenUp)
    }

    /// So many messages wait for the cell that one got lost. That counts like
    /// silence, but nobody has to wait for it.
    pub fn misses_a_message(&mut self, now: Duration) -> Option<Step> {
        if matches!(self.state, State::Ended) {
            return None;
        }
        self.missed_something = true;
        (!self.is_given_up()).then(|| self.hangs(now))
    }

    pub fn has_missed_something(&self) -> bool {
        self.missed_something
    }

    /// Has to come at [`Health::due`], and may come more often.
    pub fn look(&mut self, now: Duration) -> Option<Step> {
        match &mut self.state {
            State::Fine { next } if now >= *next => {
                self.asked = self.asked.wrapping_add(1);
                self.state = State::Waiting {
                    silent: Duration::ZERO,
                    last: now,
                };
                Some(Step::Ask(self.asked))
            }
            State::Waiting { silent, last } => {
                // If this comes late, the whole PC stood still, and the cell had
                // no time to answer either.
                *silent += now.saturating_sub(*last).min(PERIOD);
                *last = now;
                (*silent >= PATIENCE).then(|| self.hangs(now))
            }
            _ => None,
        }
    }

    fn hangs(&mut self, now: Duration) -> Step {
        self.ends.retain(|end| now.saturating_sub(*end) < MEMORY);
        if self.ends.len() >= MOST {
            self.state = State::GivenUp;
            return Step::GiveUp;
        }
        self.ends.push(now);
        self.state = State::Ended;
        Step::End
    }

    /// The cell answers. With an older number, it is still at work, and the wait
    /// begins again. Returns whether it was given up. If it missed something
    /// meanwhile, it has to start again.
    pub fn answers(&mut self, number: u32, now: Duration) -> bool {
        let was_given_up = matches!(self.state, State::GivenUp);
        if matches!(self.state, State::Waiting { .. } | State::GivenUp) {
            self.state = if number == self.asked {
                State::Fine { next: now + PERIOD }
            } else {
                State::Waiting {
                    silent: Duration::ZERO,
                    last: now,
                }
            };
        }
        was_given_up
    }

    pub fn due(&self) -> Option<Duration> {
        match self.state {
            State::Fine { next } => Some(next),
            State::Waiting { silent, last } => {
                Some(last + PERIOD.min(PATIENCE.saturating_sub(silent)))
            }
            State::Ended | State::GivenUp => None,
        }
    }

    /// What a version on trial is judged by. A cell that does not answer for a
    /// moment may hang, so it does not count as one that works.
    pub fn for_trial(&self, state: CellState) -> CellState {
        match self.state {
            State::Waiting { silent, .. } if silent >= PERIOD && state == CellState::Running => {
                CellState::Restarting
            }
            _ => state,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::{Trial, Verdict};

    const START: Duration = Duration::from_secs(100);

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Looks whenever it is due, until something else than a question comes.
    fn wait(health: &mut Health, now: &mut Duration) -> Step {
        for _ in 0..100 {
            *now = health.due().expect("there is always a next time").max(*now);
            match health.look(*now) {
                None | Some(Step::Ask(_)) => {}
                Some(step) => return step,
            }
        }
        panic!("nothing ever happens");
    }

    fn asked(health: &mut Health, now: Duration) -> u32 {
        match health.look(now) {
            Some(Step::Ask(number)) => number,
            other => panic!("no question but {other:?}"),
        }
    }

    #[test]
    fn a_cell_that_answers_is_asked_again_and_again() {
        let mut health = Health::default();
        assert_eq!((health.look(START), health.due()), (None, None));
        health.started(START);
        let mut now = START;
        for number in 1..1000 {
            assert_eq!(health.due(), Some(now));
            assert_eq!(asked(&mut health, now), number);
            assert!(!health.answers(number, now));
            assert_eq!(health.look(now + seconds(4)), None);
            now += PERIOD;
        }
    }

    #[test]
    fn one_that_never_answers_is_ended_once() {
        let mut health = Health::default();
        health.started(START);
        let mut now = START;
        assert_eq!(wait(&mut health, &mut now), Step::End);
        assert_eq!(now, START + PATIENCE);
        // Until the kernel says that it is gone.
        assert_eq!((health.look(now * 2), health.due()), (None, None));
        assert!(!health.answers(1, now), "the answer comes too late");
        assert_eq!(health.due(), None);
    }

    #[test]
    fn one_that_works_for_long_does_not_hang() {
        let mut health = Health::default();
        health.started(START);
        let number = asked(&mut health, START);
        for second in 1..=50 {
            assert_eq!(health.look(START + seconds(second)), None);
        }
        assert!(!health.answers(number, START + seconds(50)));
        // It has the next question, and says now and then that it is at work.
        let mut now = START + seconds(55);
        let next = asked(&mut health, now);
        for _ in 0..100 {
            now += seconds(50);
            assert_eq!(health.look(now), None);
            assert!(!health.answers(number, now));
        }
        assert!(!health.answers(next, now));
        assert_eq!(health.due(), Some(now + PERIOD));
    }

    #[test]
    fn a_pc_that_stood_still_is_no_cell_that_hangs() {
        let mut health = Health::default();
        health.started(START);
        asked(&mut health, START);
        let mut now = START;
        for _ in 0..11 {
            now += seconds(3600);
            assert_eq!(health.look(now), None);
        }
        assert_eq!(health.look(now + PERIOD), Some(Step::End));
    }

    #[test]
    fn starting_again_has_an_end_and_never_comes_back_by_itself() {
        let mut health = Health::default();
        let mut now = START;
        for _ in 0..MOST {
            health.started(now);
            assert_eq!(wait(&mut health, &mut now), Step::End);
        }
        health.started(now);
        assert_eq!(wait(&mut health, &mut now), Step::GiveUp);
        assert!(now < START + MEMORY);
        assert_eq!(health.due(), None);
        assert_eq!(health.look(now + 10 * MEMORY), None);
    }

    #[test]
    fn one_that_was_given_up_may_come_back() {
        for is_at_work in [true, false] {
            let mut health = Health::default();
            let mut now = START;
            for _ in 0..=MOST {
                health.started(now);
                wait(&mut health, &mut now);
            }
            let number = health.asked - u32::from(is_at_work);
            assert!(health.answers(number, now));
            assert!(!health.answers(health.asked, now), "said once");
            assert_eq!(wait(&mut health, &mut now), Step::GiveUp);
        }
    }

    #[test]
    fn one_that_hangs_now_and_then_always_starts_again() {
        let mut health = Health::default();
        let mut now = START;
        for _ in 0..100 {
            health.started(now);
            assert_eq!(wait(&mut health, &mut now), Step::End);
            now += MEMORY / MOST as u32;
        }
    }

    /// Such a chat needs no minute to hang, so without a count it would start again
    /// every few seconds for ever.
    #[test]
    fn one_that_reads_nothing_starts_again_only_so_often() {
        let mut health = Health::default();
        assert_eq!(health.misses_a_message(START), None, "it does not run yet");
        let mut now = START;
        for _ in 0..MOST {
            health.started(now);
            asked(&mut health, now);
            now += seconds(2);
            assert_eq!(health.misses_a_message(now), Some(Step::End));
            assert_eq!(health.misses_a_message(now), None, "it is ending");
            health.ended();
        }
        health.started(now);
        assert_eq!(health.misses_a_message(now), Some(Step::GiveUp));
        assert_eq!(health.misses_a_message(now), None, "said once");
        assert!(health.is_given_up());
        // If it reads again after all, it does not know everything.
        assert!(health.answers(health.asked, now) && health.has_missed_something());
        health.ended();
        health.started(now);
        assert!(!health.has_missed_something());
    }

    #[test]
    fn one_that_was_given_up_hears_of_nothing_that_it_missed() {
        let mut health = Health::default();
        let mut now = START;
        for _ in 0..=MOST {
            health.started(now);
            wait(&mut health, &mut now);
        }
        assert!(health.is_given_up() && !health.has_missed_something());
        assert_eq!(health.misses_a_message(now), None, "it stays as it is");
        assert!(health.answers(health.asked, now) && health.has_missed_something());
    }

    #[test]
    fn beside_other_programs_it_may_hang_as_often_again() {
        let mut health = Health::default();
        let mut now = START;
        for _ in 0..=MOST {
            health.started(now);
            wait(&mut health, &mut now);
        }
        assert!(health.is_given_up());
        health.forget();
        assert!(health.is_given_up(), "it still has to start again");
        health.ended();
        health.started(now);
        assert!(!health.is_given_up());
        assert_eq!(wait(&mut health, &mut now), Step::End);
    }

    /// Otherwise a new version whose chat hangs would stay after half a minute.
    #[test]
    fn a_version_whose_chat_hangs_does_not_stay() {
        let (mut health, mut trial) = (Health::default(), Trial::new("", START));
        let mut now = START;
        health.started(now);
        let verdict = loop {
            now += seconds(1);
            let step = health.look(now);
            let state = match step {
                Some(Step::End) => {
                    health.started(now);
                    CellState::Restarting
                }
                Some(Step::GiveUp) => CellState::Failed,
                _ => health.for_trial(CellState::Running),
            };
            let cells = [("chat", state)];
            if let Some(verdict) = trial.look(cells.into_iter(), now) {
                break verdict;
            }
        };
        assert_eq!(verdict, Verdict::Fails);
    }

    #[test]
    fn a_version_whose_chat_answers_stays() {
        let (mut health, mut trial) = (Health::default(), Trial::new("", START));
        let mut now = START;
        health.started(now);
        let verdict = loop {
            now += seconds(1);
            // Always a second late.
            health.answers(health.asked, now);
            health.look(now);
            let cells = [("chat", health.for_trial(CellState::Running))];
            if let Some(verdict) = trial.look(cells.into_iter(), now) {
                break verdict;
            }
        };
        assert_eq!((verdict, now), (Verdict::Works, START + seconds(31)));
        assert_eq!(health.for_trial(CellState::Failed), CellState::Failed);
    }
}
