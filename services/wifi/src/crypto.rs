//! How Wi-Fi uses its ciphers, as IEEE 802.11-2020 has it in 12.7.

use aes::Aes128;
use aes_kw::KwAes128;
use alloc::vec::Vec;
use cmac::Cmac;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::Sha256;
use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;

pub fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("any length");
    parts.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().into()
}

fn hmac_sha1(key: &[u8], parts: &[&[u8]]) -> [u8; 20] {
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("any length");
    parts.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().into()
}

/// The PRF of 12.7.1.2.
pub fn prf_sha1(key: &[u8], label: &str, context: &[u8], out: &mut [u8]) {
    for (index, block) in out.chunks_mut(20).enumerate() {
        let hash = hmac_sha1(key, &[label.as_bytes(), &[0], context, &[index as u8]]);
        block.copy_from_slice(&hash[..block.len()]);
    }
}

/// The KDF of 12.7.1.7.2.
pub fn kdf_sha256(key: &[u8], label: &str, context: &[u8], out: &mut [u8]) {
    let bits = (out.len() as u16 * 8).to_le_bytes();
    for (index, block) in out.chunks_mut(32).enumerate() {
        let number = (index as u16 + 1).to_le_bytes();
        let hash = hmac_sha256(key, &[&number, label.as_bytes(), context, &bits]);
        block.copy_from_slice(&hash[..block.len()]);
    }
}

/// The key of a network with WPA2, as in J.4.
pub fn key_of_password(password: &str, network: &[u8]) -> Key {
    let mut key = Key::default();
    pbkdf2::pbkdf2_hmac::<Sha1>(password.as_bytes(), network, 4096, &mut *key);
    key
}

pub fn mic_sha1(key: &[u8; 16], data: &[&[u8]]) -> [u8; 16] {
    let hash = hmac_sha1(key, data);
    hash[..16].try_into().expect("20 bytes")
}

pub fn mic_cmac(key: &[u8; 16], data: &[&[u8]]) -> [u8; 16] {
    let mut mac = Cmac::<Aes128>::new(key.into());
    data.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().into()
}

/// Undoes the key wrap of RFC 3394, or finds out that the key is another one.
pub fn unwrap(key: &[u8; 16], data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut plain = Zeroizing::new(alloc::vec![0; data.len().checked_sub(8)?]);
    KwAes128::new(key.into())
        .unwrap_key(data, &mut plain)
        .ok()?;
    Some(plain)
}

/// Compares in a time that says nothing about the content.
pub fn is_same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

#[cfg(any(test, feature = "fake"))]
pub fn wrap(key: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut wrapped = alloc::vec![0; data.len() + 8];
    KwAes128::new(key.into())
        .wrap_key(data, &mut wrapped)
        .unwrap();
    wrapped
}

#[cfg(test)]
mod tests {
    use super::*;
    use hex_literal::hex;

    /// IEEE 802.11-2020, J.4.2.
    #[test]
    fn passwords_become_keys() {
        for (password, network, key) in [
            (
                "password",
                "IEEE",
                hex!("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"),
            ),
            (
                "ThisIsAPassword",
                "ThisIsASSID",
                hex!("0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af"),
            ),
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ",
                hex!("becb93866bb8c3832cb777c2f559807c8c59afcb6eae734885001300a981cc62"),
            ),
        ] {
            assert_eq!(*key_of_password(password, network.as_bytes()), key);
        }
    }

    /// IEEE 802.11-2020, J.3.2. The first block of 512 bits.
    #[test]
    fn the_prf_matches_the_standard() {
        let mut out = [0; 64];
        prf_sha1(&[0x0b; 20], "prefix", b"Hi There", &mut out);
        let expected = hex!(
            "bcd4c650b30b9684951829e0d75f9d54b862175ed9f00606e17d8da35402ffee
             75df78c3d31e0f889f012120c0862beb67753e7439ae242edb8373698356cf5a"
        );
        assert_eq!(out, expected);
        prf_sha1(b"Jefe", "prefix", b"what do ya want for nothing?", &mut out);
        let expected = hex!(
            "51f4de5b33f249adf81aeb713a3c20f4fe631446fabdfa58244759ae58ef9009
             a99abf4eac2ca5fa87e692c440eb40023e7babb206d61de7b92f41529092b8fc"
        );
        assert_eq!(out, expected);
    }

    /// RFC 4493, 4.
    #[test]
    fn the_cmac_matches_its_rfc() {
        let key = hex!("2b7e151628aed2a6abf7158809cf4f3c");
        let data = hex!(
            "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411"
        );
        let mac = |length: usize| mic_cmac(&key, &[&data[..length / 2], &data[length / 2..length]]);
        assert_eq!(mac(0), hex!("bb1d6929e95937287fa37d129b756746"));
        assert_eq!(mac(16), hex!("070a16b46b4d4144f79bdd9dd04a287c"));
        assert_eq!(mac(40), hex!("dfa66747de9ae63030ca32611497c827"));
    }

    /// RFC 3394, 4.1.
    #[test]
    fn wrapped_keys_open_only_with_their_key() {
        let key = hex!("000102030405060708090a0b0c0d0e0f");
        let plain = hex!("00112233445566778899aabbccddeeff");
        let mut wrapped = hex!("1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5");
        assert_eq!(wrap(&key, &plain), wrapped);
        assert_eq!(unwrap(&key, &wrapped).unwrap()[..], plain);
        wrapped[9] ^= 1;
        assert!(unwrap(&key, &wrapped).is_none());
        for length in 0..40 {
            assert!(unwrap(&key, &[7; 40][..length]).is_none());
        }
    }
}
