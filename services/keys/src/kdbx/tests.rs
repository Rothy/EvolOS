use super::*;
use alloc::{format, vec, vec::Vec};
use argon2::Block;
use core::sync::atomic::{AtomicU64, Ordering};

/// As in `tests/keys/make.py`.
pub const PASSPHRASE: &str = "correct horse ä";
pub const FILES: [&[u8]; 3] = [
    include_bytes!("../../../../tests/keys/aes-argon2d.kdbx"),
    include_bytes!("../../../../tests/keys/chacha-argon2id.kdbx"),
    include_bytes!("../../../../tests/keys/aes-aes.kdbx"),
];

/// Lends at most so many blocks.
pub struct Lender(Vec<Block>, usize);

impl Lender {
    pub fn new(most: usize) -> Self {
        Lender(Vec::new(), most)
    }
}

impl Memory for Lender {
    fn blocks(&mut self, count: usize) -> Option<&mut [Block]> {
        self.0.resize(count, Block::default());
        (count <= self.1).then_some(&mut self.0)
    }
}

/// Never the same twice.
pub fn random(bytes: &mut [u8]) -> bool {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    for part in bytes.chunks_mut(32) {
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let hash = Sha256::digest(count.to_le_bytes());
        part.copy_from_slice(&hash[..part.len()]);
    }
    true
}

fn open(data: &[u8], passphrase: &str) -> Result<Vec<[String; 3]>, Refusal> {
    let locked = Locked::read(data)?;
    let derived = locked.derive(passphrase, &mut Lender::new(1 << 10))?;
    let entries = locked.open(&derived)?;
    let text = |entry: Entry| [entry.user, entry.url, entry.password.as_str().into()];
    Ok(entries.into_iter().map(text).collect())
}

fn fault<T>(result: Result<T, Refusal>) -> KeyFileFault {
    match result {
        Err(Refusal::Fault(fault)) => fault,
        _ => panic!("it opens"),
    }
}

#[test]
fn files_of_another_program_open() {
    for file in FILES {
        let entries = open(file, PASSPHRASE).unwrap();
        let expected = [
            ["me", "https://bank.example", "secret"],
            [
                "mistral-large-latest, small & <quick>",
                "https://api.mistral.ai",
                "mistral-key",
            ],
            [
                "my-deployment",
                "https://evolos.services.ai.azure.com",
                "foundry-key",
            ],
        ];
        assert_eq!(entries, expected);
    }
}

#[test]
fn another_passphrase_opens_nothing() {
    for file in FILES {
        for passphrase in ["", "correct horse", "correct horse ä "] {
            assert_eq!(open(file, passphrase), Err(Refusal::WrongPassphrase));
        }
    }
}

#[test]
fn no_changed_byte_goes_unnoticed() {
    for file in FILES {
        for place in 0..file.len() {
            let mut changed = file.to_vec();
            changed[place] ^= 1 << (place % 8);
            // Whoever reads version 4.1 also has to read 4.200.
            assert!(open(&changed, PASSPHRASE).is_err(), "byte {place}");
        }
    }
}

#[test]
fn no_part_of_a_file_opens() {
    for file in FILES {
        for length in 0..file.len() {
            assert!(open(&file[..length], PASSPHRASE).is_err(), "{length}");
        }
    }
}

/// With another value in the head, and a hash that fits.
fn with(file: &[u8], name: &str, value: &[u8]) -> Vec<u8> {
    let locked = Locked::read(file).ok().unwrap();
    let end = locked.head.len();
    let mut changed = file.to_vec();
    let name = [&(name.len() as u32).to_le_bytes(), name.as_bytes()].concat();
    let mut places = file[..end].windows(name.len());
    let place = places.position(|part| part == name).unwrap();
    let start = place + name.len() + 4;
    changed[start..start + value.len()].copy_from_slice(value);
    let hash = Sha256::digest(&changed[..end]);
    changed[end..end + TAG].copy_from_slice(&hash);
    changed
}

#[test]
fn a_file_cannot_ask_for_too_much() {
    let [argon2, _, aes] = FILES;
    let quad = |value: u64| value.to_le_bytes();
    for (file, name, value) in [
        (argon2, "M", quad(257 << 20)),
        (argon2, "M", quad(u64::MAX)),
        (argon2, "I", quad(1 << 21)),
        (argon2, "I", quad(u64::MAX)),
        (aes, "R", quad(u64::MAX)),
    ] {
        let file = with(file, name, &value);
        let result = open(&file, PASSPHRASE);
        assert_eq!(fault(result), KeyFileFault::TooCostly, "{name}");
    }
    // Allowed, but this PC does not have it.
    let file = with(argon2, "M", &quad(2 << 20));
    assert_eq!(fault(open(&file, PASSPHRASE)), KeyFileFault::TooCostly);
    for (name, value) in [("M", quad(0)), ("I", quad(0)), ("P", quad(0))] {
        let file = with(argon2, name, &value[..4]);
        let result = open(&file, PASSPHRASE);
        assert_eq!(fault(result), KeyFileFault::Damaged, "{name}");
    }
}

#[test]
fn other_formats_are_told_apart() {
    let [file, ..] = FILES;
    let mut older = file.to_vec();
    older[10] = 3;
    assert_eq!(fault(open(&older, "")), KeyFileFault::Unsupported);
    assert_eq!(fault(open(b"", "")), KeyFileFault::Unsupported);
    assert_eq!(fault(open(&[0; 500], "")), KeyFileFault::Unsupported);
    let other = with(file, "$UUID", &[7; 16]);
    assert_eq!(fault(open(&other, "")), KeyFileFault::Unsupported);
}

fn plain(kind: u8, text: &str) -> Vec<u8> {
    let mut data = vec![1, 4, 0, 0, 0, kind, 0, 0, 0];
    data.extend([2, 2, 0, 0, 0, 5, 6]);
    data.extend([0, 0, 0, 0, 0]);
    data.extend(text.as_bytes());
    data
}

#[test]
fn a_document_that_makes_no_sense_does_no_harm() {
    let entry = |value: &str| {
        plain(
            3,
            &format!(
                "<KeePassFile><Root><Group><Entry><String><Key>Password</Key>{value}\
                 </String></Entry></Group></Root></KeePassFile>"
            ),
        )
    };
    let good = content::read(&entry("<Value>a&amp;&#x62;</Value>")).unwrap();
    assert_eq!(*good[0].password, "a&b");
    let empty = content::read(&entry("<Value Protected=\"True\"/>")).unwrap();
    assert_eq!(*empty[0].password, "");
    assert!(content::read(&entry("")).unwrap()[0].password.is_empty());
    let many = "<a/>".repeat(60_000);
    for (data, expected) in [
        (
            entry("<Value Protected=\"True\">?</Value>"),
            KeyFileFault::Damaged,
        ),
        (entry("<Value>"), KeyFileFault::Damaged),
        (entry("<Value>&other;</Value>"), KeyFileFault::Damaged),
        (entry(&many), KeyFileFault::TooLarge),
        (plain(2, "<a/>"), KeyFileFault::Unsupported),
        (plain(3, ""), KeyFileFault::Damaged),
        (
            plain(3, "<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>"),
            KeyFileFault::Damaged,
        ),
        (vec![0], KeyFileFault::Damaged),
    ] {
        assert_eq!(content::read(&data).err(), Some(expected));
    }
    let deep = plain(3, &"<a>".repeat(40_000));
    assert!(content::read(&deep).is_err());
}

#[test]
fn only_so_much_is_unpacked() {
    let head = [0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0];
    let packed = |bytes: usize| {
        let data = miniz_oxide::deflate::compress_to_vec(&vec![7; bytes], 6);
        [&head[..], &data].concat()
    };
    assert_eq!(content::unpack(&packed(2 << 20)).unwrap().len(), 2 << 20);
    let result = content::unpack(&packed((2 << 20) + 1));
    assert_eq!(result.err(), Some(KeyFileFault::TooLarge));
    for damaged in [
        &head[..9],
        &head,
        b"",
        &[0x1F, 0x8B, 8, 0x1F, 0, 0, 0, 0, 0, 0, 9],
    ] {
        let result = content::unpack(damaged);
        assert_eq!(result.err(), Some(KeyFileFault::Damaged));
    }
    let mut named = packed(5);
    named[3] = 0x1E;
    named.splice(10..10, b"\x02\0abname\0comment\0hh".iter().copied());
    assert_eq!(*content::unpack(&named).unwrap(), [7; 5]);
}

/// Opens files of the real programs: `EVOLOS_KDBX="file" EVOLOS_PASSPHRASE=…`.
#[test]
#[ignore = "needs a file"]
fn a_real_file_opens() {
    let file = std::fs::read(std::env::var("EVOLOS_KDBX").unwrap()).unwrap();
    let passphrase = std::env::var("EVOLOS_PASSPHRASE").unwrap();
    let start = std::time::Instant::now();
    let locked = Locked::read(&file).ok().unwrap();
    let derived = locked.derive(&passphrase, &mut Lender::new(1 << 18));
    let entries = locked.open(&derived.unwrap()).unwrap();
    println!("{} entries after {:?}", entries.len(), start.elapsed());
}

#[test]
fn many_costs_need_only_two_pieces_of_memory() {
    let mut rooms: Vec<usize> = (1..=256 << 10).map(room).collect();
    assert!((1..=256 << 10).all(|count| room(count) >= count));
    rooms.dedup();
    assert_eq!(rooms, [64 << 10, 256 << 10]);
}
