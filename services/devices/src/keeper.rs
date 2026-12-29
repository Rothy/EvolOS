//! Collects what Automation has to remember, and hands it on now and then: the
//! active manager writes it to the stick, another EvolOS sends it there.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_unit::Follower;

#[derive(Default)]
pub struct Keeper {
    /// Still arriving.
    parts: Vec<u8>,
    is_too_long: bool,
    /// Only the newest one counts.
    waiting: Option<Vec<u8>>,
    /// The last one that was handed on.
    last: Option<Vec<u8>>,
    /// Not before that, however often a new one comes.
    next: Duration,
}

impl Keeper {
    /// Takes the next part. One that is too long is dropped as a whole.
    pub fn add(&mut self, data: &[u8], last: bool) {
        self.is_too_long |= self.parts.len() + data.len() > Follower::MOST_STATE;
        if !self.is_too_long {
            self.parts.extend(data);
        }
        if last {
            let new = core::mem::take(&mut self.parts);
            let is_fine = !core::mem::take(&mut self.is_too_long);
            if is_fine && self.newest() != Some(&new[..]) {
                self.waiting = Some(new);
            }
        }
    }

    /// Whoever sent the parts is gone, so the rest never comes.
    pub fn forget_parts(&mut self) {
        self.is_too_long = false;
        self.parts.clear();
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
        keeper.add(b"on", true);
        assert!(keeper.deadline().unwrap() <= at(5));
        assert_eq!(keeper.due(at(5), PAUSE), Some(b"on".into()));
        assert_eq!(keeper.deadline(), None);
        let mut handed_on = Vec::new();
        for second in 6..=35 {
            for number in 0..100 {
                keeper.add(&[second as u8, number], true);
            }
            handed_on.extend(keeper.due(at(second), PAUSE));
        }
        assert_eq!(handed_on, [[15, 99], [25, 99], [35, 99]]);
        keeper.add(b"on", true);
        assert_eq!(keeper.deadline(), Some(at(45)));
    }

    #[test]
    fn it_can_go_at_once() {
        let mut keeper = Keeper::default();
        keeper.add(b"on", true);
        keeper.due(at(5), PAUSE);
        keeper.add(b"off", true);
        assert_eq!(keeper.due(at(6), PAUSE), None);
        keeper.hurry();
        assert_eq!(keeper.due(at(6), PAUSE), Some(b"off".into()));
        keeper.add(b"on", true);
        assert_eq!(keeper.due(at(7), PAUSE), None, "only once");
    }

    #[test]
    fn what_was_handed_on_does_not_come_again() {
        let mut keeper = Keeper::default();
        keeper.add(b"on", true);
        keeper.due(at(5), PAUSE);
        keeper.add(b"on", true);
        assert_eq!(keeper.deadline(), None);
        assert_eq!(keeper.newest(), Some(&b"on"[..]));
        keeper.repeat(b"on");
        assert_eq!(keeper.deadline(), None);
        // The other side has an older one.
        keeper.repeat(b"off");
        assert_eq!(keeper.due(at(15), PAUSE), Some(b"on".into()));
        keeper.add(b"new", true);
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
        let mut keeper = Keeper::default();
        keeper.add(b"o", false);
        assert_eq!((keeper.deadline(), keeper.newest()), (None, None));
        keeper.forget_parts();
        keeper.add(b"of", false);
        keeper.add(b"f", true);
        assert_eq!(keeper.due(at(5), PAUSE), Some(b"off".into()));

        let part = vec![7; 800];
        for _ in 0..200 {
            keeper.add(&part, false);
            assert!(keeper.parts.len() <= Follower::MOST_STATE);
        }
        keeper.add(b"on", true);
        assert_eq!(keeper.deadline(), None, "its end is no new one");
        let longest = vec![7; Follower::MOST_STATE];
        keeper.add(&longest, true);
        assert_eq!(keeper.due(at(50), PAUSE), Some(longest));
        // An empty one is one as well.
        keeper.add(&[], true);
        assert_eq!(keeper.due(at(70), PAUSE), Some(Vec::new()));
    }
}
