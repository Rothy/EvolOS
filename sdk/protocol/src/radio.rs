//! What the driver of a Wi-Fi card and the cell `wifi` tell each other. The
//! card listens, sends and encrypts. `wifi` decides with whom and with what.

use crate::FramePart;
use alloc::{string::String, vec::Vec};
use core::fmt;
use serde::{Deserialize, Serialize};

/// Most bytes in the name of a network.
pub const MAX_NETWORK_NAME: usize = 32;

/// An access point, as the card has to know it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Station {
    pub address: [u8; 6],
    pub channel: u8,
    /// Between two beacons, in 1024 microseconds.
    pub interval: u16,
    /// In 500 kbit/s. The highest bit says that everybody has to know the rate.
    pub rates: Vec<u8>,
    pub short_preamble: bool,
    pub short_slot: bool,
    /// Old stations are near, which hear only the slowest rates.
    pub protect: bool,
    /// Farewells and the like are protected on this connection.
    pub safe_farewells: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioKeyKind {
    /// For everything between this PC and the access point.
    Pairwise,
    /// For what the access point sends to all.
    Group,
    /// Proves that a farewell to all comes from the access point.
    Integrity,
}

/// A key for AES. The card gets no other secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadioKey {
    pub kind: RadioKeyKind,
    pub id: u8,
    pub key: [u8; 16],
    /// The last number that was used with it, lowest byte first.
    pub counter: [u8; 6],
}

/// Says nothing about the key, wherever this is printed.
impl fmt::Debug for RadioKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?} key {}", self.kind, self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioRequest {
    /// Listens on all channels for a short time. With a name, it also calls
    /// for this network, which hidden networks need.
    Scan {
        name: Vec<u8>,
    },
    /// Stays on the channel of this access point.
    Tune(Station),
    /// A management frame with its header. The card sets the number, and it
    /// encrypts the frame if the header says so.
    Send(FramePart),
    /// The content of a frame about keys. It is encrypted as soon as there
    /// is a pairwise key.
    Eapol(FramePart),
    /// The access point accepted this PC under this number.
    Associated {
        number: u16,
    },
    Key(RadioKey),
    /// All keys are there, so other data may pass.
    Open,
    /// Forgets the access point and all keys.
    Leave,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioEvent {
    /// The card works. Comes first, and again if everything begins anew.
    Card {
        address: [u8; 6],
    },
    /// A management frame with its header.
    Heard {
        channel: u8,
        /// In dBm.
        signal: i8,
        /// The card opened it with a key of this connection.
        safe: bool,
        part: FramePart,
    },
    Eapol(FramePart),
    ScanDone,
    /// The answer to [`RadioRequest::Tune`].
    Tuned(bool),
    /// The access point is not heard any more.
    Lost,
    /// How strong the access point is, in dBm.
    Signal(i8),
    /// The card does not work. The text is for the person.
    Fault(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_FRAME, link, split_frame};
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn a_key_is_never_printed() {
        let key = RadioKey {
            kind: RadioKeyKind::Pairwise,
            id: 0,
            key: [77; 16],
            counter: [0; 6],
        };
        let text = std::format!("{:?}", RadioRequest::Key(key));
        assert_eq!(text, "Key(Pairwise key 0)");
    }

    #[test]
    fn each_part_fits_into_a_message() {
        for part in split_frame(&[7; MAX_FRAME]) {
            let heard = RadioEvent::Heard {
                channel: 177,
                signal: -100,
                safe: true,
                part,
            };
            assert!(link::encode(&heard).len() <= MAX_MESSAGE);
        }
    }
}
