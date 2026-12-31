//! The minutes on the clock of a place, which plans start at. They come in the order of
//! real time, also when summer time leaves some out or brings some twice.

use core::{ops::RangeInclusive, time::Duration};
use evolos_protocol::{EVERY_DAY, MINUTES_OF_DAY};
use evolos_zones::Zone;

const DAY: i64 = MINUTES_OF_DAY as i64;
/// In the far north and south, the sun can stay away for half a year.
const YEAR: i64 = 366;

/// Where a person is, and when the steady clock began there. Every minute here is counted
/// from 1970: a real one in UTC, a local one on the clock of the place.
#[derive(Clone, Copy)]
pub struct Place {
    /// As in [`evolos_protocol::TimeEvent::Time`].
    pub started: u64,
    pub zone: &'static Zone,
}

impl Place {
    /// The real minute.
    pub fn minute(&self, now: Duration) -> i64 {
        let passed = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
        (self.started.saturating_add(passed) / 60_000) as i64
    }

    /// When a real minute begins, on the steady clock.
    pub fn begins(&self, minute: i64) -> Duration {
        let at = (minute.max(0) as u64).saturating_mul(60_000);
        Duration::from_millis(at.saturating_sub(self.started))
    }

    fn offset(&self, minute: i64) -> i64 {
        let at = (minute.max(0) as u64).saturating_mul(60_000);
        self.zone.local(at).offset_minutes.into()
    }

    pub fn local(&self, minute: i64) -> i64 {
        minute + self.offset(minute)
    }

    /// The local minutes that begin with this real one. Usually, it is one. Those that
    /// summer time leaves out come together with the first one after them.
    pub fn reached(&self, minute: i64) -> RangeInclusive<i64> {
        let last = self.local(minute);
        let first = (self.local(minute - 1) + 1).min(last);
        first..=last
    }

    /// The next real minute with this local time on one of these days. `is_done` says
    /// which days do not count any more.
    pub fn next(
        &self,
        after: i64,
        time: u16,
        days: u8,
        is_done: impl Fn(i64) -> bool,
    ) -> Option<i64> {
        let today = day(self.local(after));
        // When the clock is set back, the local minute can be an earlier one.
        let days = (today - 1..=today + 8).filter(|day| is_on(*day, days) && !is_done(*day));
        let mut minutes = days.flat_map(|day| self.minutes_of(day, time));
        minutes.find(|minute| *minute > after)
    }

    /// The real minute with this local time on this day. If it comes twice, the first one.
    pub fn once(&self, day: u32, time: u16) -> Option<i64> {
        self.minutes_of(day.into(), time).next()
    }

    /// Each real minute with this local time on this day. In autumn, that can be two.
    fn minutes_of(&self, day: i64, time: u16) -> impl Iterator<Item = i64> + use<'_> {
        let local = day * DAY + i64::from(time);
        // No place is a whole day away from UTC, so the clock is set between these at most.
        let (one, other) = (self.offset(local - DAY), self.offset(local + DAY));
        let around = local - one.max(other)..=local - one.min(other);
        around.filter(move |minute| self.reached(*minute).contains(&local))
    }

    /// The real minute that is so many minutes after the sun sets on this day, or rises.
    fn sun(&self, day: i64, sets: bool, after: i16) -> Option<i64> {
        Some(self.zone.sun(day, sets)? + i64::from(after))
    }

    /// The day whose sunset or sunrise brings this real minute, if there is one. That can
    /// be the day before, as the sun can set after midnight.
    pub fn day_by_sun(&self, minute: i64, sets: bool, after: i16) -> Option<i64> {
        let today = day(self.local(minute));
        (today - 1..=today + 1).find(|day| self.sun(*day, sets, after) == Some(minute))
    }

    /// The next one of them, as in [`Place::next`].
    pub fn next_by_sun(
        &self,
        later_than: i64,
        (sets, after, days): (bool, i16, u8),
        is_done: impl Fn(i64) -> bool,
    ) -> Option<i64> {
        if !self.zone.has_sun() {
            return None;
        }
        let today = day(self.local(later_than));
        let mut days = (today - 1..=today + YEAR).filter(|day| is_on(*day, days) && !is_done(*day));
        days.find_map(|day| {
            self.sun(day, sets, after)
                .filter(|minute| *minute > later_than)
        })
    }

    /// Whether it is between the two times of a day now. The first can be the later one.
    pub fn is_between(&self, now: Duration, (from, to): (u16, u16)) -> bool {
        let time = time(self.local(self.minute(now)));
        if from < to {
            (from..to).contains(&time)
        } else {
            time >= from || time < to
        }
    }

    /// When it begins to be between the two, or is not any more.
    pub fn next_edge(&self, after: i64, (from, to): (u16, u16)) -> Option<i64> {
        let edges = [from, to].map(|time| self.next(after, time, EVERY_DAY, |_| false));
        edges.into_iter().flatten().min()
    }
}

/// The day of a local minute, counted from 1970.
pub fn day(local: i64) -> i64 {
    local.div_euclid(DAY)
}

/// The minute of its day.
pub fn time(local: i64) -> u16 {
    local.rem_euclid(DAY) as u16
}

/// Bit 0 is Monday, and the first day of 1970 was a Thursday.
pub fn is_on(day: i64, days: u8) -> bool {
    days >> (day + 3).rem_euclid(7) & 1 == 1
}

#[cfg(test)]
mod tests {
    use evolos_protocol::WORKDAYS;
    use std::vec::Vec;

    use super::*;

    /// 28 March 2027, 01:00 UTC. In Berlin, 02:00 becomes 03:00.
    const SPRING: i64 = 1_806_195_600 / 60;
    /// 31 October 2027, 01:00 UTC. In Berlin, 03:00 becomes 02:00.
    const AUTUMN: i64 = 1_824_944_400 / 60;

    fn berlin() -> Place {
        Place {
            started: 0,
            zone: evolos_zones::find("Europe/Berlin").unwrap(),
        }
    }

    fn times(minutes: RangeInclusive<i64>) -> Vec<u16> {
        times_of(minutes).collect()
    }

    fn times_of(minutes: RangeInclusive<i64>) -> impl Iterator<Item = u16> {
        minutes.map(time)
    }

    #[test]
    fn minutes_that_are_left_out_come_right_after_the_jump() {
        let place = berlin();
        assert_eq!(times(place.reached(SPRING - 1)), [119]);
        let all: Vec<u16> = (120..=180).collect();
        assert_eq!(times(place.reached(SPRING)), all);
        assert_eq!(times(place.reached(SPRING + 1)), [181]);
        assert_eq!(times(place.reached(AUTUMN - 1)), [179]);
        assert_eq!(times(place.reached(AUTUMN)), [120], "once more");
    }

    #[test]
    fn the_next_time_is_the_first_one_that_comes() {
        let place = berlin();
        let next = |after, time| place.next(after, time, EVERY_DAY, |_| false);
        assert_eq!(next(SPRING - 60, 150), Some(SPRING), "it is left out");
        assert_eq!(next(SPRING - 60, 180), Some(SPRING));
        assert_eq!(next(SPRING, 150), Some(SPRING + 24 * 60 - 30));
        assert_eq!(next(AUTUMN - 60, 150), Some(AUTUMN - 30));
        assert_eq!(next(AUTUMN - 30, 150), Some(AUTUMN + 30), "it comes twice");
        let today = day(place.local(AUTUMN));
        let tomorrow = place.next(AUTUMN - 30, 150, EVERY_DAY, |day| day == today);
        assert_eq!(tomorrow, Some(AUTUMN + 30 + 24 * 60));
        // Both are Sundays.
        let monday = place.next(SPRING, 0, WORKDAYS, |_| false).unwrap();
        assert_eq!(place.zone.local(monday as u64 * 60_000).weekday, 0);
        assert_eq!(place.next(SPRING, 0, WORKDAYS, |_| true), None);
    }

    /// Compared with a look at every minute, over both changes.
    #[test]
    fn no_next_time_is_missed() {
        let place = berlin();
        for around in [SPRING, AUTUMN] {
            for time in [0, 119, 120, 121, 179, 180, 181, 1439] {
                for after in (around - 300..around + 300).step_by(7) {
                    let is_it = |minute: &i64| {
                        times_of(place.reached(*minute)).any(|reached| reached == time)
                    };
                    let expected = (after + 1..).find(is_it);
                    let next = place.next(after, time, EVERY_DAY, |_| false);
                    assert_eq!(next, expected, "{time} after {}", after - around);
                }
            }
        }
    }

    /// Compared with a look at every minute.
    #[test]
    fn no_sunset_is_missed() {
        let at = |name| Place {
            started: 0,
            zone: evolos_zones::find(name).unwrap(),
        };
        // 20 June 2027. In Reykjavik, the sun sets after midnight then.
        let june = 1_813_449_600 / 60;
        for place in [at("Europe/Berlin"), at("Atlantic/Reykjavik")] {
            for around in [SPRING, june, AUTUMN] {
                for (sets, after) in [(false, 0), (true, 0), (false, -180), (true, 180)] {
                    let days = |minute| place.day_by_sun(minute, sets, after);
                    let all = (around - 2 * DAY..around + 3 * DAY).filter_map(|minute| {
                        let day = days(minute)?;
                        Some((minute, day))
                    });
                    let all: Vec<(i64, i64)> = all.collect();
                    assert!((4..=6).contains(&all.len()), "once a day: {all:?}");
                    assert!(all.windows(2).all(|two| two[0].1 + 1 == two[1].1));
                    for two in all.windows(2) {
                        let next = |later_than, is_done: &dyn Fn(i64) -> bool| {
                            place.next_by_sun(later_than, (sets, after, EVERY_DAY), is_done)
                        };
                        assert_eq!(next(two[0].0 - 1, &|_| false), Some(two[0].0));
                        assert_eq!(next(two[0].0, &|_| false), Some(two[1].0));
                        let done = |day| day == two[0].1;
                        assert_eq!(next(two[0].0 - 1, &done), Some(two[1].0));
                    }
                }
            }
        }
    }

    #[test]
    fn the_sun_comes_back_after_the_winter() {
        let troll = Place {
            started: 0,
            zone: evolos_zones::find("Antarctica/Troll").unwrap(),
        };
        // 21 June 2027.
        let winter = 1_813_536_000 / 60;
        let next = troll.next_by_sun(winter, (false, 0, EVERY_DAY), |_| false);
        let days = (next.unwrap() - winter) / DAY;
        assert!((20..60).contains(&days), "{days}");
        let utc = Place {
            started: 0,
            zone: evolos_zones::find("UTC").unwrap(),
        };
        let next = utc.next_by_sun(winter, (false, 0, EVERY_DAY), |_| false);
        assert_eq!(next, None, "it has no city");
    }

    #[test]
    fn between_goes_over_midnight() {
        let place = berlin();
        // 22:00 in winter, in the night before the change.
        let at = |minutes: i64| place.begins(SPRING - 4 * 60 + minutes);
        assert!(place.is_between(at(0), (22 * 60, 6 * 60)));
        assert!(!place.is_between(at(-1), (22 * 60, 6 * 60)));
        assert!(place.is_between(at(180), (22 * 60, 6 * 60)));
        assert!(!place.is_between(at(0), (6 * 60, 22 * 60)));
        assert!(place.is_between(at(-1), (6 * 60, 22 * 60)));
        let edge = place.next_edge(SPRING - 4 * 60, (22 * 60, 6 * 60));
        assert_eq!(edge, Some(SPRING + 3 * 60), "06:00 in summer");
    }
}
