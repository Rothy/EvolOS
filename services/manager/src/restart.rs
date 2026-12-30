//! Before a restart that was ordered from far away, a PC keeps the password of its Wi-Fi
//! for the next start, also if it has a cable: the managers can be in the other network.
//! The restart never fails because of it: if no answer comes, it happens without the
//! password.
//! docs/adr/0073-operate-another-evolos.md

use core::time::Duration;

/// Three cells and the disk have a part in it. The manager at the other computer waits
/// for this PC, so nothing may hold it up for long.
const LONGEST: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct FromAfar {
    /// The restart happens now, at the latest.
    until: Option<Duration>,
}

impl FromAfar {
    /// The cell `wifi` has to hear of it now.
    pub fn order(&mut self, now: Duration) {
        self.until = Some(now + LONGEST);
    }

    /// Everything that would begin now would be cut off.
    pub fn is_waiting(&self) -> bool {
        self.until.is_some()
    }

    pub fn due(&self) -> Option<Duration> {
        self.until
    }

    /// The storage is done, or somebody cannot be asked. Whether the restart happens now.
    pub fn go_on(&mut self) -> bool {
        self.until.take().is_some()
    }

    /// Whether the restart does not wait any longer.
    pub fn is_late(&mut self, now: Duration) -> bool {
        self.until.take_if(|until| *until <= now).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(60);

    #[test]
    fn it_waits_for_the_wifi_but_not_for_long() {
        let mut from_afar = FromAfar::default();
        assert!(!from_afar.go_on(), "an answer that nobody asked for");
        assert!(!from_afar.is_waiting());
        from_afar.order(START);
        assert!(from_afar.is_waiting() && !from_afar.is_late(START));
        assert!(from_afar.go_on());
        assert!(!from_afar.go_on(), "only once");

        from_afar.order(START);
        let end = START + LONGEST;
        assert_eq!(from_afar.due(), Some(end));
        assert!(!from_afar.is_late(end - Duration::from_millis(1)));
        assert!(from_afar.is_late(end));
        assert!(!from_afar.is_late(end) && !from_afar.go_on(), "too late");
        assert_eq!(from_afar.due(), None);
    }
}
