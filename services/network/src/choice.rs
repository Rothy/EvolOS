//! Decides which line new connections take first. A line that comes and goes
//! has to prove itself before it is preferred again.

use alloc::vec::Vec;
use core::{cmp::Reverse, time::Duration};

/// After its first loss, a line has to work for this long. Each further loss
/// doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(10);
const LONGEST_WAIT: Duration = Duration::from_secs(300);
/// Losses are forgotten after this time without another one.
const FORGET: Duration = Duration::from_secs(600);
const MOST: usize = 8;

/// The number of a card, which stays when its driver starts again.
pub type Card = [u8; 6];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    Nothing,
    Cable,
    /// Has an address.
    Network,
    Internet,
}

#[derive(Clone, Copy)]
pub struct Candidate {
    pub card: Card,
    pub reach: Reach,
    /// A connection into the internet just failed there.
    pub is_doubted: bool,
    /// In megabits per second.
    pub speed: Option<u32>,
}

impl Candidate {
    fn usable_reach(&self) -> Reach {
        match self.is_doubted {
            true => self.reach.min(Reach::Network),
            false => self.reach,
        }
    }
}

struct Past {
    card: Card,
    reach: Reach,
    since: Duration,
    losses: u32,
}

impl Past {
    fn is_steady(&self, now: Duration) -> bool {
        let wait = match self.losses {
            0 => Duration::ZERO,
            losses => (FIRST_WAIT * (1 << (losses - 1).min(8))).min(LONGEST_WAIT),
        };
        now >= self.since + wait
    }
}

#[derive(Default)]
pub struct Choice {
    preferred: Option<Card>,
    past: Vec<Past>,
}

impl Choice {
    /// Call it whenever something may have changed.
    pub fn update(&mut self, all: &[Candidate], now: Duration) {
        self.remember(all, now);
        let Some(reach) = all.iter().map(Candidate::usable_reach).max() else {
            self.preferred = None;
            return;
        };
        let best = all
            .iter()
            .filter(|one| one.usable_reach() == reach)
            .min_by_key(|one| self.rank(one, now));
        let best = best.expect("somebody reaches the most");
        let current = all.iter().find(|one| self.preferred == Some(one.card));
        let stays = current.is_some_and(|current| {
            let is_worth_it = best.speed
                > current
                    .speed
                    .map(|speed| speed.saturating_mul(2).saturating_sub(1));
            current.usable_reach() == reach && !(is_worth_it && self.is_steady(best.card, now))
        });
        if !stays {
            self.preferred = Some(best.card);
        }
    }

    /// Places in the list, the best one first.
    pub fn order(&self, all: &[Candidate], now: Duration) -> Vec<usize> {
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|&place| {
            let one = &all[place];
            let is_preferred = self.preferred == Some(one.card);
            (!is_preferred, self.rank(one, now))
        });
        order
    }

    /// The smallest one is the best.
    fn rank(&self, one: &Candidate, now: Duration) -> impl Ord + use<> {
        let is_steady = self.is_steady(one.card, now);
        let good = (one.usable_reach(), is_steady, one.speed);
        (Reverse(good), one.card)
    }

    fn is_steady(&self, card: Card, now: Duration) -> bool {
        let past = self.past.iter().find(|past| past.card == card);
        past.is_none_or(|past| past.is_steady(now))
    }

    fn remember(&mut self, all: &[Candidate], now: Duration) {
        for past in &mut self.past {
            let one = all.iter().find(|one| one.card == past.card);
            let reach = one.map_or(Reach::Nothing, |one| one.reach);
            if reach == past.reach {
                if now >= past.since + FORGET {
                    past.losses = 0;
                }
                continue;
            }
            past.losses += u32::from(reach < past.reach);
            (past.reach, past.since) = (reach, now);
        }
        for one in all {
            if self.past.iter().all(|past| past.card != one.card) {
                if self.past.len() == MOST {
                    self.past.remove(0);
                }
                self.past.push(Past {
                    card: one.card,
                    reach: one.reach,
                    since: now,
                    losses: 0,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Card = [2, 0, 0, 0, 0, 0xA];
    const B: Card = [2, 0, 0, 0, 0, 0xB];

    fn line(card: Card, reach: Reach, speed: impl Into<Option<u32>>) -> Candidate {
        Candidate {
            card,
            reach,
            is_doubted: false,
            speed: speed.into(),
        }
    }

    #[derive(Default)]
    struct Test {
        choice: Choice,
        now: Duration,
    }

    impl Test {
        /// Who is first after so many seconds.
        fn after(&mut self, seconds: u64, all: &[Candidate]) -> Card {
            for _ in 0..=seconds {
                self.choice.update(all, self.now);
                self.now += Duration::from_secs(1);
            }
            all[self.choice.order(all, self.now)[0]].card
        }
    }

    use Reach::{Cable, Internet, Network, Nothing};

    #[test]
    fn the_internet_counts_more_than_speed() {
        let mut test = Test::default();
        let all = [line(A, Network, 10_000), line(B, Internet, 10)];
        assert_eq!(test.after(0, &all), B);
        let all = [line(A, Internet, 10_000), line(B, Internet, 10)];
        assert_eq!(test.after(0, &all), A);
    }

    #[test]
    fn equal_lines_never_swap() {
        for (first, second) in [(A, B), (B, A)] {
            let mut test = Test::default();
            assert_eq!(test.after(5, &[line(first, Internet, 1000)]), first);
            let all = [line(second, Internet, 1000), line(first, Internet, 1000)];
            assert_eq!(test.after(2000, &all), first);
            // A speed that changes a little moves nothing either.
            let all = [line(second, Internet, 1900), line(first, Internet, 1000)];
            assert_eq!(test.after(2000, &all), first);
            let all = [line(second, Internet, 2000), line(first, Internet, 1000)];
            assert_eq!(test.after(0, &all), second);
            let all = [line(second, Internet, 1100), line(first, Internet, 2100)];
            assert_eq!(test.after(2000, &all), second);
        }
    }

    #[test]
    fn a_known_speed_beats_an_unknown_one() {
        let mut test = Test::default();
        assert_eq!(test.after(5, &[line(A, Internet, None)]), A);
        let all = [line(A, Internet, None), line(B, Internet, None)];
        assert_eq!(test.after(2000, &all), A);
        let all = [line(A, Internet, None), line(B, Internet, 100)];
        assert_eq!(test.after(0, &all), B);
        let all = [line(A, Internet, None), line(B, Internet, 0)];
        assert_eq!(test.after(2000, &all), B);
    }

    #[test]
    fn a_line_that_comes_and_goes_waits_longer_each_time() {
        let mut test = Test::default();
        let up = [line(A, Internet, 1000), line(B, Internet, 100)];
        let down = [line(A, Nothing, None), line(B, Internet, 100)];
        assert_eq!(test.after(5, &up), A);
        for wait in [10, 20, 40, 80, 160, 300, 300] {
            assert_eq!(test.after(0, &down), B, "at once");
            assert_eq!(test.after(wait - 2, &up), B, "{wait}");
            assert_eq!(test.after(3, &up), A, "{wait}");
        }
        test.after(700, &up);
        assert_eq!(test.after(0, &down), B);
        assert_eq!(test.after(12, &up), A, "forgotten");
    }

    #[test]
    fn a_flapping_line_moves_nothing() {
        let mut test = Test::default();
        let up = [line(A, Internet, 1000), line(B, Internet, 100)];
        let down = [line(A, Cable, 1000), line(B, Internet, 100)];
        test.after(5, &up);
        let mut moves = 0;
        let mut before = A;
        for round in 0..300 {
            let all = if round % 2 == 0 { &down } else { &up };
            let first = test.after(3, all);
            moves += u32::from(first != before);
            before = first;
        }
        assert_eq!(moves, 1);
        assert_eq!(before, B);
    }

    #[test]
    fn a_short_doubt_is_no_loss() {
        let mut test = Test::default();
        let good = [line(A, Internet, 1000), line(B, Internet, 100)];
        let mut doubted = good;
        doubted[0].is_doubted = true;
        assert_eq!(test.after(5, &good), A);
        assert_eq!(test.after(5, &doubted), B);
        assert_eq!(test.after(0, &good), A);
        doubted[1].is_doubted = true;
        assert_eq!(test.after(5, &doubted), A, "the same for both");
    }

    #[test]
    fn a_line_that_vanished_is_remembered() {
        let mut test = Test::default();
        let all = [line(A, Internet, 1000), line(B, Internet, 100)];
        assert_eq!(test.after(5, &all), A);
        assert_eq!(test.after(5, &all[1..]), B);
        assert_eq!(test.after(5, &all), B);
        assert_eq!(test.after(10, &all), A);
        for number in 0..50 {
            test.after(0, &[line([number; 6], Internet, 1)]);
        }
        assert!(test.choice.past.len() <= MOST);
        test.choice.update(&[], test.now);
        assert!(test.choice.order(&[], test.now).is_empty());
    }
}
