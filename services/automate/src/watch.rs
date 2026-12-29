//! Watches one value for its purpose and knows when a person has to hear of it.
//! No model takes part, and all times are on the steady clock.

use core::time::Duration;
use evolos_protocol::Watched;

use crate::purpose::{Purpose, is_beyond, is_well};

#[derive(Clone, Debug)]
pub struct Watch {
    purpose: Purpose,
    value: Option<i32>,
    /// When the last value was measured, as far as anybody knows.
    measured: Option<Duration>,
    /// The last sign of life, or since when one is expected.
    alive: Duration,
    beyond: Option<Duration>,
    is_alert: bool,
    away: Option<Duration>,
}

impl Watch {
    pub fn new(purpose: Purpose, now: Duration) -> Self {
        Watch {
            purpose,
            value: None,
            measured: None,
            alive: now,
            beyond: None,
            is_alert: false,
            away: None,
        }
    }

    pub fn purpose(&self) -> &Purpose {
        &self.purpose
    }

    /// It was well once, as somebody else knows.
    pub fn settle(&mut self, has_settled: bool) {
        self.purpose.has_settled |= has_settled;
    }

    pub fn set_quiet(&mut self, is_quiet: bool) {
        self.purpose.is_quiet = is_quiet;
    }

    pub fn value(&self) -> Option<i32> {
        self.value
    }

    /// `measured` is when the value was new, and `None` if nobody knows.
    pub fn learn(&mut self, value: i32, measured: Option<Duration>, now: Duration) {
        // Another EvolOS can have said it, so it may not lie in the future.
        let measured = measured.map(|at| at.min(now));
        if let Some(at) = measured {
            // The same one again is no sign of life.
            if self.measured.is_some_and(|last| at <= last) {
                return;
            }
            self.measured = Some(at);
            self.alive = self.alive.max(at);
        }
        self.value = Some(value);
        let Some(limit) = self.purpose.limit else {
            return;
        };
        if is_well(&limit, value) {
            self.purpose.has_settled = true;
            self.is_alert = false;
        }
        if is_beyond(&limit, value) {
            self.beyond.get_or_insert(measured.unwrap_or(now));
        } else if !self.is_alert {
            self.beyond = None;
        }
    }

    /// Whether EvolOS reaches devices at all. Once it does again, each sensor has
    /// its full time for a new value.
    pub fn reach(&mut self, is_reached: bool, now: Duration) {
        if !is_reached {
            self.away.get_or_insert(now);
        } else if self.away.take().is_some() {
            self.alive = now;
        }
    }

    pub fn state(&mut self, now: Duration) -> Watched {
        if self.purpose.has_settled
            && let (Some(limit), Some(since)) = (self.purpose.limit, self.beyond)
            // Only a value can say it. If none came since then, it is silent.
            && (self.is_alert || self.last(now).saturating_sub(since) >= Duration::from_secs(limit.lasts.into()))
        {
            self.is_alert = true;
            return Watched::Alert { since };
        }
        if let Some(since) = self.away {
            return Watched::Away { since };
        }
        if now.saturating_sub(self.alive) >= self.purpose.silence() {
            let is_unproven = self.value.is_some() && self.measured.is_none();
            return if is_unproven {
                Watched::Unproven
            } else {
                Watched::Silent { since: self.alive }
            };
        }
        match (self.value, self.purpose.limit, self.beyond) {
            (None, ..) => Watched::New,
            (Some(_), None, _) => Watched::Well,
            (Some(_), Some(_), _) if !self.purpose.has_settled => Watched::Settling,
            (Some(_), Some(_), Some(since)) => Watched::Beyond { since },
            (Some(_), Some(_), None) => Watched::Well,
        }
    }

    /// When the last value was measured. Without a time of its own, it counts as
    /// one of now, because an alert too early is better than none.
    fn last(&self, now: Duration) -> Duration {
        self.measured.unwrap_or(now)
    }
}

#[cfg(test)]
mod tests {
    use evolos_protocol::{ThingId, Use};

    use super::*;

    const COLD: i32 = -18_000;
    const WARM: i32 = -5_000;

    fn needs_a_person(watched: Watched) -> bool {
        matches!(watched, Watched::Alert { .. } | Watched::Silent { .. })
    }

    fn at(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    fn watch(what_for: Use, has_settled: bool) -> Watch {
        let sensor = ThingId {
            owner: [1; 16],
            name: "5F:temperature".into(),
        };
        let mut purpose = Purpose::new(sensor, "Board".into(), what_for);
        purpose.has_settled = has_settled;
        Watch::new(purpose, at(0))
    }

    /// One value a minute.
    fn measure(watch: &mut Watch, value: i32, minutes: core::ops::Range<u64>) {
        for minute in minutes {
            watch.learn(value, Some(at(minute)), at(minute));
        }
    }

    #[test]
    fn a_warm_freezer_speaks_up_only_after_it_was_cold() {
        let mut watch = watch(Use::Freezer, false);
        assert_eq!(watch.state(at(0)), Watched::New);
        measure(&mut watch, 21_000, 0..120);
        assert_eq!(watch.state(at(119)), Watched::Settling);
        measure(&mut watch, COLD, 120..130);
        assert_eq!(watch.state(at(129)), Watched::Well);
        measure(&mut watch, WARM, 130..150);
        assert_eq!(watch.state(at(149)), Watched::Beyond { since: at(130) });
        measure(&mut watch, WARM, 150..151);
        assert_eq!(watch.state(at(150)), Watched::Alert { since: at(130) });
    }

    #[test]
    fn a_door_that_was_open_for_a_moment_is_no_reason() {
        let mut watch = watch(Use::Freezer, true);
        for hour in 0..5 {
            measure(&mut watch, WARM, hour * 60..hour * 60 + 19);
            assert!(!needs_a_person(watch.state(at(hour * 60 + 18))));
            measure(&mut watch, COLD, hour * 60 + 19..hour * 60 + 60);
        }
        assert_eq!(watch.state(at(299)), Watched::Well);
    }

    #[test]
    fn an_alert_ends_by_itself_and_does_not_tremble() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, WARM, 0..21);
        assert_eq!(watch.state(at(20)), Watched::Alert { since: at(0) });
        // Below the limit, but not well yet.
        measure(&mut watch, -13_000, 21..30);
        assert_eq!(watch.state(at(29)), Watched::Alert { since: at(0) });
        measure(&mut watch, COLD, 30..31);
        assert_eq!(watch.state(at(30)), Watched::Well);
    }

    #[test]
    fn a_restart_does_not_hide_a_freezer_that_thaws() {
        let mut before = watch(Use::Freezer, false);
        measure(&mut before, COLD, 0..1);
        assert!(before.purpose().has_settled);
        let mut after = watch(Use::Freezer, before.purpose().has_settled);
        measure(&mut after, WARM, 0..21);
        assert!(needs_a_person(after.state(at(20))));
    }

    #[test]
    fn silence_is_noticed_also_before_the_first_value() {
        let mut never = watch(Use::Freezer, false);
        assert_eq!(never.state(at(29)), Watched::New);
        assert_eq!(never.state(at(30)), Watched::Silent { since: at(0) });
        let mut watch = watch(Use::Outside, false);
        measure(&mut watch, 3_000, 0..10);
        assert_eq!(watch.state(at(38)), Watched::Well);
        assert_eq!(watch.state(at(39)), Watched::Silent { since: at(9) });
        measure(&mut watch, 3_000, 40..41);
        assert_eq!(watch.state(at(40)), Watched::Well);
    }

    #[test]
    fn an_old_value_that_comes_again_is_no_sign_of_life() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..=30 {
            watch.learn(COLD, Some(at(0)), at(minute));
        }
        assert_eq!(watch.state(at(30)), Watched::Silent { since: at(0) });
    }

    #[test]
    fn one_warm_value_and_then_nothing_is_silence_and_no_thaw() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, WARM, 0..1);
        assert_eq!(watch.state(at(25)), Watched::Beyond { since: at(0) });
        assert_eq!(watch.state(at(30)), Watched::Silent { since: at(0) });
    }

    #[test]
    fn a_value_without_a_time_is_shown_but_proves_nothing() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..40 {
            watch.learn(COLD, None, at(minute));
        }
        assert_eq!(watch.value(), Some(COLD));
        assert_eq!(watch.state(at(39)), Watched::Unproven);
        for minute in 40..61 {
            watch.learn(WARM, None, at(minute));
        }
        assert_eq!(watch.state(at(60)), Watched::Alert { since: at(40) });
    }

    #[test]
    fn without_any_device_no_sensor_is_to_blame() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, COLD, 0..1);
        watch.reach(false, at(1));
        assert_eq!(watch.state(at(600)), Watched::Away { since: at(1) });
        watch.reach(true, at(600));
        assert_eq!(watch.state(at(629)), Watched::Well);
        assert_eq!(watch.state(at(630)), Watched::Silent { since: at(600) });
    }

    #[test]
    fn a_time_in_the_future_cannot_stop_the_watch() {
        let mut watch = watch(Use::Freezer, true);
        watch.learn(COLD, Some(at(1_000_000)), at(0));
        measure(&mut watch, WARM, 1..22);
        assert_eq!(watch.state(at(21)), Watched::Alert { since: at(1) });
    }

    #[test]
    fn a_room_speaks_up_when_it_is_cold() {
        let mut watch = watch(Use::Room, false);
        measure(&mut watch, 20_000, 0..5);
        measure(&mut watch, 3_000, 5..26);
        assert_eq!(watch.state(at(25)), Watched::Alert { since: at(5) });
    }
}
