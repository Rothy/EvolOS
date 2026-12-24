//! The time, and the packets that ask for it.

use alloc::vec::Vec;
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeServerRequest {
    /// Sends this packet to every time server that the network knows.
    Ask { id: u32, packet: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeServerEvent {
    /// Whether the internet can be reached. Comes after every change of it.
    Online(bool),
    Answer {
        id: u32,
        server: u8,
        packet: Vec<u8>,
    },
}
