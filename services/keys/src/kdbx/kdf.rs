//! Makes the key from the passphrase, slowly, so that guessing takes long.

use aes::{
    Aes256,
    cipher::{BlockCipherEncrypt, KeyInit},
};
use alloc::vec::Vec;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use evolos_protocol::KeyFileFault;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::Reader;

/// More than KeePassXC takes unless a person changes it.
const MOST_MEMORY: u64 = 256 << 20;
/// What KeePassXC uses if nobody changes it.
const USUAL_MEMORY: u64 = 64 << 20;
/// Bytes that Argon2 fills in all rounds together.
const MOST_FILLED: u64 = 64 << 30;
const MOST_ROUNDS: u64 = 500_000_000;
/// The upper half is the version that counts.
const DICTIONARY: u16 = 0x0100;

const AES: [u8; 16] = [
    0xC9, 0xD9, 0xF3, 0x9A, 0x62, 0x8A, 0x44, 0x60, 0xBF, 0x74, 0x0D, 0x08, 0xC1, 0x8A, 0x4F, 0xEA,
];
const ARGON2D: [u8; 16] = [
    0xEF, 0x63, 0x6D, 0xDF, 0x8C, 0x29, 0x44, 0x4B, 0x91, 0xF7, 0xA9, 0xA4, 0x03, 0xE3, 0x0A, 0x0C,
];
pub const ARGON2ID: [u8; 16] = [
    0x9E, 0x29, 0x8B, 0x19, 0x56, 0xDB, 0x47, 0x73, 0xB2, 0x3D, 0xFC, 0x3E, 0xC6, 0xF0, 0xA1, 0xE6,
];

/// Lends the memory that Argon2 needs.
pub trait Memory {
    /// `None` if there is not enough.
    fn blocks(&mut self, count: usize) -> Option<&mut [Block]>;
}

/// How many blocks to get for so many. There are only two sizes, so a cell that
/// cannot give memory back needs each of them once.
pub fn room(count: usize) -> usize {
    let [usual, most] = [USUAL_MEMORY, MOST_MEMORY].map(|size| size as usize / size_of::<Block>());
    if count <= usual {
        usual
    } else {
        most.max(count)
    }
}

pub enum Kdf {
    Argon2 {
        algorithm: Algorithm,
        version: Version,
        params: Params,
        salt: Vec<u8>,
    },
    Aes {
        seed: [u8; 32],
        rounds: u64,
    },
}

impl Kdf {
    pub fn read(data: &[u8]) -> Result<Self, KeyFileFault> {
        let values = Values::read(data).ok_or(KeyFileFault::Damaged)?;
        values.kdf().ok_or(KeyFileFault::Damaged)?
    }

    pub fn derive(
        &self,
        secret: &[u8; 32],
        memory: &mut impl Memory,
    ) -> Result<Zeroizing<[u8; 32]>, KeyFileFault> {
        let mut key = Zeroizing::new([0; 32]);
        match self {
            Kdf::Argon2 {
                algorithm,
                version,
                params,
                salt,
            } => {
                let count = params.block_count();
                let blocks = memory.blocks(count).ok_or(KeyFileFault::TooCostly)?;
                let argon2 = Argon2::new(*algorithm, *version, params.clone());
                let result = argon2.hash_password_into_with_memory(
                    secret,
                    salt,
                    key.as_mut_slice(),
                    &mut *blocks,
                );
                blocks.fill(Block::default());
                result.map_err(|_| KeyFileFault::Damaged)?;
            }
            Kdf::Aes { seed, rounds } => {
                let cipher = Aes256::new(seed.into());
                let mut halves = Zeroizing::new(*secret);
                for half in halves.as_chunks_mut::<16>().0 {
                    for _ in 0..*rounds {
                        cipher.encrypt_block(half.into());
                    }
                }
                *key = Sha256::digest(*halves).into();
            }
        }
        Ok(key)
    }
}

/// Values with names, as the head has them for the KDF.
struct Values<'a>(Vec<(&'a [u8], &'a [u8])>);

impl<'a> Values<'a> {
    fn read(data: &'a [u8]) -> Option<Self> {
        let mut rest = Reader(data);
        let version = u16::from_le_bytes(rest.take(2)?.try_into().ok()?);
        if version >> 8 != DICTIONARY >> 8 {
            return None;
        }
        let mut values = Vec::new();
        loop {
            // The type follows from the name.
            if rest.take(1)? == [0] {
                return Some(Values(values));
            }
            let size = rest.long()?;
            let name = rest.take(size as usize)?;
            let size = rest.long()?;
            values.push((name, rest.take(size as usize)?));
        }
    }

    fn get(&self, name: &str) -> Option<&'a [u8]> {
        let mut values = self.0.iter();
        let (_, value) = values.find(|(other, _)| *other == name.as_bytes())?;
        Some(value)
    }

    fn long(&self, name: &str) -> Option<u32> {
        Some(u32::from_le_bytes(self.get(name)?.try_into().ok()?))
    }

    fn quad(&self, name: &str) -> Option<u64> {
        Some(u64::from_le_bytes(self.get(name)?.try_into().ok()?))
    }

    /// `None` if something is missing or makes no sense.
    fn kdf(&self) -> Option<Result<Kdf, KeyFileFault>> {
        let kind = self.get("$UUID")?;
        let algorithm = match () {
            _ if kind == ARGON2D => Algorithm::Argon2d,
            _ if kind == ARGON2ID => Algorithm::Argon2id,
            _ if kind == AES => {
                let rounds = self.quad("R")?;
                if rounds > MOST_ROUNDS {
                    return Some(Err(KeyFileFault::TooCostly));
                }
                let seed = self.get("S")?.try_into().ok()?;
                return Some(Ok(Kdf::Aes { seed, rounds }));
            }
            _ => return Some(Err(KeyFileFault::Unsupported)),
        };
        let (memory, rounds) = (self.quad("M")?, self.quad("I")?);
        if memory > MOST_MEMORY || memory.saturating_mul(rounds) > MOST_FILLED {
            return Some(Err(KeyFileFault::TooCostly));
        }
        let version = Version::try_from(self.long("V")?).ok()?;
        let params = Params::new(
            (memory / 1024) as u32,
            u32::try_from(rounds).ok()?,
            self.long("P")?,
            None,
        );
        Some(Ok(Kdf::Argon2 {
            algorithm,
            version,
            params: params.ok()?,
            salt: self.get("S")?.into(),
        }))
    }
}
