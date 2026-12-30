//! The commands that all cards understand, and what they answer.

use crate::bytes::Bytes;
use crate::ring::Packet;
use alloc::vec::Vec;

/// The group of a command, its number in the group, and its version.
pub type Name = (u8, u8, u8);

pub const RUNS: Name = (0, 0x01, 0);
pub const REFUSED: Name = (0, 0x02, 0);
pub const PREPARED: Name = (0, 0x04, 0);
pub const PHY: Name = (0, 0x08, 0);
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
pub const MISSED_BEACONS: Name = (0, 0xa2, 0);
pub const MAC_POWER: Name = (0, 0xa9, 0);
pub const RECEIVED: Name = (0, 0xc1, 0);
pub const COUNTRY: Name = (0, 0xc8, 0);
pub const GROUP_FILTER: Name = (0, 0xd0, 0);
pub const QUEUE_LIMITS: Name = (0, 0xd1, 0);
pub const BEACON_FILTER: Name = (0, 0xd2, 0);

pub const HEAT_LIMITS: Name = (4, 0x04, 0);
pub const TOO_HOT: Name = (4, 0xfe, 0);

pub const ADD: u32 = 1;
pub const CHANGE: u32 = 2;
pub const REMOVE: u32 = 3;

/// The antennas belong to Wi-Fi alone.
pub const ONLY_WIFI: u32 = 3;
/// The country is unknown, so the card says what it may do here.
const NO_COUNTRY: u16 = 0x5a5a;
const ASK_CARD: u8 = 0x10;

pub fn is_name(packet: &Packet, (group, code, _): Name) -> bool {
    (packet.group, packet.code) == (group, code)
}

pub fn country() -> Vec<u8> {
    let command = Bytes::default().u16(NO_COUNTRY).u8(ASK_CARD);
    command.until(28).0
}
