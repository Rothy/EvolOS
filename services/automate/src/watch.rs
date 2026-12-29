//! Watches one value for its purpose and knows when a person has to hear of it.
//! No model takes part, and all times are on the steady clock.

use core::time::Duration;

use crate::purpose::Purpose;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing was measured yet, but it is too early to worry.
    New,
    /// It was never well so far, such as a freezer that is still warm. Nobody
    /// wants an alert for a sensor that is still on the table.
    Settling,
    Well,
    /// Beyond the limit, but not for long enough.
    Beyond {
        since: Duration,
    },
    /// A person has to do something.
    Alert {
        since: Duration,
    },
    /// No new value for too long, so the purpose is not kept. A person has to
    /// hear of it.
    Silent {
        since: Duration,
    },
    /// There are values, but nobody knows how old they are.
    Unproven,
    /// EvolOS does not reach any device. That is one cause of its own and says
    /// nothing about this sensor.
    Away,
}

impl State {
    pub fn needs_a_person(self) -> bool {
        matches!(self, State::Alert { .. } | State::Silent { .. })
    }
}

#[derive(Clone, Debug)]
pub struct Watch {
    purpose: Purpose,
    /// It was well once, so it counts from then on. Has to be saved: after a
    /// restart, a freezer that thaws must not look like one that is still warm.
    has_settled: bool,
    value: Option<i32>,
    /// When the last value was measured, as far as anybody knows.
    measured: Option<Duration>,
    /// The last sign of life, or since when one is expected.
    alive: Duration,
    beyond: Option<Duration>,
    is_alert: bool,
    is_away: bool,
}

impl Watch {
    pub fn new(purpose: Purpose, has_settled: bool, now: Duration) -> Self {
        Watch {
            purpose,
            has_settled,
            value: None,
            measured: None,
            alive: now,
            beyond: None,
            is_alert: false,
            is_away: false,
        }
    }

    pub fn purpose(&self) -> &Purpose {
        &self.purpose
    }

    pub fn has_settled(&self) -> bool {
        self.has_settled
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
        if limit.is_well(value) {
            self.has_settled = true;
            self.is_alert = false;
        }
        if limit.is_beyond(value) {
            self.beyond.get_or_insert(measured.unwrap_or(now));
        } else if !self.is_alert {
            self.beyond = None;
        }
    }

    /// Whether EvolOS reaches devices at all. Once it does again, each sensor has
    /// its full time for a new value.
    pub fn reach(&mut self, is_reached: bool, now: Duration) {
        if self.is_away && is_reached {
            self.alive = now;
        }
        self.is_away = !is_reached;
    }

    pub fn state(&mut self, now: Duration) -> State {
        if self.has_settled
            && let (Some(limit), Some(since)) = (self.purpose.limit, self.beyond)
            // Only a value can say it. If none came since then, it is silent.
            && (self.is_alert || self.last(now).saturating_sub(since) >= limit.lasts())
        {
            self.is_alert = true;
            return State::Alert { since };
        }
        if self.is_away {
            return State::Away;
        }
        if now.saturating_sub(self.alive) >= self.purpose.silence() {
            let is_unproven = self.value.is_some() && self.measured.is_none();
            return if is_unproven {
                State::Unproven
            } else {
                State::Silent { since: self.alive }
            };
        }
        match (self.value, self.purpose.limit, self.beyond) {
            (None, ..) => State::New,
            (Some(_), None, _) => State::Well,
            (Some(_), Some(_), _) if !self.has_settled => State::Settling,
            (Some(_), Some(_), Some(since)) => State::Beyond { since },
            (Some(_), Some(_), None) => State::Well,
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
    use evolos_protocol::ThingId;

    use super::*;
    use crate::purpose::Use;

    const COLD: i32 = -18_000;
    const WARM: i32 = -5_000;

    fn at(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    fn watch(what_for: Use, has_settled: bool) -> Watch {
        let sensor = ThingId {
            owner: [1; 16],
            name: "5F:temperature".into(),
        };
        Watch::new(Purpose::new(sensor, what_for), has_settled, at(0))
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
        assert_eq!(watch.state(at(0)), State::New);
        measure(&mut watch, 21_000, 0..120);
        assert_eq!(watch.state(at(119)), State::Settling);
        measure(&mut watch, COLD, 120..130);
        assert_eq!(watch.state(at(129)), State::Well);
        measure(&mut watch, WARM, 130..150);
        assert_eq!(watch.state(at(149)), State::Beyond { since: at(130) });
        measure(&mut watch, WARM, 150..151);
        assert_eq!(watch.state(at(150)), State::Alert { since: at(130) });
    }

    #[test]
    fn a_door_that_was_open_for_a_moment_is_no_reason() {
        let mut watch = watch(Use::Freezer, true);
        for hour in 0..5 {
            measure(&mut watch, WARM, hour * 60..hour * 60 + 19);
            assert!(!watch.state(at(hour * 60 + 18)).needs_a_person());
            measure(&mut watch, COLD, hour * 60 + 19..hour * 60 + 60);
        }
        assert_eq!(watch.state(at(299)), State::Well);
    }

    #[test]
    fn an_alert_ends_by_itself_and_does_not_tremble() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, WARM, 0..21);
        assert_eq!(watch.state(at(20)), State::Alert { since: at(0) });
        // Below the limit, but not well yet.
        measure(&mut watch, -13_000, 21..30);
        assert_eq!(watch.state(at(29)), State::Alert { since: at(0) });
        measure(&mut watch, COLD, 30..31);
        assert_eq!(watch.state(at(30)), State::Well);
    }

    #[test]
    fn a_restart_does_not_hide_a_freezer_that_thaws() {
        let mut before = watch(Use::Freezer, false);
        measure(&mut before, COLD, 0..1);
        assert!(before.has_settled());
        let mut after = watch(Use::Freezer, before.has_settled());
        measure(&mut after, WARM, 0..21);
        assert!(after.state(at(20)).needs_a_person());
    }

    #[test]
    fn silence_is_noticed_also_before_the_first_value() {
        let mut never = watch(Use::Freezer, false);
        assert_eq!(never.state(at(29)), State::New);
        assert_eq!(never.state(at(30)), State::Silent { since: at(0) });
        let mut watch = watch(Use::Outside, false);
        measure(&mut watch, 3_000, 0..10);
        assert_eq!(watch.state(at(38)), State::Well);
        assert_eq!(watch.state(at(39)), State::Silent { since: at(9) });
        measure(&mut watch, 3_000, 40..41);
        assert_eq!(watch.state(at(40)), State::Well);
    }

    #[test]
    fn an_old_value_that_comes_again_is_no_sign_of_life() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..=30 {
            watch.learn(COLD, Some(at(0)), at(minute));
        }
        assert_eq!(watch.state(at(30)), State::Silent { since: at(0) });
    }

    #[test]
    fn one_warm_value_and_then_nothing_is_silence_and_no_thaw() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, WARM, 0..1);
        assert_eq!(watch.state(at(25)), State::Beyond { since: at(0) });
        assert_eq!(watch.state(at(30)), State::Silent { since: at(0) });
    }

    #[test]
    fn a_value_without_a_time_is_shown_but_proves_nothing() {
        let mut watch = watch(Use::Freezer, true);
        for minute in 0..40 {
            watch.learn(COLD, None, at(minute));
        }
        assert_eq!(watch.value(), Some(COLD));
        assert_eq!(watch.state(at(39)), State::Unproven);
        for minute in 40..61 {
            watch.learn(WARM, None, at(minute));
        }
        assert_eq!(watch.state(at(60)), State::Alert { since: at(40) });
    }

    #[test]
    fn without_any_device_no_sensor_is_to_blame() {
        let mut watch = watch(Use::Freezer, true);
        measure(&mut watch, COLD, 0..1);
        watch.reach(false, at(1));
        assert_eq!(watch.state(at(600)), State::Away);
        watch.reach(true, at(600));
        assert_eq!(watch.state(at(629)), State::Well);
        assert_eq!(watch.state(at(630)), State::Silent { since: at(600) });
    }

    #[test]
    fn a_time_in_the_future_cannot_stop_the_watch() {
        let mut watch = watch(Use::Freezer, true);
        watch.learn(COLD, Some(at(1_000_000)), at(0));
        measure(&mut watch, WARM, 1..22);
        assert_eq!(watch.state(at(21)), State::Alert { since: at(1) });
    }

    #[test]
    fn a_room_speaks_up_when_it_is_cold() {
        let mut watch = watch(Use::Room, false);
        measure(&mut watch, 20_000, 0..5);
        measure(&mut watch, 3_000, 5..26);
        assert_eq!(watch.state(at(25)), State::Alert { since: at(5) });
    }
}
