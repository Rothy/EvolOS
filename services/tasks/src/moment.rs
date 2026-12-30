//! When something was. The clock of a PC can be wrong until the network has told
//! the time, so what was in this run is only counted from the start.

use core::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// In seconds since 1970, from an earlier run.
    Date(u64),
    /// In milliseconds since the steady clock began. It can be before that.
    Steady(i64),
    /// Nobody knew the time.
    Unknown,
}

impl Moment {
    pub fn before(now: Duration, ago: Duration) -> Moment {
        let milliseconds = |time: Duration| i64::try_from(time.as_millis()).unwrap_or(i64::MAX);
        Moment::Steady(milliseconds(now).saturating_sub(milliseconds(ago)))
    }

    pub fn saved(date: Option<u64>) -> Moment {
        date.map_or(Moment::Unknown, Moment::Date)
    }

    /// In seconds since 1970. `started` says when the steady clock began, in
    /// milliseconds.
    pub fn date(self, started: Option<u64>) -> Option<u64> {
        match self {
            Moment::Date(date) => Some(date),
            Moment::Steady(time) => Some(started?.saturating_add_signed(time) / 1000),
            Moment::Unknown => None,
        }
    }
}
