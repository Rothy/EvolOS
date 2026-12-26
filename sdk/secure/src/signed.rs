//! Signatures with Ed25519, for data that travels through many hands.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::{Error, Key, Random};

pub type Mark = [u8; 64];

/// Signs. It has nothing to do with an [`Identity`](crate::Identity).
pub struct Publisher(SigningKey);

impl Publisher {
    pub fn new(random: Random) -> Result<Self, Error> {
        let mut private = [0; 32];
        if random(&mut private) {
            Ok(Self::from_private(private))
        } else {
            Err(Error::Random)
        }
    }

    pub fn from_private(private: Key) -> Self {
        Self(SigningKey::from_bytes(&private))
    }

    /// To keep it. Nobody else may ever see it.
    pub fn private(&self) -> Key {
        self.0.to_bytes()
    }

    pub fn public(&self) -> Key {
        self.0.verifying_key().to_bytes()
    }

    pub fn sign(&self, data: &[u8]) -> Mark {
        self.0.sign(data).to_bytes()
    }
}

/// Whether the publisher with this key signed exactly this data.
pub fn is_signed(data: &[u8], mark: &Mark, public: &Key) -> bool {
    VerifyingKey::from_bytes(public).is_ok_and(|key| {
        key.verify_strict(data, &Signature::from_bytes(mark))
            .is_ok()
    })
}

/// Whether a key can belong to a publisher. With some values, everybody could
/// sign.
pub fn is_publisher(public: &Key) -> bool {
    VerifyingKey::from_bytes(public).is_ok_and(|key| !key.is_weak())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publisher(number: u8) -> Publisher {
        Publisher::from_private([number; 32])
    }

    #[test]
    fn only_the_same_data_and_key_fit() {
        let one = publisher(1);
        let mark = one.sign(b"firmware");
        assert!(is_signed(b"firmware", &mark, &one.public()));
        assert!(!is_signed(b"firmwarf", &mark, &one.public()));
        assert!(!is_signed(b"firmware", &mark, &publisher(2).public()));
        for index in 0..mark.len() {
            let mut changed = mark;
            changed[index] ^= 1;
            assert!(!is_signed(b"firmware", &changed, &one.public()), "{index}");
        }
    }

    #[test]
    fn a_kept_key_signs_the_same() {
        let again = Publisher::from_private(publisher(3).private());
        assert_eq!(again.sign(b"x"), publisher(3).sign(b"x"));
        assert!(Publisher::new(|_| false).is_err());
    }

    #[test]
    fn a_key_of_everybody_is_refused() {
        let mut one = [0; 32];
        one[0] = 1;
        for weak in [one, [0; 32]] {
            assert!(!is_publisher(&weak));
            assert!(!is_signed(b"firmware", &[0; 64], &weak));
        }
        assert!(is_publisher(&publisher(1).public()));
    }
}
