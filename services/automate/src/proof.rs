//! Proves that a sensor really measures what it is meant to: a person holds it in
//! the hand, and the value has to rise.

use core::time::Duration;
use evolos_protocol::Proof;

/// Thousandths of a degree. A room does not get warmer by this in a moment.
const RISE: i32 = 1_000;
/// Values come about every half minute, but only every five minutes in a large home.
/// A sensor in a case is slow too.
const PATIENCE: Duration = Duration::from_secs(12 * 60);

#[derive(Clone, Debug)]
pub struct Trial {
    /// The lowest value so far, because a sensor can still be cooling down.
    lowest: i32,
    began: Duration,
    proof: Proof,
}

impl Trial {
    pub fn new(value: i32, now: Duration) -> Self {
        Trial {
            lowest: value,
            began: now,
            proof: Proof::Waiting,
        }
    }

    /// Only with a value that was measured after the last one.
    pub fn learn(&mut self, value: i32, now: Duration) -> Proof {
        if self.look(now) == Proof::Waiting {
            self.lowest = self.lowest.min(value);
            if value.saturating_sub(self.lowest) >= RISE {
                self.proof = Proof::Works;
            }
        }
        self.proof
    }

    /// What a card says. An old result is not worth a word any more.
    pub fn shown(&mut self, now: Duration) -> Option<Proof> {
        let is_old = now.saturating_sub(self.began) >= 2 * PATIENCE;
        (!is_old).then(|| self.look(now))
    }

    pub fn look(&mut self, now: Duration) -> Proof {
        if self.proof == Proof::Waiting && now.saturating_sub(self.began) >= PATIENCE {
            self.proof = Proof::NotProven;
        }
        self.proof
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_warm_hand_proves_it() {
        let mut trial = Trial::new(21_000, at(0));
        assert_eq!(trial.learn(21_300, at(30)), Proof::Waiting);
        assert_eq!(trial.learn(22_000, at(60)), Proof::Works);
        assert_eq!(trial.learn(5_000, at(900)), Proof::Works, "it stays proven");
    }

    #[test]
    fn a_sensor_that_still_cools_down_can_prove_it_too() {
        let mut trial = Trial::new(25_000, at(0));
        assert_eq!(trial.learn(21_000, at(30)), Proof::Waiting);
        assert_eq!(trial.learn(22_000, at(60)), Proof::Works);
    }

    #[test]
    fn without_a_rise_nothing_is_proven() {
        let mut trial = Trial::new(21_000, at(0));
        assert_eq!(trial.learn(21_999, at(719)), Proof::Waiting);
        assert_eq!(trial.look(at(720)), Proof::NotProven);
        assert_eq!(trial.learn(30_000, at(721)), Proof::NotProven, "too late");
        assert_eq!(trial.shown(at(1439)), Some(Proof::NotProven));
        assert_eq!(trial.shown(at(1440)), None);
    }

    #[test]
    fn the_largest_numbers_do_no_harm() {
        let mut trial = Trial::new(i32::MIN, at(0));
        assert_eq!(trial.learn(i32::MAX, at(1)), Proof::Works);
    }
}
