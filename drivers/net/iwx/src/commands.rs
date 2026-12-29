//! The commands for the card and what it answers.

use crate::bytes::Bytes;
use crate::chip::Settings;
use alloc::vec::Vec;

/// The group of a command, its number in the group, and its version.
pub type Name = (u8, u8, u8);

pub const RUNS: Name = (0, 0x01, 0);
pub const REFUSED: Name = (0, 0x02, 0);
pub const PREPARED: Name = (0, 0x04, 0);
pub const PHY: Name = (0, 0x08, 0);
pub const SCAN_SETTINGS: Name = (0, 0x0c, 0);
pub const SCAN: Name = (0, 0x0d, 0);
pub const END_SCAN: Name = (0, 0x0e, 0);
pub const SCAN_DONE: Name = (0, 0x0f, 0);
pub const STATION: Name = (0, 0x18, 0);
pub const REMOVE_STATION: Name = (0, 0x19, 0);
pub const SEND: Name = (0, 0x1c, 0);
pub const FLUSH: Name = (0, 0x1e, 0);
pub const MAC: Name = (0, 0x28, 0);
pub const BINDING: Name = (0, 0x2b, 0);
pub const CALIBRATION: Name = (0, 0x6a, 0);
pub const POWER: Name = (0, 0x77, 0);
pub const PATHS: Name = (0, 0x98, 0);
pub const BLUETOOTH: Name = (0, 0x9b, 0);
pub const STATISTICS: Name = (0, 0x9c, 0);
pub const MISSED_BEACONS: Name = (0, 0xa2, 0);
pub const MAC_POWER: Name = (0, 0xa9, 0);
pub const SCAN_ROUND_DONE: Name = (0, 0xb5, 0);
pub const RECEIVED: Name = (0, 0xc1, 0);
pub const COUNTRY: Name = (0, 0xc8, 0);
pub const GROUP_FILTER: Name = (0, 0xd0, 0);
pub const QUEUE_LIMITS: Name = (0, 0xd1, 0);
pub const BEACON_FILTER: Name = (0, 0xd2, 0);

pub const CHIPSET: Name = (2, 0x01, 0);
pub const PREPARE: Name = (2, 0x03, 0);

pub const STAY_ON_CHANNEL: Name = (3, 0x05, 0);
pub const NEW_MISSED_BEACONS: Name = (3, 0xf6, 0);
pub const STAYS_ON_CHANNEL: Name = (3, 0xfb, 0);
pub const CHANNEL_CHANGES: Name = (3, 0xff, 0);

pub const HEAT_LIMITS: Name = (4, 0x04, 0);
pub const TOO_HOT: Name = (4, 0xfe, 0);

pub const PATHS_OF_CHANNEL: Name = (5, 0x08, 2);
pub const RATES: Name = (5, 0x0f, 0);
pub const QUEUE: Name = (5, 0x17, 0);
pub const KEY: Name = (5, 0x18, 0);

pub const NO_MORE_SETTINGS: Name = (12, 0x00, 0);
pub const ABOUT_CARD: Name = (12, 0x02, 0);
pub const EXTRA_DONE: Name = (12, 0xfe, 0);

pub const ADD: u32 = 1;
pub const CHANGE: u32 = 2;
pub const REMOVE: u32 = 3;

/// The card reads its own settings and prepares the radio.
pub const PREPARE_ALL: u32 = 1 << 1;
/// The antennas belong to Wi-Fi alone.
const ONLY_WIFI: u32 = 3;
/// The country is unknown, so the card says what it may do here.
const NO_COUNTRY: u16 = 0x5a5a;
const ASK_CARD: u8 = 0x10;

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

pub fn country() -> Vec<u8> {
    let command = Bytes::default().u16(NO_COUNTRY).u8(ASK_CARD);
    command.until(28).0
}

pub fn scan_settings(sending: u8, receiving: u8) -> Vec<u8> {
    let command = Bytes::default().u32(0);
    command.all(&[sending.into(), receiving.into()]).0
}
