//! Writes a file again after one entry changed, or a new one. What EvolOS does
//! not know stays as it is, and every file is read back before anybody gets it.

#[cfg(test)]
mod tests;

use aes::Aes256;
use alloc::vec::Vec;
use base64ct::{Base64, Encoding};
use cbc::cipher::{BlockModeEncrypt, KeyIvInit, StreamCipher, block_padding::Pkcs7};
use chacha20::ChaCha20;
use evolos_protocol::{KeepProblem, MAX_KEY_FILE};
use evolos_saved::checksum;
use hmac::Mac;
use miniz_oxide::deflate::compress_to_vec;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::{
    AES_256_CBC, ARGON2ID, Cipher, Derived, Locked, Memory, Reader, SIGNATURE,
    content::{Book, CHACHA20, Content},
    edit::{self, Network, joined},
    tag,
};
use crate::entries;

/// Fills with random numbers. False if there are none.
pub type Random = fn(&mut [u8]) -> bool;

const HEAD_SEED: u8 = 4;
const HEAD_NONCE: u8 = 7;
const CONTENT_KEY: u8 = 2;
/// As KeePassXC does it. The packed content is always smaller than one block.
const LEVEL: u8 = 6;
/// What the key costs in a new file: 64 MB of memory, ten times.
const MEMORY: u64 = 64 << 20;
const ROUNDS: u64 = 10;

/// With the password of a network. An entry that is there already keeps the old
/// one in its history.
pub fn with_network(
    file: &[u8],
    derived: &Derived,
    network: &entries::Network,
    random: Random,
    date: Option<u64>,
) -> Result<Vec<u8>, KeepProblem> {
    if network.name.contains(char::is_control) {
        return Err(KeepProblem::NotUnderstood);
    }
    let locked = Locked::read(file).map_err(|_| KeepProblem::NotUnderstood)?;
    let data = locked.content(derived);
    let data = data.map_err(|_| KeepProblem::NotUnderstood)?;
    let network = Network {
        joins: network.joins,
        name: &network.name,
        password: &network.password,
        id: fresh(random)?,
        date,
    };
    sealed(&locked, derived, &data, random, |book| {
        edit::with_network(book, &network)
    })
}

/// An empty file, as other programs make one.
pub fn new_file(
    passphrase: &str,
    memory: &mut impl Memory,
    random: Random,
) -> Result<(Vec<u8>, Derived), KeepProblem> {
    let mut head = Vec::from(SIGNATURE);
    head.extend([0, 0, 4, 0]);
    put(&mut head, 2, &AES_256_CBC);
    put(&mut head, 3, &1_u32.to_le_bytes());
    put(&mut head, HEAD_SEED, &fresh::<32>(random)?);
    put(&mut head, HEAD_NONCE, &fresh::<16>(random)?);
    put(&mut head, 11, &costs(&fresh(random)?));
    put(&mut head, 0, b"\r\n\r\n");
    let mut content = Vec::new();
    put(&mut content, 1, &CHACHA20);
    put(&mut content, CONTENT_KEY, &fresh::<64>(random)?);
    put(&mut content, 0, &[]);
    let id = Base64::encode_string(&fresh::<16>(random)?);
    content.extend(DOCUMENT[0].as_bytes());
    content.extend(id.as_bytes());
    content.extend(DOCUMENT[1].as_bytes());

    // Only its head counts. The rest is written below.
    let mut blank = head.clone();
    blank.extend(Sha256::digest(&head));
    blank.extend([0; 32]);
    let locked = Locked::read(&blank).map_err(|_| KeepProblem::NotUnderstood)?;
    let derived = locked.derive(passphrase, memory);
    let derived = derived.map_err(|_| KeepProblem::Memory)?;
    let file = sealed(&locked, &derived, &content, random, edit::unchanged)?;
    Ok((file, derived))
}

const DOCUMENT: [&str; 2] = [
    "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\
     <KeePassFile><Meta><Generator>EvolOS</Generator>\
     <DatabaseName>EvolOS</DatabaseName>\
     <MemoryProtection><ProtectTitle>False</ProtectTitle>\
     <ProtectUserName>False</ProtectUserName><ProtectPassword>True</ProtectPassword>\
     <ProtectURL>False</ProtectURL><ProtectNotes>False</ProtectNotes></MemoryProtection>\
     <RecycleBinEnabled>True</RecycleBinEnabled>\
     <RecycleBinUUID>AAAAAAAAAAAAAAAAAAAAAA==</RecycleBinUUID>\
     <HistoryMaxItems>10</HistoryMaxItems><HistoryMaxSize>6291456</HistoryMaxSize>\
     </Meta><Root><Group><UUID>",
    "</UUID><Name>EvolOS</Name><IconID>48</IconID></Group>\
     <DeletedObjects></DeletedObjects></Root></KeePassFile>",
];

/// The dictionary of the KDF: Argon2id.
fn costs(salt: &[u8; 32]) -> Vec<u8> {
    const LONG: u8 = 0x04;
    const QUAD: u8 = 0x05;
    const BYTES: u8 = 0x42;
    let mut all = Vec::from([0, 1]);
    for (kind, name, value) in [
        (BYTES, "$UUID", &ARGON2ID[..]),
        (BYTES, "S", salt),
        (LONG, "P", &1_u32.to_le_bytes()),
        (QUAD, "M", &MEMORY.to_le_bytes()),
        (QUAD, "I", &ROUNDS.to_le_bytes()),
        (LONG, "V", &0x13_u32.to_le_bytes()),
    ] {
        put(&mut all, kind, name.as_bytes());
        all.extend((value.len() as u32).to_le_bytes());
        all.extend(value);
    }
    all.push(0);
    all
}

fn put(head: &mut Vec<u8>, kind: u8, value: &[u8]) {
    head.push(kind);
    head.extend((value.len() as u32).to_le_bytes());
    head.extend(value);
}

fn fresh<const N: usize>(random: Random) -> Result<[u8; N], KeepProblem> {
    let mut bytes = [0; N];
    match random(&mut bytes) {
        true => Ok(bytes),
        false => Err(KeepProblem::Random),
    }
}

/// Changes the document and hides everything with new random numbers. The slow
/// part of the key stays, because a new one would need the passphrase.
fn sealed(
    old: &Locked,
    derived: &Derived,
    data: &[u8],
    random: Random,
    change: impl for<'a> FnOnce(&Book<'a>) -> Option<Vec<edit::Piece<'a>>>,
) -> Result<Vec<u8>, KeepProblem> {
    const NOT_UNDERSTOOD: KeepProblem = KeepProblem::NotUnderstood;
    let content = Content::read(data).map_err(|_| NOT_UNDERSTOOD)?;
    let book = content.book().map_err(|_| NOT_UNDERSTOOD)?;
    let pieces = change(&book).ok_or(NOT_UNDERSTOOD)?;

    let mut inner = Zeroizing::new(Vec::with_capacity(content.fields.len() + 64));
    let key = Zeroizing::new(fresh::<64>(random)?);
    let mut fields = Reader(content.fields);
    while let Some((kind, value)) = fields.field() {
        let is_key = kind == CONTENT_KEY;
        put(&mut inner, kind, if is_key { &key[..] } else { value });
    }
    let stream = Content::read(&inner).map_err(|_| NOT_UNDERSTOOD)?.stream();
    let document = joined(&pieces, Some(stream));
    let mut plain = Zeroizing::new(Vec::with_capacity(inner.len() + document.len()));
    plain.extend(inner.iter());
    plain.extend(document.iter());

    let head = new_head(old.head, random)?;
    let mut file = head.clone();
    file.extend(Sha256::digest(&head));
    file.extend([0; 32]);
    let place = head.len() + 32;
    let new = Locked::read(&file).map_err(|_| NOT_UNDERSTOOD)?;
    let (key, tags) = (new.key(derived), new.tags(derived));
    let packed = match new.is_packed {
        true => pack(&plain),
        false => plain,
    };
    let block = encrypt(&new.cipher, &key, &packed);
    let head_tag = tag(&tags, u64::MAX).chain_update(&head).finalize();
    file[place..].copy_from_slice(&head_tag.into_bytes());
    for (index, block) in [&block[..], &[]].into_iter().enumerate() {
        let size = (block.len() as u32).to_le_bytes();
        let genuine = tag(&tags, index as u64)
            .chain_update((index as u64).to_le_bytes())
            .chain_update(size)
            .chain_update(block);
        file.extend(genuine.finalize().into_bytes());
        file.extend(size);
        file.extend(block);
    }
    if file.len() > MAX_KEY_FILE {
        return Err(KeepProblem::TooLarge);
    }
    let is_same = says(&file, derived, &joined(&pieces, None));
    is_same.then_some(file).ok_or(NOT_UNDERSTOOD)
}

/// Whether the file opens and has exactly this document in it.
fn says(file: &[u8], derived: &Derived, expected: &[u8]) -> bool {
    let read = || {
        let data = Locked::read(file).ok()?.content(derived).ok()?;
        let content = Content::read(&data).ok()?;
        let book = content.book().ok()?;
        Some(joined(&edit::unchanged(&book)?, None))
    };
    read().is_some_and(|document| document[..] == *expected)
}

/// With another seed and another start of the cipher.
fn new_head(old: &[u8], random: Random) -> Result<Vec<u8>, KeepProblem> {
    let (start, fields) = old.split_at(SIGNATURE.len() + 4);
    let mut head = Vec::from(start);
    let mut fields = Reader(fields);
    while let Some((kind, value)) = fields.field() {
        let mut value = Vec::from(value);
        if matches!(kind, HEAD_SEED | HEAD_NONCE) && !random(&mut value) {
            return Err(KeepProblem::Random);
        }
        put(&mut head, kind, &value);
    }
    Ok(head)
}

fn encrypt(cipher: &Cipher, key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 16;
    match cipher {
        Cipher::ChaCha20(nonce) => {
            let mut data = data.to_vec();
            ChaCha20::new(key.into(), nonce.into()).apply_keystream(&mut data);
            data
        }
        Cipher::Aes(start) => {
            let mut all = Vec::with_capacity(data.len() + BLOCK);
            all.extend(data);
            all.resize(data.len() / BLOCK * BLOCK + BLOCK, 0);
            let cipher = cbc::Encryptor::<Aes256>::new(key.into(), start.into());
            let result = cipher.encrypt_padded::<Pkcs7>(&mut all, data.len());
            result.expect("there is room for the padding");
            all
        }
    }
}

/// Source: RFC 1952.
fn pack(data: &[u8]) -> Zeroizing<Vec<u8>> {
    const UNKNOWN_SYSTEM: u8 = 255;
    let mut all = Vec::from([0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, UNKNOWN_SYSTEM]);
    all.extend(compress_to_vec(data, LEVEL));
    all.extend(checksum(&[data]).to_le_bytes());
    all.extend((data.len() as u32).to_le_bytes());
    Zeroizing::new(all)
}
