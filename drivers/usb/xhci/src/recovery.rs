//! What to do about devices that make trouble.

use alloc::collections::BTreeMap;
use core::time::Duration;

/// Trouble that comes this late has nothing to do with the last one.
const PERIOD: Duration = Duration::from_secs(60);
const TOO_OFTEN: u32 = 5;

/// Counts how often in a row something had to start over.
pub struct Troubles<K>(BTreeMap<K, (u32, Duration)>);

impl<K> Default for Troubles<K> {
    fn default() -> Self {
        Troubles(BTreeMap::new())
    }
}

impl<K: Ord> Troubles<K> {
    /// Returns whether it happened so often that another try is no use.
    pub fn note(&mut self, key: K, now: Duration) -> bool {
        let (count, last) = self.0.entry(key).or_insert((0, now));
        if now.saturating_sub(*last) >= PERIOD {
            *count = 0;
        }
        *count += 1;
        *last = now;
        *count > TOO_OFTEN
    }

    pub fn forget(&mut self, gone: impl Fn(&K) -> bool) {
        self.0.retain(|key, _| !gone(key));
    }
}

/// USB 2.0, 11.24.2.3: names the control request a hub shall forget, for the
/// direction to the device and for the one to the PC.
pub fn translator_buffers(address: u8) -> [u16; 2] {
    const TO_THE_PC: u16 = 1 << 15;
    let to_the_device = u16::from(address & 0x7F) << 4;
    [to_the_device, to_the_device | TO_THE_PC]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn only_trouble_in_a_row_counts() {
        let mut troubles = Troubles::default();
        let mut now = SECOND;
        for _ in 0..100 {
            assert!(!troubles.note(1, now));
            now += PERIOD;
        }
        for _ in 0..TOO_OFTEN {
            assert!(!troubles.note(1, now));
            now += SECOND;
        }
        assert!(troubles.note(1, now));
        assert!(!troubles.note(2, now));
    }

    #[test]
    fn a_new_device_starts_without_a_record() {
        let mut troubles = Troubles::default();
        for _ in 0..TOO_OFTEN {
            assert!(!troubles.note(1, SECOND));
            assert!(!troubles.note(2, SECOND));
        }
        troubles.forget(|&key| key == 1);
        assert!(!troubles.note(1, SECOND));
        assert!(troubles.note(2, SECOND));
    }

    #[test]
    fn a_hub_forgets_both_directions() {
        assert_eq!(translator_buffers(5), [0x0050, 0x8050]);
        assert_eq!(translator_buffers(0xFF), [0x07F0, 0x87F0]);
    }
}
