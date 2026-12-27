//! The clock for scripts. A cell has no clock of its own, and Blitz only reads
//! this one when it starts a page. After that, it takes the time it is told.

pub use std::time::Duration;
use std::{
    cell::Cell,
    convert::Infallible,
    ops::{Add, Sub},
};

thread_local! {
    /// Since 1970.
    static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Tells what time it is.
pub fn set(since_1970: Duration) {
    NOW.set(since_1970);
}

fn now() -> Duration {
    NOW.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant(Duration);

impl Instant {
    pub fn now() -> Instant {
        Instant(now())
    }

    pub fn elapsed(&self) -> Duration {
        now().saturating_sub(self.0)
    }
}

impl Add<Duration> for Instant {
    type Output = Instant;

    fn add(self, more: Duration) -> Instant {
        Instant(self.0 + more)
    }
}

impl Sub for Instant {
    type Output = Duration;

    fn sub(self, before: Instant) -> Duration {
        self.0.saturating_sub(before.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SystemTime(Duration);

pub const UNIX_EPOCH: SystemTime = SystemTime(Duration::ZERO);

impl SystemTime {
    pub fn now() -> SystemTime {
        SystemTime(now())
    }

    pub fn duration_since(&self, before: SystemTime) -> Result<Duration, Infallible> {
        Ok(self.0.saturating_sub(before.0))
    }
}
