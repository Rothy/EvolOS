//! One USB device on loan: the driver on trial reaches it through these.

use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Most bytes in one message, in both directions.
pub const MAX_USB: usize = 512;
/// Most bytes in one transfer. Longer ones go in several messages.
pub const MAX_TRANSFER: usize = 4096;
/// Most endpoints that EvolOS looks at in one device.
pub const MAX_ENDPOINTS: usize = 8;

/// A place in a device where bytes go in or come out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbEndpoint {
    /// The highest bit is set if the device sends.
    pub address: u8,
    pub kind: UsbKind,
    /// Most bytes in one packet.
    pub size: u16,
    pub interface: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsbKind {
    Bulk,
    Interrupt,
}

/// Each request gets one answer. An endpoint takes the next request after the
/// answer to the last one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsbRequest {
    /// A transfer to the endpoint 0. The fields are those of the USB
    /// specification.
    Control {
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        /// What the device gets, if it is not the one that sends.
        data: Vec<u8>,
        /// Most bytes that the device may send.
        length: u16,
    },
    /// The answer comes when the device sends something. It can be longer,
    /// because a device always sends whole packets.
    Read { endpoint: u8, length: u16 },
    /// The transfer begins with the last part.
    Write {
        endpoint: u8,
        bytes: Vec<u8>,
        last: bool,
    },
}

impl UsbRequest {
    pub fn endpoint(&self) -> u8 {
        match self {
            UsbRequest::Control { .. } => 0,
            UsbRequest::Read { endpoint, .. } | UsbRequest::Write { endpoint, .. } => *endpoint,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsbEvent {
    /// The first message.
    Device {
        endpoints: Vec<UsbEndpoint>,
    },
    /// The beginning of a long answer.
    Part {
        endpoint: u8,
        bytes: Vec<u8>,
    },
    /// With the end of what the device sent. Empty if it only took something.
    Done {
        endpoint: u8,
        bytes: Vec<u8>,
    },
    Failed {
        endpoint: u8,
        problem: UsbProblem,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsbProblem {
    /// The device does not want this.
    Refused,
    /// The transfer went wrong or took too long.
    Failed,
    /// Could change the device for good or reach more than its driver may.
    Locked,
    /// There is no such endpoint, it has the other direction or it is busy.
    Wrong,
}
