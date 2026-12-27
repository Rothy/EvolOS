//! New firmware for the fake device, as `cable pack` writes it.

use evolos_device::{Firmware, Offer, PublicKey, package};
use evolos_secure::Publisher;
use sha2::{Digest, Sha256};

/// A small firmware that begins with its version, signed by this publisher.
pub fn firmware_file(version: &str, publisher: u8) -> Vec<u8> {
    let mut content = vec![3; 5000];
    content[..=version.len()].copy_from_slice(format!("{version}\0").as_bytes());
    signed("Fake", version, publisher, &content)
}

/// The public key of a publisher in these tests.
pub fn publisher(number: u8) -> PublicKey {
    PublicKey(Publisher::from_private([number; 32]).public())
}

pub fn signed(chip: &str, version: &str, publisher: u8, content: &[u8]) -> Vec<u8> {
    let firmware = Firmware {
        chip: chip.try_into().expect("a short name"),
        version: version.try_into().expect("a short version"),
        length: content.len() as u32,
        hash: Sha256::digest(content).into(),
    };
    let publisher = Publisher::from_private([publisher; 32]);
    let mark = publisher.sign(&firmware.signed_bytes());
    let offer = Offer {
        firmware,
        publisher: PublicKey(publisher.public()),
        signature: [
            mark[..32].try_into().expect("half of it"),
            mark[32..].try_into().expect("half of it"),
        ],
    };
    let head = package::head(&offer).expect("a short head");
    [&head[..], content].concat()
}
