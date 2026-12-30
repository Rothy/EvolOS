//! The commands that only these cards have.

use alloc::vec::Vec;
use evolos_intel_wifi::bytes::Bytes;

pub use evolos_intel_wifi::commands::*;

pub const KEY: Name = (0, 0x17, 0);
pub const OPEN_QUEUE: Name = (0, 0x1d, 0);
pub const STAY_ON_CHANNEL: Name = (0, 0x29, 0);
pub const STAYS_ON_CHANNEL: Name = (0, 0x2a, 0);
pub const SHARES: Name = (0, 0x2c, 0);
pub const RATES: Name = (0, 0x4e, 0);
pub const SCAN: Name = (0, 0x51, 0);
pub const END_SCAN: Name = (0, 0x52, 0);
pub const MEASURED: Name = (0, 0x6b, 0);
pub const MEASUREMENT: Name = (0, 0x6c, 0);
pub const SCAN_DONE: Name = (0, 0x6d, 0);
pub const BRAKE: Name = (0, 0x7e, 0);
pub const ABOUT_CARD: Name = (0, 0x88, 0);
pub const HEARD: Name = (0, 0xc0, 0);
pub const SCAN_ROUND_DONE: Name = (0, 0xe7, 0);

/// The driver says which queue is for whom.
pub const NAME_QUEUES: Name = (5, 0x00, 0);

/// The station for everything without a connection.
pub const HELPER: u8 = 1;

pub fn bluetooth() -> Vec<u8> {
    const USE_HIGH_BAND: u32 = 1 << 4;
    Bytes::default().all(&[ONLY_WIFI, USE_HIGH_BAND]).0
}

/// Opens a queue for a station. `kind` is the kind of traffic, and `buffer` the
/// one in the card where the frames wait.
pub fn open_queue(queue: u8, station: u8, kind: u8, buffer: u8) -> Vec<u8> {
    const WINDOW: u8 = 64;
    let command = Bytes::default().put(&[0, station, kind, queue, 1, 0, buffer, WINDOW]);
    command.until(12).0
}
