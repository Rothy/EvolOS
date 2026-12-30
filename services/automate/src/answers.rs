//! What a person said and waits to hear that it is saved, in its order. A state that
//! device management saves can answer several of them at once.

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_protocol::{Group, ThingId};

use crate::purpose::Purpose;

/// Answers that wait to be saved. A person never gives more at once.
pub const MOST_ANSWERS: usize = 32;
/// If nothing says by then whether an answer was saved, the person hears a no.
const PATIENCE: Duration = Duration::from_secs(60);

/// `None` ends it.
pub enum Said {
    Sensor(ThingId, Option<Purpose>),
    Group(u32, Option<Group>),
}

struct Answer {
    asked: u32,
    said: Said,
    is_sent: bool,
    /// Set at the first look after it came.
    since: Option<Duration>,
}

#[derive(Default)]
pub struct Answers {
    all: Vec<Answer>,
    /// How many answers each state has that device management still has to save.
    sent: VecDeque<usize>,
}

impl Answers {
    /// Only if [`Answers::is_full`] says no.
    pub fn add(&mut self, asked: u32, said: Said) {
        self.all.push(Answer {
            asked,
            said,
            is_sent: false,
            since: None,
        });
    }

    pub fn is_full(&self) -> bool {
        self.all.len() >= MOST_ANSWERS
    }

    pub fn all(&self) -> impl Iterator<Item = &Said> {
        self.all.iter().map(|answer| &answer.said)
    }

    /// A state with all of them is on its way.
    pub fn sent(&mut self) {
        let new = self.all.iter_mut().filter(|answer| !answer.is_sent);
        let count = new.map(|answer| answer.is_sent = true).count();
        self.sent.push_back(count);
    }

    /// Whether one still waits to be sent.
    pub fn is_waiting(&self) -> bool {
        self.all.iter().any(|answer| !answer.is_sent)
    }

    /// Takes those that the oldest state on its way decides, with their numbers.
    pub fn decided(&mut self) -> Vec<(u32, Said)> {
        let count = self.sent.pop_front().unwrap_or_default();
        let count = count.min(self.all.len());
        let answers = self.all.drain(..count);
        answers.map(|answer| (answer.asked, answer.said)).collect()
    }

    /// Takes those that waited for too long. The words about their states still
    /// belong to the others.
    pub fn late(&mut self, now: Duration) -> Vec<u32> {
        for answer in &mut self.all {
            answer.since.get_or_insert(now);
        }
        let is_late = |answer: &Answer| answer.since.is_some_and(|at| now >= at + PATIENCE);
        let count = self.all.iter().take_while(|one| is_late(one)).count();
        let late: Vec<Answer> = self.all.drain(..count).collect();
        for _ in late.iter().filter(|answer| answer.is_sent) {
            if let Some(count) = self.sent.iter_mut().find(|count| **count > 0) {
                *count -= 1;
            }
        }
        late.into_iter().map(|answer| answer.asked).collect()
    }

    /// When [`Answers::late`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let first = self.all.first()?.since;
        Some(first.map_or(Duration::ZERO, |since| since + PATIENCE))
    }

    /// Everything comes again on the same channel, where each state that was sent
    /// still gets its answer. It decides nothing any more.
    pub fn away(&mut self) -> Vec<u32> {
        self.sent.iter_mut().for_each(|count| *count = 0);
        self.all.drain(..).map(|answer| answer.asked).collect()
    }

    /// Nobody answers on this channel any more.
    pub fn disconnected(&mut self) {
        self.sent.clear();
    }
}
