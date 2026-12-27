//! Signatures as `ssh-keygen -Y sign` writes them, at the end of the text they
//! are for. Source: `PROTOCOL.sshsig` of OpenSSH.

use alloc::vec::Vec;
use evolos_secure::{is_publisher, is_signed};
use sha2::{Digest, Sha256, Sha512};

use crate::MAX_LIST;

/// What the list of a version is signed for. Nobody can use a signature for
/// something else.
pub const NAMESPACE: &str = "evolos-update";

const BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const END: &str = "-----END SSH SIGNATURE-----";
const MAGIC: &[u8] = b"SSHSIG";
const KIND: &[u8] = b"ssh-ed25519";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// Reads the line of a `.pub` file: the kind, the key and a name.
    pub fn read(line: &str) -> Option<PublicKey> {
        let mut words = line.split_ascii_whitespace();
        let is_kind = words.next()?.as_bytes() == KIND;
        let key = PublicKey::from_blob(&decode(words.next()?)?)?;
        is_kind.then_some(key)
    }

    fn from_blob(blob: &[u8]) -> Option<PublicKey> {
        let mut rest = blob;
        let is_kind = string(&mut rest)? == KIND;
        let key = string(&mut rest)?.try_into().ok()?;
        (is_kind && rest.is_empty() && is_publisher(&key)).then_some(PublicKey(key))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no signature that can be read.
    Unsigned,
    /// Somebody signed it whom we do not know.
    Stranger,
    /// The signature is for another text or for another purpose.
    Changed,
}

/// Returns the text without its signature, if the owner of one of the keys
/// signed exactly this text for this purpose.
pub fn open<'a>(data: &'a [u8], purpose: &str, keys: &[PublicKey]) -> Result<&'a str, Refusal> {
    let (text, signature) = split(data).ok_or(Refusal::Unsigned)?;
    let signature = Signature::read(&signature).ok_or(Refusal::Unsigned)?;
    if !keys.contains(&signature.key) {
        return Err(Refusal::Stranger);
    }
    let hash = match &*signature.hash {
        b"sha512" => Sha512::digest(text).to_vec(),
        b"sha256" => Sha256::digest(text).to_vec(),
        _ => return Err(Refusal::Unsigned),
    };
    let mut signed = Vec::from(MAGIC);
    for part in [
        &signature.purpose,
        &signature.reserved,
        &signature.hash,
        &hash,
    ] {
        signed.extend((part.len() as u32).to_be_bytes());
        signed.extend(part);
    }
    let is_ours = signature.purpose == purpose.as_bytes();
    if is_ours && is_signed(&signed, &signature.mark, &signature.key.0) {
        Ok(text)
    } else {
        Err(Refusal::Changed)
    }
}

fn split(data: &[u8]) -> Option<(&str, Vec<u8>)> {
    if data.len() > MAX_LIST {
        return None;
    }
    let data = core::str::from_utf8(data).ok()?;
    let (text, armor) = data.split_at(data.rfind(BEGIN)?);
    let armor = armor.strip_prefix(BEGIN)?.trim_end().strip_suffix(END)?;
    (text.is_empty() || text.ends_with('\n')).then_some((text, decode(armor)?))
}

struct Signature {
    key: PublicKey,
    purpose: Vec<u8>,
    reserved: Vec<u8>,
    hash: Vec<u8>,
    mark: [u8; 64],
}

impl Signature {
    fn read(blob: &[u8]) -> Option<Signature> {
        let mut rest = blob.strip_prefix(MAGIC)?.strip_prefix(&[0, 0, 0, 1])?;
        let key = PublicKey::from_blob(string(&mut rest)?)?;
        let mut next = || string(&mut rest).map(Vec::from);
        let (purpose, reserved, hash) = (next()?, next()?, next()?);
        let mut outer = string(&mut rest)?;
        let is_kind = string(&mut outer)? == KIND;
        let mark = string(&mut outer)?.try_into().ok()?;
        (is_kind && outer.is_empty() && rest.is_empty()).then_some(Signature {
            key,
            purpose,
            reserved,
            hash,
            mark,
        })
    }
}

/// The next part, which begins with its length.
fn string<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, behind) = rest.split_at_checked(4)?;
    let length = u32::from_be_bytes(length.try_into().ok()?) as usize;
    let (part, behind) = behind.split_at_checked(length)?;
    *rest = behind;
    Some(part)
}

/// Base64 with line breaks.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let (mut bits, mut count, mut has_ended) = (0u32, 0, false);
    for byte in text.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                has_ended = true;
                continue;
            }
            _ => return None,
        };
        if has_ended {
            return None;
        }
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            data.push((bits >> count) as u8);
        }
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use evolos_secure::Publisher;

    use super::*;

    /// Made with `ssh-keygen` for this test. Its private half was thrown away.
    const LINE: &str = include_str!("../tests/key.pub");
    const SIGNED: &str = include_str!("../tests/signed.txt");

    fn encode(data: &[u8]) -> String {
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let group = |part: &[u8]| {
            let bits = (0..3).fold(0, |bits, at| {
                bits << 8 | u32::from(*part.get(at).unwrap_or(&0))
            });
            let letter = |at: usize| match at <= part.len() {
                true => LETTERS[(bits >> (18 - 6 * at)) as usize & 63] as char,
                false => '=',
            };
            [letter(0), letter(1), letter(2), letter(3)]
        };
        data.chunks(3).flat_map(group).collect()
    }

    fn part(data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32).to_be_bytes()[..], data].concat()
    }

    fn key(publisher: &Publisher) -> PublicKey {
        PublicKey(publisher.public())
    }

    fn sign(text: &str, purpose: &str, publisher: &Publisher) -> Vec<u8> {
        let hash = Sha512::digest(text);
        let head = [part(purpose.as_bytes()), part(b""), part(b"sha512")].concat();
        let mark = publisher.sign(&[MAGIC, &head, &part(&hash)].concat());
        let public = [part(KIND), part(&publisher.public())].concat();
        let mark = [part(KIND), part(&mark)].concat();
        let blob = [MAGIC, &[0, 0, 0, 1], &part(&public), &head, &part(&mark)].concat();
        format!("{text}{BEGIN}\n{}\n{END}\n", encode(&blob)).into()
    }

    #[test]
    fn what_ssh_keygen_signed_is_accepted() {
        let key = PublicKey::read(LINE).unwrap();
        let text = open(SIGNED.as_bytes(), NAMESPACE, &[key]).unwrap();
        assert!(SIGNED.starts_with(text) && text.ends_with('\n'));
        let changed = SIGNED.replacen("number 1", "number 2", 1);
        let refused = open(changed.as_bytes(), NAMESPACE, &[key]);
        assert_eq!(refused, Err(Refusal::Changed));
    }

    #[test]
    fn only_known_people_can_sign() {
        let [one, two] = [1, 2].map(|number| Publisher::from_private([number; 32]));
        let data = sign("text\n", NAMESPACE, &one);
        let both = [key(&two), key(&one)];
        assert_eq!(open(&data, NAMESPACE, &both), Ok("text\n"));
        for keys in [&both[..1], &[]] {
            assert_eq!(open(&data, NAMESPACE, keys), Err(Refusal::Stranger));
        }
    }

    #[test]
    fn a_signature_for_something_else_is_refused() {
        let one = Publisher::from_private([1; 32]);
        for purpose in ["file", "evolos-driver", ""] {
            let data = sign("text\n", purpose, &one);
            assert_eq!(open(&data, NAMESPACE, &[key(&one)]), Err(Refusal::Changed));
        }
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        let one = Publisher::from_private([1; 32]);
        let data = sign("number 1\n", NAMESPACE, &one);
        for index in 0..data.len() - 1 {
            for bit in [0x01, 0x20] {
                let mut changed = data.clone();
                changed[index] ^= bit;
                let opened = open(&changed, NAMESPACE, &[key(&one)]);
                assert!(opened.is_err() || opened == Ok("number 1\n"), "{index}");
            }
        }
    }

    #[test]
    fn half_a_signature_is_none() {
        let one = Publisher::from_private([1; 32]);
        let data = sign("text\n", NAMESPACE, &one);
        let whole = data.len() - 1;
        for length in 0..whole {
            let opened = open(&data[..length], NAMESPACE, &[key(&one)]);
            assert_eq!(opened, Err(Refusal::Unsigned), "{length}");
        }
        let long = [&b"x".repeat(MAX_LIST)[..], b"\n", &data].concat();
        assert_eq!(open(&long, NAMESPACE, &[key(&one)]), Err(Refusal::Unsigned));
        assert_eq!(open(&[0xFF; 99], NAMESPACE, &[]), Err(Refusal::Unsigned));
    }

    #[test]
    fn other_kinds_of_keys_are_refused() {
        let one = Publisher::from_private([1; 32]);
        let blob = |kind: &[u8], key: &[u8]| encode(&[part(kind), part(key)].concat());
        let good = blob(KIND, &one.public());
        let line = format!("ssh-ed25519 {good} a@b");
        assert_eq!(PublicKey::read(&line), Some(key(&one)));
        let mut everybody = [0; 32];
        everybody[0] = 1;
        for line in [
            String::new(),
            "ssh-ed25519".into(),
            "# no key yet".into(),
            format!("ssh-rsa {good}"),
            format!("ssh-ed25519 {}", blob(b"ssh-rsa", &one.public())),
            format!("ssh-ed25519 {}", blob(KIND, &one.public()[1..])),
            format!("ssh-ed25519 {}", blob(KIND, &everybody)),
            format!("ssh-ed25519 {}", &good[..20]),
            format!("ssh-ed25519 ?{good}"),
        ] {
            assert_eq!(PublicKey::read(&line), None, "{line}");
        }
    }
}
