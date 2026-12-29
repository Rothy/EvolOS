//! One USB device on loan: the driver on trial reaches it through these.

use alloc::vec::Vec;
use core::ops::Range;
use serde::{Deserialize, Serialize};

/// Most bytes in one message, in both directions.
pub const MAX_USB: usize = 512;
/// Most bytes in one transfer. Longer ones go in several messages.
pub const MAX_TRANSFER: usize = 4096;
/// Most endpoints that EvolOS looks at in one device.
pub const MAX_ENDPOINTS: usize = 8;
/// Bytes of the memory for a stream.
pub const STREAM_MEMORY: usize = 1 << 20;
/// This memory has so many parts of the same size.
pub const STREAM_PARTS: usize = 16;
/// Longest packet of a stream from a bulk endpoint. A shorter one ends what
/// the device sends in one go.
pub const STREAM_PACKET: usize = 16 << 10;
/// In [`UsbEvent::Packets`], for something that did not arrive.
pub const LOST: u16 = u16::MAX;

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
    /// Everything that this endpoint sends from now on, with the interface in
    /// this setting. The answer is [`UsbEvent::Stream`].
    Stream {
        interface: u8,
        setting: u8,
        endpoint: u8,
    },
    /// This part of the memory was read. It has no answer.
    Free { endpoint: u8, part: u8 },
    /// Ends the stream.
    Quiet { endpoint: u8 },
}

impl UsbRequest {
    pub fn endpoint(&self) -> u8 {
        match self {
            UsbRequest::Control { .. } => 0,
            UsbRequest::Read { endpoint, .. }
            | UsbRequest::Write { endpoint, .. }
            | UsbRequest::Stream { endpoint, .. }
            | UsbRequest::Free { endpoint, .. }
            | UsbRequest::Quiet { endpoint } => *endpoint,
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
    /// The stream begins. The first time, it comes with the memory for it,
    /// which can only be read.
    Stream {
        endpoint: u8,
    },
    /// What arrived is in this part of the memory, see [`packets`].
    Packets {
        endpoint: u8,
        part: u8,
        lengths: Vec<u16>,
    },
}

/// Where each packet is in its part, `None` for one that is lost.
pub fn packets(lengths: &[u16]) -> impl Iterator<Item = Option<Range<usize>>> {
    let mut start = 0;
    lengths.iter().map(move |&length| {
        (length != LOST).then(|| {
            let end = start + usize::from(length);
            core::mem::replace(&mut start, end.next_multiple_of(8))..end
        })
    })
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
    /// The bus has no room for this stream. A smaller one may fit.
    Crowded,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_begin_at_whole_words() {
        let all: Vec<_> = packets(&[12, LOST, 8, 0, 3]).collect();
        assert_eq!(
            all,
            [Some(0..12), None, Some(16..24), Some(24..24), Some(24..27)]
        );
    }
}
