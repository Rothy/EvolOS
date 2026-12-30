//! The time in the zone of the user.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{TimeEvent, TimeSource};
use evolos_zones::{Local, MONTHS, WEEKDAYS, ZONES, Zone, search};

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;

/// A moment that is over, as a person here says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    /// With the time, such as "14:05".
    Today(String),
    Yesterday(String),
    /// With the date, such as "24 December 2026", and the time.
    On(String, String),
}

/// What somebody wrote about the time zone.
#[derive(Debug, PartialEq)]
pub enum Wish {
    Use(&'static Zone),
    /// Several zones fit, or none.
    Search(String),
}

#[derive(Clone, Copy)]
pub struct Clock {
    /// When the steady clock began, in milliseconds since 1970 in UTC.
    started: Option<(u64, TimeSource)>,
    /// The steady clock, in milliseconds.
    now: u64,
    pub zone: &'static Zone,
    /// When the user asked the network.
    checked: Option<u64>,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            started: None,
            now: 0,
            zone: &ZONES[0],
            checked: None,
        }
    }
}

impl Clock {
    pub fn tick(&mut self, now: Duration) {
        self.now = now.as_millis().try_into().unwrap_or(u64::MAX);
    }

    pub fn event(&mut self, event: TimeEvent) {
        let TimeEvent::Time { started, source } = event;
        self.started = Some((started, source));
    }

    /// Milliseconds since 1970 in UTC.
    pub fn unix(&self) -> Option<u64> {
        let (started, _) = self.started?;
        Some(started.saturating_add(self.now))
    }

    /// `None` until somebody said what time it is.
    pub fn local(&self) -> Option<Local> {
        self.local_in(self.zone)
    }

    pub fn local_in(&self, zone: &Zone) -> Option<Local> {
        self.unix().map(|unix| zone.local(unix))
    }

    /// Milliseconds since 1970, as a clock on the wall counts them.
    pub fn on_the_wall(&self) -> Option<u64> {
        let (unix, local) = (self.unix()?, self.local()?);
        let offset = i64::from(local.offset_minutes) * MINUTE as i64;
        Some(unix.saturating_add_signed(offset))
    }

    /// When it was, from the seconds since 1970 in UTC.
    pub fn moment(&self, seconds: u64) -> Moment {
        let day = |unix: u64, local: &Local| {
            let offset = i64::from(local.offset_minutes) * MINUTE as i64;
            unix.saturating_add_signed(offset) / DAY
        };
        let unix = seconds.saturating_mul(1000);
        let then = self.zone.local(unix);
        let today = self.unix().zip(self.local());
        let ago = today.map(|(now, local)| day(now, &local).checked_sub(day(unix, &then)));
        let time = then.time(false);
        match ago.flatten() {
            Some(0) => Moment::Today(time),
            Some(1) => Moment::Yesterday(time),
            _ => {
                let month = MONTHS[usize::from(then.month.max(1) - 1) % MONTHS.len()];
                Moment::On(format!("{} {month} {}", then.day, then.year), time)
            }
        }
    }

    pub fn source(&self) -> Option<TimeSource> {
        self.started.map(|(_, source)| source)
    }

    /// Such as "It is 16:04 in Berlin on Thursday, 24 December 2026."
    pub fn sentence(&self) -> Option<String> {
        let local = self.local()?;
        let place = match self.zone.name {
            "UTC" => "UTC".into(),
            _ => format!("in {}", self.zone.city()),
        };
        let (time, date) = (local.time(false), date(&local));
        Some(format!("It is {time} {place} on {date} {}.", local.year))
    }

    /// Such as "Thursday, 24 December 2026, 16:04".
    pub fn today(&self) -> Option<String> {
        let local = self.local()?;
        let (time, date) = (local.time(false), date(&local));
        Some(format!("{date} {}, {time}", local.year))
    }

    /// Until the next minute begins.
    pub fn rest(&self) -> Option<Duration> {
        let rest = MINUTE - self.unix()? % MINUTE;
        Some(Duration::from_millis(rest))
    }

    /// The clock asks the network at most once a minute.
    pub fn can_check(&self) -> bool {
        self.started.is_some()
            && self
                .checked
                .is_none_or(|checked| self.now.saturating_sub(checked) >= MINUTE)
    }

    pub fn check(&mut self) {
        self.checked = Some(self.now);
    }
}

/// Such as "Thursday, 24 December".
pub fn date(local: &Local) -> String {
    let weekday = WEEKDAYS[usize::from(local.weekday) % WEEKDAYS.len()];
    let month = MONTHS[usize::from(local.month.max(1) - 1) % MONTHS.len()];
    format!("{weekday}, {} {month}", local.day)
}

/// Understands "set the time zone to Berlin" and "time zone", but nothing else
/// that is said about zones.
pub fn wish(text: &str) -> Option<Wish> {
    const START: [&str; 9] = [
        "please", "open", "show", "set", "change", "switch", "use", "the", "my",
    ];
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|word| word.trim_matches(['.', '!', ',', ':']))
        .collect();
    let small: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let small: Vec<&str> = small.iter().map(String::as_str).collect();
    let start = small.iter().take_while(|word| START.contains(word)).count();
    // On a German keyboard with the US layout, the Z key writes a Y.
    let mut from = start
        + match small[start..] {
            ["time", "zone" | "yone", ..] => 2,
            ["timezone" | "timeyone", ..] => 1,
            _ => return None,
        };
    let is_order = small.get(from) == Some(&"to");
    from += usize::from(is_order || small.get(from) == Some(&"is"));
    let mut to = small.len();
    to -= usize::from(to > from && small[to - 1] == "please");
    let typed = words[from..to].join(" ");
    if typed.is_empty() {
        return Some(Wish::Search(typed));
    }
    let found = search(&typed);
    let is_named = |zone: &&'static Zone| {
        zone.city().eq_ignore_ascii_case(&typed) || zone.name.eq_ignore_ascii_case(&typed)
    };
    match (ZONES.iter().find(is_named), &found[..]) {
        (Some(zone), _) => Some(Wish::Use(zone)),
        (None, [zone]) => Some(Wish::Use(zone)),
        _ => is_order.then_some(Wish::Search(typed)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use evolos_zones::find;

    /// 24 December 2026, 15:04:30 in UTC.
    pub const CHRISTMAS_EVE: u64 = 1_798_124_670_000;

    pub fn time(started: u64, source: TimeSource) -> TimeEvent {
        TimeEvent::Time { started, source }
    }

    #[test]
    fn the_time_goes_on_from_minute_to_minute() {
        let mut clock = Clock::default();
        clock.tick(Duration::from_secs(5));
        assert_eq!((clock.local(), clock.rest()), (None, None));
        clock.event(time(CHRISTMAS_EVE - 5000, TimeSource::Computer));
        assert_eq!(clock.local().unwrap().time(false), "15:04");
        assert_eq!(clock.rest(), Some(Duration::from_secs(30)));
        clock.zone = find("Europe/Berlin").unwrap();
        clock.tick(Duration::from_secs(35));
        let local = clock.local().unwrap();
        assert_eq!(local.time(false), "16:05");
        let hour = 60 * MINUTE;
        assert_eq!(clock.on_the_wall(), Some(CHRISTMAS_EVE + 30_000 + hour));
        assert_eq!(date(&local), "Thursday, 24 December");
        let sentence = "It is 16:05 in Berlin on Thursday, 24 December 2026.";
        assert_eq!(clock.sentence().unwrap(), sentence);
        assert_eq!(clock.today().unwrap(), "Thursday, 24 December 2026, 16:05");
        assert_eq!(clock.rest(), Some(Duration::from_secs(60)));
        clock.event(time(CHRISTMAS_EVE, TimeSource::Network));
        assert_eq!(clock.source(), Some(TimeSource::Network));
    }

    #[test]
    fn a_moment_is_said_the_way_people_do() {
        let mut clock = Clock {
            zone: find("Europe/Berlin").unwrap(),
            ..Clock::default()
        };
        let now = CHRISTMAS_EVE / 1000;
        let on = |date: &str, time: &str| Moment::On(date.into(), time.into());
        let hour = 3600;
        assert_eq!(
            clock.moment(now),
            on("24 December 2026", "16:04"),
            "no clock"
        );
        clock.event(time(CHRISTMAS_EVE, TimeSource::Network));
        for (ago, expected) in [
            (0, Moment::Today("16:04".into())),
            (16 * hour, Moment::Today("00:04".into())),
            (17 * hour, Moment::Yesterday("23:04".into())),
            (40 * hour, Moment::Yesterday("00:04".into())),
            (41 * hour, on("22 December 2026", "23:04")),
            (180 * 24 * hour, on("27 June 2026", "17:04")),
        ] {
            assert_eq!(clock.moment(now - ago), expected, "{ago}");
        }
        let tomorrow = on("25 December 2026", "16:04");
        assert_eq!(clock.moment(now + 24 * hour), tomorrow, "the clock was set");
        clock.moment(u64::MAX);
    }

    #[test]
    fn a_zone_can_be_written() {
        for (text, name) in [
            ("Set the time zone to Berlin", "Europe/Berlin"),
            ("please set my timezone to New York!", "America/New_York"),
            ("change time zone to utc, please", "UTC"),
            ("time yone europe/vienna", "Europe/Vienna"),
        ] {
            assert_eq!(wish(text), Some(Wish::Use(find(name).unwrap())), "{text}");
        }
        for (text, typed) in [
            ("time zone", ""),
            ("Show the time zone.", ""),
            ("set time zone to USA", "USA"),
            ("set time zone to Atlantis", "Atlantis"),
        ] {
            assert_eq!(wish(text), Some(Wish::Search(typed.into())), "{text}");
        }
        for text in [
            "",
            "please",
            "What is a time zone?",
            "My time zone is wrong",
            "time zone converter",
            "Set the time to 5",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }
    }

    #[test]
    fn the_network_is_asked_once_a_minute() {
        let mut clock = Clock::default();
        assert!(!clock.can_check(), "there is no clock");
        clock.event(time(0, TimeSource::Computer));
        assert!(clock.can_check());
        clock.check();
        clock.tick(Duration::from_millis(MINUTE - 1));
        assert!(!clock.can_check());
        clock.tick(Duration::from_millis(MINUTE));
        assert!(clock.can_check());
    }

    #[test]
    fn any_time_can_be_shown() {
        for now in [Duration::ZERO, Duration::MAX] {
            for started in [0, 1, u64::MAX - 1, u64::MAX] {
                let mut clock = Clock::default();
                clock.tick(now);
                clock.event(time(started, TimeSource::Network));
                for zone in &ZONES {
                    clock.zone = zone;
                    date(&clock.local().unwrap());
                }
                assert!(clock.rest().unwrap() <= Duration::from_secs(60));
            }
        }
    }
}
