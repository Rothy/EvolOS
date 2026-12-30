//! Collects what Automation has to remember, and hands it on now and then: the
//! active manager writes it to the stick, another EvolOS sends it there.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::NotKept;
use evolos_unit::{Follower, Seat};

use crate::answers::Answers;

/// What a person wrote does not wait, but at most so many in a row. Over time, a flood of
/// them gets no more writes than all others: one in each [`FOR_ONE`].
const AT_ONCE: u32 = 6;
const FOR_ONE: Duration = Duration::from_secs(10);

/// Puts a state together. Each sender of parts needs its own, because the parts of
/// one state follow each other only there.
#[derive(Default)]
pub struct Parts {
    data: Vec<u8>,
    /// The next part is not the first one of its state.
    has_begun: bool,
    /// Why the rest of this state does not count.
    dropped: Option<NotKept>,
}

impl Parts {
    /// Takes the next part. With the last one, the state is whole. One that is too
    /// long is dropped.
    pub fn add(&mut self, data: &[u8], last: bool) -> Option<Result<Vec<u8>, NotKept>> {
        self.has_begun = true;
        if self.data.len() + data.len() > Follower::MOST_STATE {
            self.data = Vec::new();
            self.dropped = Some(NotKept::Unfit);
        }
        if self.dropped.is_none() {
            self.data.extend(data);
        }
        if !last {
            return None;
        }
        let all = core::mem::take(self);
        Some(all.dropped.map_or(Ok(all.data), Err))
    }

    /// What is here of a state does not count, and neither does the rest that still
    /// comes.
    pub fn drop_begun(&mut self) {
        self.data = Vec::new();
        self.dropped = self.has_begun.then_some(NotKept::Unreachable);
    }
}

#[derive(Default)]
pub struct Keeper {
    /// Only the newest one counts.
    waiting: Option<Vec<u8>>,
    /// The last one that was handed on.
    last: Option<Vec<u8>>,
    /// Not before that, however often a new one comes.
    next: Duration,
    /// A person wrote something in the one that waits.
    is_written: bool,
    /// Each one that was handed on moves it by [`FOR_ONE`]. How far it is ahead says how
    /// many went in a row.
    paid: Duration,
}

impl Keeper {
    /// What is here belongs to the past. The limit goes on, because another EvolOS can
    /// cause this too.
    pub fn forget(&mut self) {
        *self = Keeper {
            paid: self.paid,
            ..Keeper::default()
        };
    }

    pub fn add(&mut self, new: Vec<u8>) {
        if self.newest() != Some(&new[..]) {
            self.waiting = Some(new);
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// A person wrote something in what waits, so it does not wait longer than it must.
    /// This also counts for a newer one that takes its place.
    pub fn hasten(&mut self) {
        self.is_written = self.is_waiting();
    }

    pub fn is_written(&self) -> bool {
        self.is_written
    }

    /// Takes a state from somebody who wants to hear what becomes of it. With the seat,
    /// the devices are here, and what it has already is no work any more.
    pub fn take(
        &mut self,
        new: Vec<u8>,
        at_once: bool,
        seat: Option<&Seat>,
        answers: &mut Answers,
    ) {
        if let Some(seat) = seat.filter(|_| !self.is_waiting())
            && seat
                .follower()
                .is_some_and(|record| *record.state() == *new)
        {
            answers.known(seat.changes());
            return;
        }
        self.add(new);
        self.again();
        if at_once {
            self.hasten();
        }
        answers.wait();
    }

    /// Hands on the last one once more, because nobody knows what became of it.
    fn again(&mut self) {
        if self.waiting.is_none() {
            self.waiting = self.last.take();
        }
    }

    /// What it has to remember now, if it said so.
    pub fn newest(&self) -> Option<&[u8]> {
        self.waiting.as_deref().or(self.last.as_deref())
    }

    /// The newest one if it is time, and then none for this long.
    pub fn due(&mut self, now: Duration, pause: Duration) -> Option<Vec<u8>> {
        let due = self.deadline()?;
        let new = self.waiting.take_if(|_| now >= due)?;
        self.next = now + pause;
        self.paid = (self.paid.max(now) + FOR_ONE).min(now + AT_ONCE * FOR_ONE);
        self.is_written = false;
        self.last = Some(new.clone());
        Some(new)
    }

    /// The next one does not have to wait.
    pub fn hurry(&mut self) {
        self.next = Duration::ZERO;
    }

    /// Hands on the last one once more, if the other side has something else.
    pub fn repeat(&mut self, other: &[u8]) {
        if self.waiting.is_none() {
            self.waiting = self.last.take_if(|last| last != other);
        }
    }

    /// When [`Keeper::due`] has something.
    pub fn deadline(&self) -> Option<Duration> {
        let written = self.paid.saturating_sub((AT_ONCE - 1) * FOR_ONE);
        let next = match self.is_written {
            true => self.next.min(written),
            false => self.next,
        };
        self.is_waiting().then_some(next)
    }
}

/// Everything in parts of at most this length, and whether it is the last one.
/// Nothing at all is one part.
pub fn in_parts(data: &[u8], most: usize) -> impl Iterator<Item = (Vec<u8>, bool)> {
    let parts = data.chunks(most);
    let count = parts.len().max(1);
    let parts = parts.chain(data.is_empty().then_some(data));
    (1..)
        .zip(parts)
        .map(move |(at, part)| (part.into(), at == count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const PAUSE: Duration = Duration::from_secs(10);

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn the_first_goes_at_once_and_then_only_the_newest_of_each_pause() {
        let mut keeper = Keeper::default();
        assert_eq!((keeper.due(at(5), PAUSE), keeper.deadline()), (None, None));
        keeper.add(b"on".into());
        assert!(keeper.deadline().unwrap() <= at(5));
        assert_eq!(keeper.due(at(5), PAUSE), Some(b"on".into()));
        assert_eq!(keeper.deadline(), None);
        let mut handed_on = Vec::new();
        for second in 6..=35 {
            for number in 0..100 {
                keeper.add(vec![second as u8, number]);
            }
            handed_on.extend(keeper.due(at(second), PAUSE));
        }
        assert_eq!(handed_on, [[15, 99], [25, 99], [35, 99]]);
        keeper.add(b"on".into());
        assert_eq!(keeper.deadline(), Some(at(45)));
    }

    #[test]
    fn it_can_go_at_once() {
        let mut keeper = Keeper::default();
        keeper.add(b"on".into());
        keeper.due(at(5), PAUSE);
        keeper.add(b"off".into());
        assert_eq!(keeper.due(at(6), PAUSE), None);
        keeper.hurry();
        assert_eq!(keeper.due(at(6), PAUSE), Some(b"off".into()));
        keeper.add(b"on".into());
        assert_eq!(keeper.due(at(7), PAUSE), None, "only once");
    }

    #[test]
    fn what_was_handed_on_does_not_come_again() {
        let mut keeper = Keeper::default();
        keeper.add(b"on".into());
        keeper.due(at(5), PAUSE);
        keeper.add(b"on".into());
        assert_eq!(keeper.deadline(), None);
        assert_eq!(keeper.newest(), Some(&b"on"[..]));
        keeper.repeat(b"on");
        assert_eq!(keeper.deadline(), None);
        // The other side has an older one.
        keeper.repeat(b"off");
        assert_eq!(keeper.due(at(15), PAUSE), Some(b"on".into()));
        keeper.add(b"new".into());
        keeper.repeat(b"off");
        assert_eq!(keeper.due(at(25), PAUSE), Some(b"new".into()));
    }

    #[test]
    fn what_a_person_wrote_does_not_wait() {
        let mut keeper = Keeper::default();
        keeper.add(b"note".into());
        keeper.due(at(5), PAUSE);
        keeper.add(b"rule".into());
        assert_eq!(keeper.deadline(), Some(at(15)));
        keeper.hasten();
        // The next note takes its place, and has the rule in it.
        keeper.add(b"rule and note".into());
        assert!(keeper.deadline().unwrap() <= at(6));
        assert_eq!(keeper.due(at(6), PAUSE), Some(b"rule and note".into()));
        keeper.hasten();
        keeper.add(b"note".into());
        assert_eq!(keeper.due(at(7), PAUSE), None, "nobody wrote this one");
        assert_eq!(keeper.deadline(), Some(at(16)));
    }

    #[test]
    fn a_flood_of_what_a_person_wrote_gets_six_and_then_one_in_each_pause() {
        let mut handed_on = Vec::new();
        let mut keeper = Keeper::default();
        for second in 100..200_u64 {
            for number in 0..100 {
                keeper.add(vec![second as u8, number]);
                keeper.hasten();
                let new = keeper.due(at(second), PAUSE);
                handed_on.extend(new.map(|_| second));
            }
        }
        assert_eq!(handed_on[..6], [100; 6]);
        assert_eq!(
            handed_on[6..],
            [110, 120, 130, 140, 150, 160, 170, 180, 190]
        );
        // A handover lets one go, and no new row of them.
        keeper.hurry();
        // After a quiet minute, a person can write six again.
        for (second, most) in [(200, 1), (260, 6)] {
            let mut count = 0;
            for number in 0..20 {
                keeper.add(vec![number]);
                keeper.hasten();
                count += usize::from(keeper.due(at(second), PAUSE).is_some());
            }
            assert_eq!(count, most, "{second}");
        }
    }

    #[test]
    fn nobody_knows_what_became_of_the_last_one() {
        let mut keeper = Keeper::default();
        keeper.again();
        assert_eq!(keeper.deadline(), None);
        keeper.add(b"on".into());
        keeper.due(at(5), PAUSE);
        keeper.again();
        assert_eq!(keeper.due(at(15), PAUSE), Some(b"on".into()));
        keeper.add(b"off".into());
        keeper.again();
        assert_eq!(keeper.due(at(25), PAUSE), Some(b"off".into()));
    }

    #[test]
    fn all_of_it_is_in_the_parts() {
        let parts = |data| in_parts(data, 2).collect::<Vec<_>>();
        assert_eq!(parts(b""), [(Vec::new(), true)]);
        assert_eq!(parts(b"on"), [(b"on".into(), true)]);
        assert_eq!(parts(b"off"), [(b"of".into(), false), (b"f".into(), true)]);
    }

    #[test]
    fn a_half_one_and_a_too_long_one_are_dropped() {
        let mut parts = Parts::default();
        assert_eq!(parts.add(b"of", false), None);
        assert_eq!(parts.add(b"f", true), Some(Ok(b"off".into())));

        let part = vec![7; 800];
        for _ in 0..200 {
            assert_eq!(parts.add(&part, false), None);
            assert!(parts.data.len() <= Follower::MOST_STATE);
        }
        let too_long = Some(Err(NotKept::Unfit));
        assert_eq!(parts.add(b"on", true), too_long, "its end is no new one");
        let longest = vec![7; Follower::MOST_STATE];
        assert_eq!(parts.add(&longest, true), Some(Ok(longest)));
        // An empty one is one as well.
        assert_eq!(parts.add(&[], true), Some(Ok(Vec::new())));
    }

    #[test]
    fn the_rest_of_a_dropped_one_is_no_new_one() {
        let mut parts = Parts::default();
        // Nothing has begun, so nothing is left to come.
        parts.drop_begun();
        assert_eq!(parts.add(b"on", true), Some(Ok(b"on".into())));
        parts.add(b"begin", false);
        parts.drop_begun();
        parts.drop_begun();
        assert_eq!(parts.add(b"middle", false), None);
        assert_eq!(parts.add(b"tail", true), Some(Err(NotKept::Unreachable)));
        assert_eq!(parts.add(b"off", true), Some(Ok(b"off".into())));
    }
}
