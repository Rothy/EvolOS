//! Decides when a cell that ended may start again.

use core::time::Duration;

/// A cell that ran for this long works again.
const PERIOD: Duration = Duration::from_secs(60);
const FIRST_DELAY: Duration = Duration::from_millis(200);
const TOO_MANY: u32 = 6;

pub struct Policy {
    longest_delay: Duration,
    in_a_row: u32,
    last_start: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Next {
    /// When to start again. There is always a next time, because a PC without
    /// a keyboard driver cannot even be told to try again.
    pub again: Duration,
    /// It ended so often in a row that the user should know.
    pub too_often: bool,
}

impl Policy {
    pub const CRASHES: Policy = Policy::new(Duration::from_secs(300));
    /// Nobody waits long for something they asked for.
    pub const REQUESTS: Policy = Policy::new(Duration::from_secs(3));

    const fn new(longest_delay: Duration) -> Policy {
        Policy {
            longest_delay,
            in_a_row: 0,
            last_start: Duration::ZERO,
        }
    }

    pub fn started(&mut self, now: Duration) {
        self.last_start = now;
    }

    /// Each end within a minute after the start doubles the delay.
    pub fn ended(&mut self, now: Duration) -> Next {
        if now.saturating_sub(self.last_start) >= PERIOD {
            self.in_a_row = 0;
        }
        let delay = FIRST_DELAY * (1 << self.in_a_row.min(16));
        self.in_a_row = self.in_a_row.saturating_add(1);
        Next {
            again: now + delay.min(self.longest_delay),
            too_often: self.in_a_row >= TOO_MANY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_but_never_end() {
        let mut policy = Policy::CRASHES;
        let mut now = Duration::from_secs(1);
        for (nth, delay) in [200, 400, 800, 1600, 3200, 6400, 12800].iter().enumerate() {
            let next = policy.ended(now);
            assert_eq!((next.again - now).as_millis(), *delay);
            assert_eq!(next.too_often, nth >= 5);
            now = next.again;
            policy.started(now);
        }
        for _ in 0..100 {
            let next = policy.ended(now);
            assert!(next.too_often && next.again - now <= policy.longest_delay);
            now = next.again;
            policy.started(now);
        }
        assert_eq!(policy.ended(now).again - now, policy.longest_delay);
    }

    #[test]
    fn rare_crashes_are_forgiven() {
        let mut policy = Policy::CRASHES;
        let mut now = Duration::ZERO;
        for _ in 0..100 {
            now += PERIOD;
            let next = policy.ended(now);
            assert_eq!(next.again, now + FIRST_DELAY);
            assert!(!next.too_often);
            now = next.again;
            policy.started(now);
        }
    }

    #[test]
    fn only_the_time_after_the_real_start_counts() {
        let mut policy = Policy::CRASHES;
        policy.ended(PERIOD);
        let late = 10 * PERIOD;
        policy.started(late);
        let end = late + FIRST_DELAY;
        assert_eq!(policy.ended(end).again, end + 2 * FIRST_DELAY);
    }

    #[test]
    fn requests_never_wait_long() {
        let mut policy = Policy::REQUESTS;
        for _ in 0..100 {
            let next = policy.ended(PERIOD);
            assert!(next.again <= PERIOD + Duration::from_secs(3));
            policy.started(next.again);
        }
    }
}
