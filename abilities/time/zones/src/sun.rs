//! When the sun rises and sets. It follows the [approximate coordinates of the sun][1] from
//! the US Naval Observatory, which are good enough for a minute until the year 2200.
//!
//! [1]: https://aa.usno.navy.mil/faq/sun_approx

use core::f64::consts::PI;
use libm::{acos, asin, atan2, cos, round, sin};

use crate::Zone;

/// Minutes.
const DAY: i64 = 24 * 60;
/// Noon of 1 January 2000 in UTC, in minutes since 1970.
const EPOCH: f64 = 15_778_800.0;
/// Degrees. The upper edge of the sun counts, and the air lifts it a little.
const HORIZON: f64 = -0.833;
/// Minutes in which the sky turns by one degree.
const DEGREE: f64 = 4.0;

/// Where the sun stands.
struct Sky {
    /// Its height above the equator, in radians.
    height: f64,
    /// Minutes that a sundial is ahead of a clock.
    ahead: f64,
}

fn radians(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// At a minute since 1970.
fn sky(minute: f64) -> Sky {
    let days = (minute - EPOCH) / DAY as f64;
    let round_way = radians(357.529 + 0.985_600_28 * days);
    let mean = 280.459 + 0.985_647_36 * days;
    let along = radians(mean + 1.915 * sin(round_way) + 0.020 * sin(2.0 * round_way));
    let tilt = radians(23.439 - 0.000_000_36 * days);
    let right = atan2(cos(tilt) * sin(along), cos(along)) * 180.0 / PI;
    let ahead = mean - right;
    Sky {
        height: asin(sin(tilt) * sin(along)),
        ahead: DEGREE * (ahead - 360.0 * round(ahead / 360.0)),
    }
}

impl Zone {
    /// When the sun rises or sets in the city of the zone, on a day of its calendar that is
    /// counted from 1970. It is a minute since 1970 in UTC. In the far north, the sun can
    /// set after midnight, and that still belongs to the day before. `None` if it does not
    /// happen on this day, or if the zone has no city.
    pub fn sun(&self, day: i64, sets: bool) -> Option<i64> {
        let (north, east) = self.city_at?;
        let (north, east) = (f64::from(north) / 60.0, f64::from(east) / 60.0);
        let noon = day.checked_mul(DAY)?.checked_add(DAY / 2)?;
        let offset = self.offset(noon.checked_mul(60)?);
        let on_the_clock = (noon - i64::from(offset)) as f64;
        // By the sun it is noon at another time, but on the same day also at the date line.
        let by_the_sun = |ahead: f64| {
            let noon = (DAY / 2) as f64 - DEGREE * east - ahead;
            noon + DAY as f64 * round((on_the_clock - noon) / DAY as f64)
        };
        let north = radians(north);
        let mut at = on_the_clock;
        // The sun moves on until it sets, so the first result only leads to the next.
        for _ in 0..4 {
            let sky = sky(at);
            let turn = (sin(radians(HORIZON)) - sin(north) * sin(sky.height))
                / (cos(north) * cos(sky.height));
            if !(-1.0..=1.0).contains(&turn) {
                return None;
            }
            let half = DEGREE * acos(turn) * 180.0 / PI;
            at = by_the_sun(sky.ahead) + if sets { half } else { -half };
        }
        Some(round(at) as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ZONES, days, find};
    use alloc::string::String;

    /// On the clock of the place, and `+1` if it is after midnight.
    fn shown(name: &str, (year, month, day): (i64, u8, i64), sets: bool) -> Option<(i64, String)> {
        let zone = find(name).unwrap();
        let day = days(year, month) + day - 1;
        let minute = zone.sun(day, sets)?;
        let local = zone.local(minute as u64 * 60_000);
        let after = days(local.year.into(), local.month) + i64::from(local.day) - 1 - day;
        Some((after, local.time(false)))
    }

    /// What `https://aa.usno.navy.mil/api/rstt/oneday` of the US Naval Observatory says,
    /// read on 31 December 2026. It calculates with a more exact model.
    #[test]
    fn the_sun_rises_and_sets_when_the_naval_observatory_says() {
        for (name, date, rises, sets) in [
            ("Europe/Berlin", (2026, 12, 31), "08:17", (0, "16:02")),
            ("Europe/Berlin", (2027, 1, 1), "08:17", (0, "16:03")),
            // Around these days, half a day too much in the calculation is a whole minute.
            ("Europe/Berlin", (2027, 3, 28), "06:51", (0, "19:33")),
            ("Europe/Berlin", (2027, 6, 21), "04:43", (0, "21:33")),
            ("Atlantic/Reykjavik", (2027, 6, 20), "02:55", (1, "00:03")),
            ("Atlantic/Reykjavik", (2026, 12, 21), "11:22", (0, "15:29")),
            ("Pacific/Kiritimati", (2027, 1, 1), "06:32", (0, "18:33")),
            ("Australia/Sydney", (2027, 1, 1), "05:47", (0, "20:09")),
            ("America/New_York", (2030, 10, 5), "06:57", (0, "18:31")),
            ("Asia/Kolkata", (2037, 2, 10), "06:11", (0, "17:30")),
        ] {
            for (is_set, expected) in [(false, (0, rises)), (true, sets)] {
                let (after, time) = shown(name, date, is_set).unwrap();
                assert_eq!((after, time.as_str()), expected, "{name} {date:?}");
            }
        }
    }

    #[test]
    fn where_the_sun_does_not_rise_nothing_happens() {
        for sets in [false, true] {
            assert_eq!(shown("Antarctica/Troll", (2027, 6, 21), sets), None);
            assert_eq!(shown("Antarctica/Troll", (2026, 12, 21), sets), None);
            assert!(shown("Antarctica/Troll", (2027, 3, 21), sets).is_some());
            assert_eq!(shown("UTC", (2027, 3, 21), sets), None);
        }
        assert!(
            ZONES
                .iter()
                .all(|zone| zone.has_sun() == (zone.name != "UTC"))
        );
    }

    #[test]
    fn it_rises_and_sets_once_on_each_day_everywhere() {
        let first = days(2026, 11);
        for zone in ZONES.iter().filter(|zone| zone.has_sun()) {
            let mut before: Option<(i64, i64)> = None;
            for day in first..first + 2 * 366 {
                let both = zone.sun(day, false).zip(zone.sun(day, true));
                let Some((rises, sets)) = both else {
                    assert_eq!(zone.name, "Antarctica/Troll");
                    before = None;
                    continue;
                };
                assert!((1..DAY).contains(&(sets - rises)), "{} {day}", zone.name);
                let noon = zone.local(((rises + sets) / 2) as u64 * 60_000);
                let noon = days(noon.year.into(), noon.month) + i64::from(noon.day) - 1;
                assert_eq!(noon, day, "{}", zone.name);
                if let Some((risen, set)) = before {
                    // Close to the pole, a day becomes much longer than the one before.
                    let most = if zone.name == "Antarctica/Troll" {
                        180
                    } else {
                        30
                    };
                    for apart in [rises - risen, sets - set] {
                        assert!((apart - DAY).abs() <= most, "{} {day}: {apart}", zone.name);
                    }
                }
                before = Some((rises, sets));
            }
        }
    }

    #[test]
    fn strange_days_do_no_harm() {
        let berlin = find("Europe/Berlin").unwrap();
        for day in [i64::MIN, -1_000_000, -1, 0, 100_000, 10_000_000, i64::MAX] {
            for sets in [false, true] {
                berlin.sun(day, sets);
            }
        }
    }
}
