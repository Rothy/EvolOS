//! How much one part may ask for. A part that never stops must not fill the log,
//! wear out the stick or keep the chat busy.

use core::time::Duration;

/// At once. After a start, a part can name each of its tasks and close it.
pub const MOST: u32 = 128;
/// After that, one more each time that this has passed.
pub const EACH: Duration = Duration::from_millis(250);

pub struct Allowance {
    left: u32,
    /// Until when the time was counted.
    since: Duration,
}

impl Allowance {
    pub fn new(now: Duration) -> Self {
        Allowance {
            left: MOST,
            since: now,
        }
    }

    pub fn has_some(&mut self, now: Duration) -> bool {
        let passed = now.saturating_sub(self.since).as_millis() / EACH.as_millis();
        let new = u32::try_from(passed).unwrap_or(u32::MAX);
        if new >= MOST - self.left {
            (self.left, self.since) = (MOST, now);
        } else {
            self.left += new;
            self.since += EACH * new;
        }
        self.left > 0
    }

    pub fn take(&mut self) {
        self.left = self.left.saturating_sub(1);
    }

    /// When there is some again. `None` if there is some now.
    pub fn due(&self) -> Option<Duration> {
        (self.left == 0).then(|| self.since + EACH)
    }
}
