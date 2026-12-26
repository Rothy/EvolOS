//! Serial ports: a driver lends what is plugged in to the cell `devices`.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Most bytes in one message, in both directions.
pub const MAX_SERIAL: usize = 512;

/// Most requests to write that may wait for their [`SerialEvent::Written`].
pub const MAX_WRITES: usize = 16;

/// Opening a port or moving its lines can restart what is behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialRequest {
    /// Releases both lines, eight bits, no parity, one stop bit. If the port is
    /// open already, only the speed changes.
    Open {
        port: u32,
        /// Bits in a second.
        speed: u32,
    },
    /// At most [`MAX_SERIAL`] bytes.
    Write { port: u32, bytes: Vec<u8> },
    /// Takes effect at once and does not wait for what is still to be written.
    SetLines { port: u32, dtr: bool, rts: bool },
    /// What is not written yet is lost.
    Close { port: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialEvent {
    /// A port is there. Its number is never used again, not even if it comes
    /// back. All of them come again with a new channel, and all are closed then.
    Found {
        port: u32,
        vendor: u16,
        product: u16,
        /// Whoever made it chose the words.
        name: String,
    },
    Gone {
        port: u32,
    },
    Opened {
        port: u32,
    },
    /// A request failed. The port is closed now.
    Refused {
        port: u32,
    },
    /// Only while the port is open.
    Data {
        port: u32,
        bytes: Vec<u8>,
    },
    /// The device took everything of one [`SerialRequest::Write`].
    Written {
        port: u32,
    },
}
