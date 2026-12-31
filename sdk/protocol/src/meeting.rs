//! What a device at the cable says before a person decides what happens to it.

use alloc::{string::String, vec::Vec};
use core::fmt;
use evolos_device::{NetworkStatus, PublicKey};
use serde::{Deserialize, Serialize};

/// Most entries in [`Met::measures`].
pub const MAX_MEASURED: usize = 8;

/// The answers of a device to a short talk over the cable. All of it is only its word.
///
/// It comes after the [`crate::DevicesEvent::Plugged`] of its port, and never before
/// the list of devices was read from the stick. It comes again with a new chat, with
/// [`Met::beside_input`], and before a [`crate::PairingProblem::Changed`] if the port is
/// still there. The newest one of a port counts until its
/// [`crate::DevicesEvent::Unplugged`]. A device that does not answer has none.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Met {
    pub port: u32,
    /// Another one whenever anything in it is new, over all ports. What a person
    /// agrees to names it, so an answer to an older one does nothing.
    pub number: u32,
    /// It names this key, which is in the list. Nothing proves that.
    pub known: Option<PublicKey>,
    /// At most [`MAX_MEASURED`], without the warmth of the chip itself.
    pub measures: Vec<Measured>,
    /// It has an output. Then a person looks at its functions before they count.
    pub steers: bool,
    /// [`evolos_device::Link::Connecting`] without a problem only if the device needs
    /// very long. The talk waits for it, because a device begins to look for its Wi-Fi
    /// only when it gets power.
    pub network: NetworkStatus,
    /// A keyboard or a mouse is at the same port of this PC, and could press "yes" by
    /// itself. EvolOS gives this device no password from the file of keys.
    pub beside_input: bool,
}

/// Something that a device measures, in its own words, such as "temperature" and "°C".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    pub what: String,
    pub unit: String,
}

/// Leaves out the names of networks, wherever this is printed.
impl fmt::Debug for Met {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Met")
            .field("port", &self.port)
            .field("number", &self.number)
            .field("known", &self.known)
            .field("measures", &self.measures)
            .field("steers", &self.steers)
            .field("beside_input", &self.beside_input)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DevicesEvent, link};
    use evolos_cell::api::MAX_MESSAGE;
    use evolos_device::{Change, Link, NetworkName, NetworkProblem};
    use std::boxed::Box;

    fn met(name: &str) -> DevicesEvent {
        let name = NetworkName::try_from(name).unwrap();
        let measured = Measured {
            what: "x".repeat(16),
            unit: "x".repeat(8),
        };
        DevicesEvent::Met(Box::new(Met {
            port: u32::MAX,
            number: u32::MAX,
            known: Some(PublicKey([u8::MAX; 32])),
            measures: std::vec![measured; MAX_MEASURED],
            steers: true,
            network: NetworkStatus {
                kept: Some(name.clone()),
                link: Link::Connected {
                    name: name.clone(),
                    addresses: core::iter::repeat_n("ff::ff".parse().unwrap(), 4).collect(),
                    signal: i8::MIN,
                },
                change: Change::Failed(name, NetworkProblem::Reason(u8::MAX)),
            },
            beside_input: true,
        }))
    }

    #[test]
    fn the_longest_one_fits_into_a_message() {
        assert!(link::encode(&met(&"x".repeat(32))).len() <= MAX_MESSAGE);
    }

    #[test]
    fn the_name_of_a_network_is_never_printed() {
        assert!(!std::format!("{:?}", met("Harbour")).contains("Harbour"));
    }
}
