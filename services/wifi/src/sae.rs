//! The proof of a password in WPA3, as IEEE 802.11-2020 has it in 12.4, with
//! the curve P-256, the only group that everybody has.

use alloc::vec::Vec;
use p256::elliptic_curve::array::Array;
use p256::elliptic_curve::consts::U48;
use p256::elliptic_curve::ops::{Reduce, ReduceNonZero};
use p256::elliptic_curve::point::{AffineCoordinates, DecompressPoint};
use p256::elliptic_curve::subtle::{Choice, ConditionallySelectable};
use p256::elliptic_curve::{Field, Group, PrimeField};
use p256::hash2curve::MapToCurve;
use p256::{AffinePoint, FieldBytes, NistP256, ProjectivePoint, Scalar};
use zeroize::Zeroizing;

use crate::crypto::{Key, hmac_sha256, is_same, kdf_sha256};

/// Group, scalar and point.
pub const COMMIT: usize = 2 + VALUES;
const VALUES: usize = 96;
const GROUP: [u8; 2] = 19_u16.to_le_bytes();
/// More rounds than any password needs, so that the time says nothing.
const ROUNDS: u8 = 40;

/// Address of the station and of the access point, in any order.
pub type Pair = [[u8; 6]; 2];

/// The point of a password, found by trying. Every access point with WPA3
/// can do this.
pub fn point_by_trying(password: &str, pair: Pair) -> ProjectivePoint {
    let addresses = larger_first(pair);
    let mut found = Choice::from(0);
    let mut point = AffinePoint::IDENTITY;
    for round in 1..=ROUNDS {
        let seed = Key::new(hmac_sha256(&addresses, &[password.as_bytes(), &[round]]));
        let mut x = FieldBytes::default();
        kdf_sha256(&*seed, "SAE Hunting and Pecking", &PRIME, &mut x);
        let this = AffinePoint::decompress(&x, Choice::from(seed[31] & 1));
        let is_first = this.is_some() & !found;
        let this = this.unwrap_or(AffinePoint::GENERATOR);
        point = AffinePoint::conditional_select(&point, &this, is_first);
        found |= is_first;
    }
    point.into()
}

/// The point of a password, calculated without a loop.
pub fn point_by_hash(password: &str, network: &[u8], pair: Pair) -> ProjectivePoint {
    let seed = Key::new(hmac_sha256(network, &[password.as_bytes()]));
    let point = [
        &b"SAE Hash to Element u1 P1"[..],
        b"SAE Hash to Element u2 P2",
    ]
    .map(|label| {
        let mut value = Zeroizing::new([0; 64]);
        let first = hmac_sha256(&*seed, &[label, &[1]]);
        value[..32].copy_from_slice(&first);
        value[32..].copy_from_slice(&hmac_sha256(&*seed, &[&first, label, &[2]]));
        let value = Array::<u8, U48>::try_from(&value[..48]).expect("48 bytes");
        NistP256::map_to_curve(Reduce::reduce(&value))
    });
    let value = hmac_sha256(&[0; 32], &[&larger_first(pair)]);
    (point[0] + point[1]) * Scalar::reduce_nonzero(&FieldBytes::from(value))
}

fn larger_first([a, b]: Pair) -> [u8; 12] {
    let mut both = [0; 12];
    both[..6].copy_from_slice(&a.max(b));
    both[6..].copy_from_slice(&a.min(b));
    both
}

/// What this side has said, until the answer comes.
pub struct Commit {
    point: ProjectivePoint,
    secret: Zeroizing<[Scalar; 1]>,
    scalar: Scalar,
    values: [u8; VALUES],
}

impl Commit {
    /// Nothing comes out if the random numbers are useless.
    pub fn new(point: ProjectivePoint, random: &[[u8; 48]; 2]) -> Option<Self> {
        let [secret, mask] = random.map(|it| Scalar::reduce(&Array::<u8, U48>::from(it)));
        let scalar = secret + mask;
        let element = -(point * mask);
        let is_useless = [secret, mask, scalar, scalar - Scalar::ONE]
            .iter()
            .any(|it| bool::from(it.is_zero()));
        (!is_useless).then(|| Self {
            point,
            secret: Zeroizing::new([secret]),
            scalar,
            values: values(scalar, element),
        })
    }

    pub fn frame(&self) -> Vec<u8> {
        [&GROUP[..], &self.values].concat()
    }

    pub fn receive(&self, commit: &[u8; COMMIT]) -> Option<Proof> {
        let peer: [u8; VALUES] = commit[2..].try_into().expect("96 bytes");
        if commit[..2] != GROUP || peer == self.values {
            return None;
        }
        let part = |at: usize| FieldBytes::try_from(&peer[at..at + 32]).expect("32 bytes");
        let scalar = Option::<Scalar>::from(Scalar::from_repr(part(0)))?;
        let element = AffinePoint::from_coordinates(&part(32), &part(64)).into_option()?;
        if bool::from(scalar.is_zero()) || scalar == Scalar::ONE {
            return None;
        }
        let shared = (self.point * scalar + ProjectivePoint::from(element)) * self.secret[0];
        if bool::from(shared.is_identity()) {
            return None;
        }
        let seed = Key::new(hmac_sha256(&[0; 32], &[&shared.to_affine().x()]));
        let sum = (self.scalar + scalar).to_repr();
        let mut keys = Zeroizing::new([0; 64]);
        kdf_sha256(&*seed, "SAE KCK and PMK", &sum, &mut *keys);
        let mut proof = Proof {
            confirm: Key::default(),
            key: Key::default(),
            own: self.values,
            peer,
        };
        proof.confirm.copy_from_slice(&keys[..32]);
        proof.key.copy_from_slice(&keys[32..]);
        Some(proof)
    }
}

fn values(scalar: Scalar, element: ProjectivePoint) -> [u8; VALUES] {
    let element = element.to_affine();
    let mut values = [0; VALUES];
    values[..32].copy_from_slice(&scalar.to_repr());
    values[32..64].copy_from_slice(&element.x());
    values[64..].copy_from_slice(&element.y());
    values
}

/// Both sides have the same key if they know the same password.
pub struct Proof {
    confirm: Key,
    pub key: Key,
    own: [u8; VALUES],
    peer: [u8; VALUES],
}

impl Proof {
    pub fn frame(&self, number: u16) -> Vec<u8> {
        let number = number.to_le_bytes();
        let hash = hmac_sha256(&*self.confirm, &[&number, &self.own, &self.peer]);
        [&number[..], &hash].concat()
    }

    pub fn is_right(&self, confirm: &[u8]) -> bool {
        let Some((number, hash)) = confirm.split_first_chunk::<2>() else {
            return false;
        };
        let expected = hmac_sha256(&*self.confirm, &[number, &self.peer, &self.own]);
        hash.first_chunk::<32>()
            .is_some_and(|it| is_same(it, &expected))
    }
}

const PRIME: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
];

#[cfg(test)]
mod tests {
    use super::*;
    use hex_literal::hex;

    const LOCAL: [u8; 6] = hex!("4d3f2fffe387");
    const PEER: [u8; 6] = hex!("a5d8aa958e3c");
    const PASSWORD: &str = "mekmitasdigoat";

    fn wide(value: [u8; 32]) -> [u8; 48] {
        let mut wide = [0; 48];
        wide[16..].copy_from_slice(&value);
        wide
    }

    /// IEEE 802.11-2020, J.10.
    #[test]
    fn the_exchange_matches_the_standard() {
        let point = point_by_trying(PASSWORD, [LOCAL, PEER]);
        let random = [
            hex!("992465fd3daa3c60aa6565b7f62a2a7f2e12dd12f198faf4fbed89d7ff1ace94"),
            hex!("9507a90f777a044d6a0830b91ea3d5dd70bece44e1acffb86983b5e1bf9fb322"),
        ];
        let commit = Commit::new(point, &random.map(wide)).unwrap();
        let expected = hex!(
            "13002e2c0f0db52440ad146d967114ce005ce1eab0aa2c2e5c2871b774f6c2575c65
             d5ad9e00829707aa36ba8b859738fc961d08243505f47c035376d7ac4bc8d7b95083
             bf43827d0fc31ed778dd3671fd21a46d1091d64b6f9a1e1272621325dbe1"
        );
        assert_eq!(commit.frame(), expected);
        let peer = hex!(
            "1300591b96f3397fb945100848e7b550543b6720d88337ee93fc49fd6df7e08b5223
             e71b9bb048d3873f20556953a96c91536fd8ee6ca9b4a68a148b056a909be03e83ae
             208f60f8ef5537858074db06687032399862999b511e0a1552a5fea317c2"
        );
        let proof = commit.receive(&peer).unwrap();
        let confirm = hex!("1e733f6d9bd53256287304338831b09a39406d121017073a5c30db36f36cb81a");
        let key = hex!("4e4dfab1a2dd8ac1a91790f953faaa452ae5c6873ab75b63605ba663f8a7fe59");
        assert_eq!(*proof.confirm, confirm);
        assert_eq!(*proof.key, key);
    }

    /// The same annex. The identifier of the password follows the password.
    #[test]
    fn the_hash_matches_the_standard() {
        let pair = [hex!("00095b66ec1e"), hex!("000b6bd90246")];
        let point = point_by_hash("mekmitasdigoatpsk4internet", b"byteme", pair).to_affine();
        let x = hex!("c93049b9e64000f848201649e999f2b5c22dea69b5632c9df4d633b8aa1f6c1e");
        let y = hex!("73634e94b53d82e7383a8d258199d9dc1a5ee8269d060382ccbf33e614ff59a0");
        assert_eq!((point.x().0, point.y().0), (x, y));
    }

    fn sides(passwords: [&str; 2]) -> [Commit; 2] {
        let pairs = [[LOCAL, PEER], [PEER, LOCAL]];
        [0, 1].map(|side| {
            let point = point_by_hash(passwords[side], b"Home", pairs[side]);
            let random = [[side as u8 + 1; 48], [side as u8 + 7; 48]];
            Commit::new(point, &random).unwrap()
        })
    }

    #[test]
    fn only_the_same_password_agrees() {
        for (passwords, agree) in [(["secret", "secret"], true), (["secret", "Secret"], false)] {
            let [a, b] = sides(passwords);
            let proof = a.receive(&b.frame().try_into().unwrap()).unwrap();
            let other = b.receive(&a.frame().try_into().unwrap()).unwrap();
            assert_eq!(proof.key == other.key, agree);
            assert_eq!(proof.is_right(&other.frame(3)), agree);
            assert!(!proof.is_right(&proof.frame(3)));
            assert!(!proof.is_right(&other.frame(3)[..33]) && !proof.is_right(&[]));
        }
    }

    #[test]
    fn tricks_in_the_commit_are_refused() {
        let [a, b] = sides(["secret"; 2]);
        let good: [u8; COMMIT] = b.frame().try_into().unwrap();
        assert!(a.receive(&good).is_some());
        assert!(a.receive(&a.frame().try_into().unwrap()).is_none());
        let changed = |at: usize, bytes: &[u8]| {
            let mut bad = good;
            bad[at..at + bytes.len()].copy_from_slice(bytes);
            a.receive(&bad).is_none()
        };
        assert!(changed(0, &[20]));
        assert!(changed(2, &[0; 32]));
        assert!(changed(2, &FieldBytes::from(Scalar::ONE)));
        assert!(changed(2, &[0xff; 32]));
        assert!(changed(34, &[0; 64]));
        assert!(changed(34, &[good[34] ^ 1]));
        assert!(changed(34, &[0xff; 32]));
    }
}
