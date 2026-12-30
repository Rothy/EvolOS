//! Whether somebody uses mouse or keyboard at this computer. That person goes before
//! everybody who operates it from another one: docs/adr/0073-operate-another-evolos.md

use core::time::Duration;

/// So long the hand stays after the last thing that it did.
const STAYS: Duration = Duration::from_secs(2);
/// A mouse that somebody only knocks against moves less than this many points.
const TREMBLES: i64 = 40;
/// After so long without a movement, the next one begins anew.
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Here {
    /// Zero before the first time.
    until: Duration,
    /// From where the mouse began to where it is now.
    way: (i64, i64),
    moved: Duration,
}

impl Here {
    /// A key, a button or the wheel.
    pub fn touch(&mut self, now: Duration) {
        self.until = now + STAYS;
        self.way = (0, 0);
    }

    /// The mouse moved by this many points. Returns whether that was a hand.
    pub fn moves(&mut self, (x, y): (i32, i32), now: Duration) -> bool {
        if (x, y) == (0, 0) {
            return false;
        }
        if now.saturating_sub(self.moved) >= PAUSE {
            self.way = (0, 0);
        }
        self.moved = now;
        self.way = (self.way.0 + i64::from(x), self.way.1 + i64::from(y));
        let is_far = self.way.0.pow(2) + self.way.1.pow(2) > TREMBLES.pow(2);
        if is_far {
            self.touch(now);
        }
        is_far
    }

    /// Without looking at buttons that are still down.
    pub fn is_here(&self, now: Duration) -> bool {
        now < self.until
    }

    /// How long it still stays.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        self.is_here(now).then(|| self.until - now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn it_stays_for_two_seconds() {
        let mut here = Here::default();
        assert!(!here.is_here(at(0)) && here.rest(at(0)).is_none());
        here.touch(at(500));
        assert!(here.is_here(at(2499)) && !here.is_here(at(2500)));
        assert_eq!(here.rest(at(2000)), Some(at(500)));
        assert_eq!(here.rest(at(2500)), None);
    }

    #[test]
    fn a_mouse_that_only_trembles_is_no_hand() {
        let mut here = Here::default();
        for round in 0..1000 {
            let step = if round % 2 == 0 { 30 } else { -30 };
            assert!(!here.moves((step, -step / 2), at(20 * round)), "{round}");
        }
        assert!(!here.is_here(at(20_000)));
    }

    #[test]
    fn more_than_forty_points_are_a_hand_also_in_small_steps() {
        let mut here = Here::default();
        assert!(!here.moves((40, 0), at(5000)) && here.moves((1, 0), at(5500)));
        let mut here = Here::default();
        assert!((1..=40).all(|step| !here.moves((0, -1), at(step * 20))));
        assert!(here.moves((0, -1), at(820)));
        assert!(!here.moves((0, -40), at(840)), "it begins anew");
        // Neither one direction alone, but both together.
        let mut here = Here::default();
        assert!(!here.moves((28, 28), at(0)) && here.moves((1, 1), at(0)));
    }

    #[test]
    fn a_pause_forgets_the_way() {
        let mut here = Here::default();
        for second in 1..20 {
            assert!(!here.moves((40, 0), at(second * 1000)));
            // A mouse that only says where it is does not move.
            assert!(!here.moves((0, 0), at(second * 1000 + 999)));
        }
        assert!(here.moves((40, 0), at(19_999)));
    }
}
