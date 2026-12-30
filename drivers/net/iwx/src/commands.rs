//! The commands that only these cards have.

use crate::chip::Settings;
use alloc::vec::Vec;
use evolos_intel_wifi::bytes::Bytes;

pub use evolos_intel_wifi::commands::*;

pub const SCAN_SETTINGS: Name = (0, 0x0c, 0);
pub const SCAN: Name = (0, 0x0d, 0);
pub const END_SCAN: Name = (0, 0x0e, 0);
pub const SCAN_DONE: Name = (0, 0x0f, 0);
pub const STATISTICS: Name = (0, 0x9c, 0);
pub const SCAN_ROUND_DONE: Name = (0, 0xb5, 0);

pub const CHIPSET: Name = (2, 0x01, 0);
pub const PREPARE: Name = (2, 0x03, 0);

pub const STAY_ON_CHANNEL: Name = (3, 0x05, 0);
pub const NEW_MISSED_BEACONS: Name = (3, 0xf6, 0);
pub const STAYS_ON_CHANNEL: Name = (3, 0xfb, 0);
pub const CHANNEL_CHANGES: Name = (3, 0xff, 0);

pub const PATHS_OF_CHANNEL: Name = (5, 0x08, 2);
pub const RATES: Name = (5, 0x0f, 0);
pub const QUEUE: Name = (5, 0x17, 0);
pub const KEY: Name = (5, 0x18, 0);

pub const NO_MORE_SETTINGS: Name = (12, 0x00, 0);
pub const ABOUT_CARD: Name = (12, 0x02, 0);
pub const EXTRA_DONE: Name = (12, 0xfe, 0);

/// The card reads its own settings and prepares the radio.
pub const PREPARE_ALL: u32 = 1 << 1;

const BESIDE_CHIPSET: u32 = 1 << 0;
const CLOCK_IS_SLOW: u32 = 1 << 1;

pub fn bluetooth() -> Vec<u8> {
    Bytes::default().all(&[ONLY_WIFI, 0]).0
}

pub fn chipset(settings: Settings) -> Vec<u8> {
    let mut flags = settings.delay << 2;
    if !settings.is_inside {
        flags |= BESIDE_CHIPSET;
    } else if settings.is_clock_slow {
        flags |= CLOCK_IS_SLOW;
    }
    Bytes::default().all(&[flags, settings.clock]).0
}

pub fn scan_settings(sending: u8, receiving: u8) -> Vec<u8> {
    let command = Bytes::default().u32(0);
    command.all(&[sending.into(), receiving.into()]).0
}
