//! Watches one value for its purpose and knows when a person has to hear of it.
//! No model takes part, and all times are on the steady clock.

use core::time::Duration;
use evolos_protocol::{Limit, Watched};

use crate::purpose::{Purpose, is_beyond, is_well};

/// So long a value has to be on the right side of the limit before the time beyond it
/// begins anew. One value there is not the end of it.
const RECOVERY: u32 = 2;

#[derive(Clone, Debug)]
pub struct Watch {
    purpose: Purpose,
    value: Option<i32>,
    /// When the last value was measured, as far as anybody knows.
    measured: Option<Duration>,
    /// The newest time that came with a value, as it was said.
    newest: Option<Duration>,
    /// The last sign of life, or since when one is expected.
    alive: Duration,
    /// Since when it is for this.
    began: Duration,
    beyond: Option<Duration>,
    /// Since when it is on the right side again, but not well yet.
    recovers: Option<Duration>,
    is_alert: bool,
    away: Option<Duration>,
    /// How long nothing was reached since the last sign of life.
    was_away: Duration,
}

impl Watch {
    pub fn new(purpose: Purpose, now: Duration) -> Self {
        Watch {
            purpose,
            value: None,
            measured: None,
            newest: None,
            alive: now,
            began: now,
            beyond: None,
            recovers: None,
            is_alert: false,
            away: None,
            was_away: Duration::ZERO,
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

    /// Its device is there again, and gets its full time for a new value.
    pub fn renew(&mut self, now: Duration) {
        (self.alive, self.was_away) = (now, Duration::ZERO);
    }

    /// `measured` is when the value was new, and `None` if nobody knows. Returns
    /// whether it counts, because an older one does not.
    pub fn learn(&mut self, value: i32, measured: Option<Duration>, now: Duration) -> bool {
        if measured.is_some() {
            // The same one again is no sign of life.
            if measured <= self.newest {
                return false;
            }
            self.newest = measured;
        }
        // Another EvolOS can have said it, so it may not lie in the future.
        self.measured = measured.map(|at| at.min(now));
        if let Some(at) = self.measured.filter(|at| *at >= self.alive) {
            self.renew(at);
        }
        self.value = Some(value);
        let Some(limit) = self.purpose.limit else {
            return true;
        };
        let at = self.measured.unwrap_or(now);
        if is_beyond(&limit, value) {
            self.beyond.get_or_insert(at);
            self.recovers = None;
            return true;
        }
        self.purpose.has_settled = true;
        if is_well(&limit, value) {
            (self.beyond, self.recovers, self.is_alert) = (None, None, false);
        } else if self.beyond.is_some() && !self.is_alert {
            let since = *self.recovers.get_or_insert(at);
            let enough = Duration::from_secs((limit.lasts / RECOVERY).into());
            if at.saturating_sub(since) >= enough {
                (self.beyond, self.recovers) = (None, None);
            }
        }
        true
    }

    /// Whether EvolOS reaches devices at all. The time without any does not count
    /// against a sensor.
    pub fn reach(&mut self, is_reached: bool, now: Duration) {
        if !is_reached {
            self.away.get_or_insert(now);
        } else if let Some(since) = self.away.take() {
            self.was_away += now.saturating_sub(since.max(self.alive));
        }
    }

    pub fn state(&mut self, now: Duration) -> Watched {
        if self.purpose.has_settled
            && let (Some(limit), Some(since)) = (self.purpose.limit, self.beyond)
            // Only a value can say it. If none came since then, it is silent.
            && (self.is_alert || self.lasts(&limit, since, now))
        {
            self.is_alert = true;
            return Watched::Alert { since };
        }
        if let Some(since) = self.away {
            return Watched::Away { since };
        }
        if now.saturating_sub(self.alive + self.was_away) >= self.purpose.silence() {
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
            (Some(_), Some(_), _) if !self.purpose.has_settled => {
                Watched::Settling { since: self.began }
            }
            (Some(_), Some(_), Some(since)) => Watched::Beyond { since },
            (Some(_), Some(_), None) => Watched::Well,
        }
    }

    /// Without a time of its own, the last value counts as one of now, because an
    /// alert too early is better than none.
    fn lasts(&self, limit: &Limit, since: Duration, now: Duration) -> bool {
        let last = self.measured.unwrap_or(now);
        let long = last.saturating_sub(since) >= Duration::from_secs(limit.lasts.into());
        long && self.value.is_some_and(|value| is_beyond(limit, value))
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
        assert_eq!(watch.state(at(119)), Watched::Settling { since: at(0) });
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
        // One minute before that, and 29 after it.
        assert_eq!(watch.state(at(628)), Watched::Well);
        assert_eq!(watch.state(at(629)), Watched::Silent { since: at(0) });
    }

    #[test]
    fn a_line_that_breaks_again_and_again_does_not_hide_a_dead_sensor() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, COLD, 0..1);
        for round in 1..4 {
            watch.reach(false, at(round * 10));
            watch.reach(true, at(round * 10 + 1));
        }
        assert_eq!(watch.state(at(32)), Watched::Well);
        assert_eq!(watch.state(at(33)), Watched::Silent { since: at(0) });
    }

    #[test]
    fn one_value_at_the_limit_is_not_the_end_of_a_thaw() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..21 {
            let value = if minute % 10 == 9 { -12_000 } else { WARM };
            measure(&mut watch, value, minute..minute + 1);
        }
        assert_eq!(watch.state(at(20)), Watched::Alert { since: at(0) });
    }

    #[test]
    fn a_door_that_was_open_long_ago_does_not_count() {
        let mut watch = watch(Use::Fridge, true);
        measure(&mut watch, 11_000, 0..5);
        // Never well, but all right for hours.
        measure(&mut watch, 9_000, 5..200);
        assert_eq!(watch.state(at(199)), Watched::Well);
        measure(&mut watch, 11_000, 200..205);
        assert_eq!(watch.state(at(204)), Watched::Beyond { since: at(200) });
    }

    #[test]
    fn a_freezer_that_is_only_just_cold_is_watched_too() {
        let mut watch = watch(Use::Freezer, false);
        measure(&mut watch, -13_900, 0..600);
        measure(&mut watch, 15_000, 600..621);
        assert_eq!(watch.state(at(620)), Watched::Alert { since: at(600) });
    }

    #[test]
    fn values_that_lost_their_time_can_still_be_an_alert() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, COLD, 0..1);
        for minute in 1..=21 {
            watch.learn(WARM, None, at(minute));
        }
        assert_eq!(watch.state(at(21)), Watched::Alert { since: at(1) });
    }

    #[test]
    fn a_time_in_the_future_cannot_stop_the_watch() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..=30 {
            watch.learn(COLD, Some(at(1_000_000)), at(minute));
        }
        // The same one again, and none that is newer.
        assert_eq!(watch.state(at(30)), Watched::Silent { since: at(0) });
    }

    #[test]
    fn a_room_speaks_up_when_it_is_cold() {
        let mut watch = watch(Use::Room, false);
        measure(&mut watch, 20_000, 0..5);
        measure(&mut watch, 3_000, 5..26);
        assert_eq!(watch.state(at(25)), Watched::Alert { since: at(5) });
    }
}
