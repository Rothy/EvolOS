//! A new firmware on its way to a device.
//!
//! The device takes only what a publisher it trusts has signed. It starts the
//! new firmware on trial: if nobody who may use the device reaches it soon, it
//! goes back to the old one.

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

use crate::{Name, PublicKey};

pub const MAX_PUBLISHERS: usize = 4;
/// Every part except the last one has this length.
pub const PART: usize = 512;

pub type Publishers = Vec<Publisher, MAX_PUBLISHERS>;

/// Somebody whose firmware a device takes. The key is not the one of an owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publisher {
    pub key: PublicKey,
    /// Only for people. The key decides.
    pub name: Name,
}

/// What a publisher signs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Firmware {
    /// As in [`About::chip`](crate::About::chip).
    pub chip: String<16>,
    pub version: String<16>,
    pub length: u32,
    /// SHA-256 of all bytes.
    pub hash: [u8; 32],
}

impl Firmware {
    /// The bytes that the signature is for. They start with their purpose, so
    /// that a signature for something else never fits.
    pub fn signed_bytes(&self) -> Vec<u8, 128> {
        let mut bytes = Vec::new();
        let mut content = [0; 96];
        // The buffers are larger than every firmware needs, see the test.
        if let Ok(content) = postcard::to_slice(self, &mut content) {
            let _ = bytes.extend_from_slice(b"EvolOS Embedded firmware 1");
            let _ = bytes.extend_from_slice(content);
        }
        bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub firmware: Firmware,
    pub publisher: PublicKey,
    /// Ed25519, in two halves.
    pub signature: [[u8; 32]; 2],
}

/// Which firmware runs after the last update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LastUpdate {
    /// None yet, or it works.
    Fine,
    /// The new firmware runs and waits for somebody to reach it.
    Trial,
    /// The new firmware did not work, so this is the old one again.
    WentBack,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signed_bytes_are_never_cut() {
        let longest = "x".repeat(16);
        let firmware = Firmware {
            chip: longest.as_str().try_into().unwrap(),
            version: longest.as_str().try_into().unwrap(),
            length: u32::MAX,
            hash: [0xFF; 32],
        };
        let bytes = firmware.signed_bytes();
        assert!(bytes.ends_with(&[0xFF; 32]));
        assert!(bytes.starts_with(b"EvolOS Embedded firmware 1"));
        let other = Firmware {
            length: 1,
            ..firmware
        };
        assert_ne!(other.signed_bytes(), bytes);
    }
}
