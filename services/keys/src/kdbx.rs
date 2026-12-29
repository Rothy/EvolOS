//! Reads and writes files with passwords as KeePassXC and other programs write them:
//! version 4 of KDBX, opened with a passphrase alone.
//! Source: <https://keepass.info/help/kb/kdbx.html>.

mod content;
mod edit;
mod kdf;
#[cfg(test)]
pub mod tests;
pub mod write;

use aes::Aes256;
use alloc::{string::String, vec::Vec};
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, StreamCipher, block_padding::Pkcs7};
use chacha20::ChaCha20;
use evolos_protocol::KeyFileFault;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256, Sha512};
use zeroize::{Zeroize, Zeroizing};

use kdf::{ARGON2ID, Kdf};
pub use kdf::{Memory, room};

const SIGNATURE: [u8; 8] = [0x03, 0xD9, 0xA2, 0x9A, 0x67, 0xFB, 0x4B, 0xB5];
const VERSION: u16 = 4;
const AES_256_CBC: [u8; 16] = [
    0x31, 0xC1, 0xF2, 0xE6, 0xBF, 0x71, 0x43, 0x50, 0xBE, 0x58, 0x05, 0x21, 0x6A, 0xFC, 0x5A, 0xFF,
];
const CHACHA20: [u8; 16] = [
    0xD6, 0x03, 0x8A, 0x2B, 0x8B, 0x6F, 0x4C, 0xB5, 0xA5, 0x24, 0x33, 0x9A, 0x31, 0xDB, 0xB5, 0x9A,
];
const TAG: usize = 32;

/// What a person wrote into one entry.
pub struct Entry {
    pub user: String,
    pub url: String,
    pub password: Zeroizing<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    WrongPassphrase,
    Fault(KeyFileFault),
}

impl From<KeyFileFault> for Refusal {
    fn from(fault: KeyFileFault) -> Self {
        Refusal::Fault(fault)
    }
}

enum Cipher {
    Aes([u8; 16]),
    ChaCha20([u8; 12]),
}

/// What came of the passphrase, slowly. It opens a file as long as nobody
/// chooses another passphrase or salt.
pub struct Derived(Zeroizing<[u8; 32]>);

/// A file whose head makes sense.
pub struct Locked<'a> {
    head: &'a [u8],
    head_tag: &'a [u8],
    /// The rest of the file.
    blocks: &'a [u8],
    cipher: Cipher,
    is_packed: bool,
    seed: [u8; 32],
    kdf: Kdf,
}

impl<'a> Locked<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self, KeyFileFault> {
        let mut rest = Reader(data);
        if rest.take(SIGNATURE.len()) != Some(&SIGNATURE) {
            return Err(KeyFileFault::Unsupported);
        }
        let version = rest.long().ok_or(KeyFileFault::Damaged)?;
        if (version >> 16) as u16 != VERSION {
            return Err(KeyFileFault::Unsupported);
        }
        let fields = Fields::read(&mut rest).ok_or(KeyFileFault::Damaged)?;
        let head = &data[..data.len() - rest.0.len()];
        let hash = rest.take(TAG).ok_or(KeyFileFault::Damaged)?;
        if Sha256::digest(head)[..] != *hash {
            return Err(KeyFileFault::Damaged);
        }
        Ok(Locked {
            head,
            head_tag: rest.take(TAG).ok_or(KeyFileFault::Damaged)?,
            blocks: rest.0,
            cipher: fields.cipher()?,
            is_packed: match fields.packing {
                0 => false,
                1 => true,
                _ => return Err(KeyFileFault::Unsupported),
            },
            seed: fields.seed.try_into().map_err(|_| KeyFileFault::Damaged)?,
            kdf: Kdf::read(fields.kdf)?,
        })
    }

    /// Takes as long as the program that wrote the file wanted it to.
    pub fn derive(
        &self,
        passphrase: &str,
        memory: &mut impl Memory,
    ) -> Result<Derived, KeyFileFault> {
        let hash = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(passphrase)));
        let secret = Zeroizing::new(<[u8; 32]>::from(Sha256::digest(*hash)));
        self.kdf.derive(&secret, memory).map(Derived)
    }

    pub fn open(&self, derived: &Derived) -> Result<Vec<Entry>, Refusal> {
        Ok(content::read(&self.content(derived)?)?)
    }

    /// The second head and the document.
    fn content(&self, derived: &Derived) -> Result<Zeroizing<Vec<u8>>, Refusal> {
        let tags = self.tags(derived);
        tag(&tags, u64::MAX)
            .chain_update(self.head)
            .verify_slice(self.head_tag)
            .map_err(|_| Refusal::WrongPassphrase)?;
        let data = self.decrypt(&self.key(derived), &tags)?;
        Ok(match self.is_packed {
            true => content::unpack(&data)?,
            false => data,
        })
    }

    fn tags(&self, derived: &Derived) -> Zeroizing<[u8; 64]> {
        let tags = Sha512::new()
            .chain_update(self.seed)
            .chain_update(*derived.0)
            .chain_update([1]);
        Zeroizing::new(tags.finalize().into())
    }

    fn key(&self, derived: &Derived) -> Zeroizing<[u8; 32]> {
        let key = Sha256::new()
            .chain_update(self.seed)
            .chain_update(*derived.0);
        Zeroizing::new(key.finalize().into())
    }

    fn decrypt(&self, key: &[u8; 32], tags: &[u8; 64]) -> Result<Zeroizing<Vec<u8>>, KeyFileFault> {
        let mut data = self.joined(tags).ok_or(KeyFileFault::Damaged)?;
        match &self.cipher {
            Cipher::ChaCha20(nonce) => {
                ChaCha20::new(key.into(), nonce.into()).apply_keystream(&mut data);
            }
            Cipher::Aes(start) => {
                let cipher = cbc::Decryptor::<Aes256>::new(key.into(), start.into());
                let plain = cipher.decrypt_padded::<Pkcs7>(&mut data);
                let bytes = plain.map_err(|_| KeyFileFault::Damaged)?.len();
                data.truncate(bytes);
            }
        }
        Ok(data)
    }

    /// Everything between the marks of the blocks, if all of it is genuine.
    fn joined(&self, tags: &[u8; 64]) -> Option<Zeroizing<Vec<u8>>> {
        // It must not grow, because that would leave a copy behind.
        let mut data = Zeroizing::new(Vec::with_capacity(self.blocks.len()));
        let mut rest = Reader(self.blocks);
        for index in 0_u64.. {
            let expected = rest.take(TAG)?;
            let size = rest.long()?;
            let block = rest.take(size as usize)?;
            tag(tags, index)
                .chain_update(index.to_le_bytes())
                .chain_update(size.to_le_bytes())
                .chain_update(block)
                .verify_slice(expected)
                .ok()?;
            if block.is_empty() {
                break;
            }
            data.extend(block);
        }
        Some(data)
    }
}

/// The head has the number `u64::MAX`.
fn tag(tags: &[u8; 64], index: u64) -> Hmac<Sha256> {
    let mut key = Sha512::new()
        .chain_update(index.to_le_bytes())
        .chain_update(tags)
        .finalize();
    let tag = Hmac::new_from_slice(&key).expect("any length is right");
    key.as_mut_slice().zeroize();
    tag
}

/// Those of the head that matter.
#[derive(Default)]
struct Fields<'a> {
    cipher: &'a [u8],
    packing: u32,
    seed: &'a [u8],
    nonce: &'a [u8],
    kdf: &'a [u8],
}

impl<'a> Fields<'a> {
    fn read(rest: &mut Reader<'a>) -> Option<Self> {
        let mut fields = Fields::default();
        loop {
            let (kind, value) = rest.field()?;
            match kind {
                0 => return Some(fields),
                2 => fields.cipher = value,
                3 => fields.packing = u32::from_le_bytes(value.try_into().ok()?),
                4 => fields.seed = value,
                7 => fields.nonce = value,
                11 => fields.kdf = value,
                _ => {}
            }
        }
    }

    fn cipher(&self) -> Result<Cipher, KeyFileFault> {
        let nonce = self.nonce;
        let cipher = if self.cipher == AES_256_CBC {
            nonce.try_into().map(Cipher::Aes)
        } else if self.cipher == CHACHA20 {
            nonce.try_into().map(Cipher::ChaCha20)
        } else {
            return Err(KeyFileFault::Unsupported);
        };
        cipher.map_err(|_| KeyFileFault::Damaged)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, bytes: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(bytes)?;
        self.0 = rest;
        Some(taken)
    }

    fn long(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    /// One field of a head: its kind and its value.
    fn field(&mut self) -> Option<(u8, &'a [u8])> {
        let kind = self.take(1)?[0];
        let size = self.long()?;
        Some((kind, self.take(size as usize)?))
    }
}
