//! The time, and the packets that ask for it.

use alloc::vec::Vec;
use core::time::Duration;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeRequest {
    /// Asks the network again.
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeEvent {
    /// Comes after connecting and whenever the clock learns something better.
    Time {
        /// When the steady clock of all cells began, in milliseconds since
        /// 1970 in UTC. Together they tell the time at any moment.
        started: u64,
        source: TimeSource,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeSource {
    /// The clock of this PC, which can be wrong.
    Computer,
    Network,
}

/// 24 December 2026, in seconds since 1970. This version of EvolOS did not
/// exist before, so no earlier time is true.
pub const MADE: u64 = 1_798_070_400;

/// How many time servers the network knows. Their numbers begin at 0.
pub const TIME_SERVERS: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeServerRequest {
    /// Sends one packet to one time server. Each gets its own, so that none
    /// can answer for another.
    Ask { server: u8, packet: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeServerEvent {
    /// Whether the internet can be reached. Comes after every change of it.
    Online(bool),
    Answer {
        server: u8,
        /// Both on the steady clock of all cells.
        sent: Duration,
        received: Duration,
        packet: Vec<u8>,
    },
}
