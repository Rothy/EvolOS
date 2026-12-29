//! Lets no other cell keep the chat busy, however much it sends.

use core::time::Duration;
use evolos_protocol::ROUND;

/// Short enough that nobody feels it.
const LONGEST: Duration = Duration::from_millis(5);

/// What one cell may say before mouse and keyboard are heard again. The rest
/// waits in its channel.
pub struct Turn {
    left: usize,
    end: Duration,
}

impl Turn {
    pub fn begin(now: Duration) -> Turn {
        Turn {
            left: ROUND,
            end: now + LONGEST,
        }
    }

    /// Whether the cell may say one more thing. The first one always counts, so
    /// that everything is heard in the end.
    pub fn goes_on(&mut self, now: Duration) -> bool {
        let is_first = self.left == ROUND;
        let goes_on = is_first || self.left > 0 && now < self.end;
        self.left = self.left.saturating_sub(1);
        goes_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(7);

    fn heard(each: Duration) -> usize {
        let (mut turn, mut now, mut count) = (Turn::begin(START), START, 0);
        while turn.goes_on(now) {
            now += each;
            count += 1;
        }
        count
    }

    #[test]
    fn a_cell_that_costs_much_time_has_a_short_turn() {
        assert_eq!(heard(Duration::ZERO), ROUND);
        assert_eq!(heard(Duration::from_millis(1)), 5);
        assert_eq!(heard(Duration::from_secs(1)), 1);
    }
}
