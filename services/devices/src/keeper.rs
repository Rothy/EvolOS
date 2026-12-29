//! Collects what Automation has to remember, and hands it on now and then: the
//! active manager writes it to the stick, another EvolOS sends it there.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_unit::Follower;

/// Puts a state together. Each sender of parts needs its own, because the parts of
/// one state follow each other only there.
#[derive(Default)]
pub struct Parts {
    data: Vec<u8>,
    /// The next part is not the first one of its state.
    has_begun: bool,
    /// The rest of this state does not count.
    is_dropped: bool,
}

impl Parts {
    /// Takes the next part. With the last one, the state is whole. One that is too
    /// long is dropped.
    pub fn add(&mut self, data: &[u8], last: bool) -> Option<Vec<u8>> {
        self.has_begun = true;
        if self.data.len() + data.len() > Follower::MOST_STATE {
            self.drop_begun();
        }
        if !self.is_dropped {
            self.data.extend(data);
        }
        if !last {
            return None;
        }
        let all = core::mem::take(self);
        (!all.is_dropped).then_some(all.data)
    }

    /// What is here of a state does not count, and neither does the rest that still
    /// comes.
    pub fn drop_begun(&mut self) {
        self.data = Vec::new();
        self.is_dropped = self.has_begun;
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
}

impl Keeper {
    pub fn add(&mut self, new: Vec<u8>) {
        if self.newest() != Some(&new[..]) {
            self.waiting = Some(new);
        }
    }

    /// What it has to remember now, if it said so.
    pub fn newest(&self) -> Option<&[u8]> {
        self.waiting.as_deref().or(self.last.as_deref())
    }

    /// The newest one if it is time, and then none for this long.
    pub fn due(&mut self, now: Duration, pause: Duration) -> Option<Vec<u8>> {
        let new = self.waiting.take_if(|_| now >= self.next)?;
        self.next = now + pause;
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
        self.waiting.is_some().then_some(self.next)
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
        assert_eq!(parts.add(b"f", true), Some(b"off".into()));

        let part = vec![7; 800];
        for _ in 0..200 {
            assert_eq!(parts.add(&part, false), None);
            assert!(parts.data.len() <= Follower::MOST_STATE);
        }
        assert_eq!(parts.add(b"on", true), None, "its end is no new one");
        let longest = vec![7; Follower::MOST_STATE];
        assert_eq!(parts.add(&longest, true), Some(longest));
        // An empty one is one as well.
        assert_eq!(parts.add(&[], true), Some(Vec::new()));
    }

    #[test]
    fn the_rest_of_a_dropped_one_is_no_new_one() {
        let mut parts = Parts::default();
        // Nothing has begun, so nothing is left to come.
        parts.drop_begun();
        assert_eq!(parts.add(b"on", true), Some(b"on".into()));
        parts.add(b"begin", false);
        parts.drop_begun();
        parts.drop_begun();
        assert_eq!(parts.add(b"middle", false), None);
        assert_eq!(parts.add(b"tail", true), None);
        assert_eq!(parts.add(b"off", true), Some(b"off".into()));
    }
}
