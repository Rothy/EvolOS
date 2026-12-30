//! For how long a contact is on or off. Only what was measured counts, and all times
//! are on the steady clock.

use core::time::Duration;

use crate::purpose::MINUTE;

/// So long a window can be open before somebody hears of it.
pub const WHILE: Duration = Duration::from_secs(15 * MINUTE as u64);
/// After this time without a word, nobody knows whether it is still closed.
pub const SILENCE: Duration = Duration::from_secs(30 * MINUTE as u64);
/// A contact trembles when it opens or closes. A shorter break is none.
const BOUNCE: Duration = Duration::from_secs(2);

/// It was on, or off, without a break.
#[derive(Clone, Copy, Debug)]
struct Run {
    since: Duration,
    /// It may have changed twice before that, while nobody measured it.
    sure: Duration,
    /// `None` while it lasts.
    until: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
struct Unseen {
    /// When it was measured last, or since when that is expected.
    since: Duration,
    /// How long nothing at all was reached since then.
    was_away: Duration,
}

#[derive(Clone, Debug)]
pub struct Contact {
    /// Nobody knows what was before.
    began: Duration,
    on: Option<bool>,
    /// The last time that it was off, and that it was on.
    runs: [Option<Run>; 2],
    /// `None` while it is measured all the time.
    unseen: Option<Unseen>,
    /// The time of the last news.
    seen: Duration,
}

/// How long something is so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lasting {
    pub since: Duration,
    /// Since when it is so without a doubt.
    pub sure: Duration,
    /// How long after that, and only as far as it was measured.
    pub time: Duration,
    /// It is over then, unless it only trembles.
    pub ends: Option<Duration>,
}

impl Contact {
    pub fn new(now: Duration) -> Self {
        Contact {
            began: now,
            on: None,
            runs: [None; 2],
            unseen: Some(Unseen::since(now)),
            seen: now,
        }
    }

    /// `on` is `None` if nobody knows it now, and `measured` as in
    /// [`evolos_protocol::DeviceThing::measured`].
    pub fn learn(&mut self, on: Option<bool>, measured: Option<Duration>, now: Duration) {
        let Some(mut on) = on else {
            return self.lose(now);
        };
        // Another EvolOS can have said the time, so it may not lie in the future.
        let mut at = measured.unwrap_or(now).min(now).max(self.began);
        if let Some(known) = self.on
            && measured.is_some()
            && at <= self.seen
        {
            // The same measurement again, or an older one.
            if self.unseen.is_some() {
                return;
            }
            (on, at) = (known, self.seen);
        }
        let last = self.unseen.take().map(|unseen| unseen.since);
        let was_long_unseen = last.is_some_and(|last| at.saturating_sub(last) >= SILENCE);
        if self.on != Some(on) {
            if let Some(run) = self.on.and_then(|old| self.runs[usize::from(old)].as_mut()) {
                run.until = Some(last.unwrap_or(at));
            }
            let run = &mut self.runs[usize::from(on)];
            match run {
                Some(run) if run.until.is_some_and(|until| at < until + BOUNCE) => {
                    run.until = None;
                }
                _ => *run = Some(Run::since(at)),
            }
            self.on = Some(on);
        } else if was_long_unseen
            && let Some(run) = &mut self.runs[usize::from(on)]
            && last.unwrap_or(at).saturating_sub(run.sure) < WHILE
        {
            // What lasted for long before that is no news.
            run.sure = at;
        }
        self.seen = at;
        self.unseen = measured.map(|_| Unseen::since(at));
    }

    /// Nobody measures it now. That is neither on nor off.
    pub fn lose(&mut self, now: Duration) {
        if self.unseen.is_none() {
            (self.unseen, self.seen) = (Some(Unseen::since(now)), now);
        }
    }

    /// Nothing was reached between the two times, which is not its fault.
    pub fn was_away(&mut self, since: Duration, now: Duration) {
        if let Some(unseen) = &mut self.unseen {
            unseen.was_away += now.saturating_sub(since.max(unseen.since));
        }
    }

    pub fn is_known(&self) -> bool {
        self.on.is_some()
    }

    /// Whether somebody measured it not long ago. `now` as in [`Contact::silent`].
    pub fn is_seen(&self, now: Duration) -> bool {
        self.is_known() && self.silent(now).is_none()
    }

    /// Since when it is silent, if that is too long. `now` has to stand still while
    /// nothing is reached.
    pub fn silent(&self, now: Duration) -> Option<Duration> {
        let unseen = self.unseen?;
        let is_long = now.saturating_sub(unseen.since + unseen.was_away) >= SILENCE;
        is_long.then_some(unseen.since)
    }

    /// Whether it is so now, as far as anybody knows.
    pub fn is(&self, on: bool, now: Duration) -> Option<Lasting> {
        let run = self.runs[usize::from(on)]?;
        let ends = run.until.map(|until| until + BOUNCE);
        if ends.is_some_and(|ends| now >= ends) {
            return None;
        }
        let seen = self.unseen.map(|unseen| unseen.since);
        let end = run.until.or(seen).unwrap_or(now);
        Some(Lasting {
            since: run.since,
            sure: run.sure,
            time: end.saturating_sub(run.sure),
            ends,
        })
    }

    /// When a change is no trembling any more.
    pub fn settles(&self, now: Duration) -> Option<Duration> {
        let both = [false, true].map(|on| self.is(on, now)?.ends);
        both.into_iter().flatten().max()
    }
}

impl Run {
    fn since(since: Duration) -> Self {
        Run {
            since,
            sure: since,
            until: None,
        }
    }
}

impl Unseen {
    fn since(since: Duration) -> Self {
        Unseen {
            since,
            was_away: Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    const fn second(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// How long it is off, as far as it was measured.
    fn off(contact: &Contact, now: Duration) -> Option<Duration> {
        contact.is(false, now).map(|lasting| lasting.time)
    }

    #[test]
    fn time_begins_with_the_first_measurement_and_again_after_a_break() {
        let mut contact = Contact::new(at(5));
        assert!(!contact.is_known() && off(&contact, at(5)).is_none());
        // It was measured before EvolOS started.
        contact.learn(Some(false), Some(at(1)), at(5));
        assert_eq!(off(&contact, at(9)), Some(Duration::ZERO));
        contact.learn(Some(false), None, at(6));
        assert_eq!(off(&contact, at(15)), Some(at(10)));
        contact.learn(Some(true), None, at(15));
        contact.learn(Some(false), None, at(16));
        assert_eq!(off(&contact, at(20)), Some(at(4)));
    }

    #[test]
    fn trembling_is_no_break() {
        let mut contact = Contact::new(second(0));
        contact.learn(Some(true), None, second(0));
        for (time, on) in [(100, false), (101, true), (102, false), (103, true)] {
            contact.learn(Some(on), None, second(time));
        }
        let lasting = contact.is(false, second(104)).unwrap();
        assert_eq!(
            (lasting.since, lasting.ends),
            (second(100), Some(second(105)))
        );
        assert_eq!(contact.settles(second(104)), Some(second(105)));
        assert_eq!(contact.is(true, second(104)).unwrap().since, second(0));
        assert!(contact.is(false, second(105)).is_none(), "now it is sure");
        assert_eq!(contact.settles(second(105)), None);
    }

    #[test]
    fn an_unknown_state_is_no_break_and_no_proof() {
        let mut contact = Contact::new(at(0));
        contact.learn(Some(false), None, at(0));
        contact.learn(None, None, at(5));
        assert_eq!(off(&contact, at(29)), Some(at(5)));
        contact.learn(Some(false), None, at(29));
        assert_eq!(off(&contact, at(29)), Some(at(29)));
        // It changed while nobody looked.
        contact.learn(None, None, at(30));
        contact.learn(Some(true), None, at(32));
        assert_eq!(off(&contact, at(32)), None);
    }

    #[test]
    fn after_a_long_silence_time_begins_again() {
        for (minutes, expected) in [(5, 0), (14, 0), (15, 50)] {
            let mut contact = Contact::new(at(0));
            contact.learn(Some(false), None, at(0));
            contact.learn(None, None, at(minutes));
            contact.learn(Some(false), None, at(50));
            assert_eq!(off(&contact, at(50)), Some(at(expected)), "{minutes}");
        }
    }

    #[test]
    fn a_device_that_waits_for_its_turn_proves_what_it_measured() {
        let mut contact = Contact::new(at(0));
        for minute in [0, 5, 10] {
            contact.learn(Some(false), Some(at(minute)), at(minute + 1));
            contact.learn(Some(false), Some(at(minute)), at(minute + 2));
        }
        assert_eq!(off(&contact, at(14)), Some(at(10)));
        assert_eq!(contact.silent(at(39)), None);
        assert_eq!(contact.silent(at(40)), Some(at(10)));
        // An older one takes nothing back.
        contact.learn(Some(true), Some(at(7)), at(12));
        assert!(contact.is(true, at(12)).is_none());
        // While it is measured all the time, neither.
        contact.learn(Some(false), None, at(15));
        contact.learn(Some(true), Some(at(14)), at(16));
        assert!(contact.is(true, at(16)).is_none());
        assert_eq!(off(&contact, at(17)), Some(at(15)), "until it was seen");
        // And one of the future is one of now.
        contact.learn(Some(true), Some(at(1_000_000)), at(17));
        assert_eq!(contact.is(true, at(17)).unwrap().since, at(17));
    }

    #[test]
    fn silence_does_not_count_while_nothing_is_reached() {
        let mut contact = Contact::new(at(0));
        contact.learn(Some(true), None, at(10));
        assert_eq!(contact.silent(at(1000)), None, "it is measured");
        contact.lose(at(20));
        contact.lose(at(21));
        contact.was_away(at(15), at(100));
        assert!(contact.is_seen(at(129)));
        assert_eq!(contact.silent(at(130)), Some(at(20)));
    }
}
