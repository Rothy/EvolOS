//! A list of files as text, one fact in each line:
//!
//! ```text
//! EvolOS list 1
//! number 17
//! version 0.3.0
//! messages 4.1a2b3c4d
//! file CLOCK.ELF 56888 9f86d081884c7d65...
//! ```
//!
//! Unknown lines mean nothing to this version, so a later one can say more.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use sha2::{Digest, Sha256};

/// The list of the version, beside its files.
pub const LIST_FILE: &str = "EVOLOS.LST";
/// The longest list with its signature.
pub const MAX_LIST: usize = 16 << 10;
pub const MAX_FILES: usize = 64;
/// The boot loader reads no larger program.
pub const MAX_FILE_BYTES: u32 = 16 << 20;

const HEADER: &str = "EvolOS list 1";
pub(crate) const MAX_WORD: usize = 40;

/// A SHA-256.
pub type Sum = [u8; 32];

pub fn sum(data: &[u8]) -> Sum {
    Sha256::digest(data).into()
}

/// The [`sum`] of data that comes in pieces.
#[derive(Clone, Default)]
pub struct Growing(Sha256);

impl Growing {
    pub fn add(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    pub fn end(self) -> Sum {
        self.0.finalize().into()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// Only grows.
    pub number: u32,
    pub version: String,
    /// What the cells say to each other. Only cells with the same word here
    /// understand each other for certain.
    pub messages: String,
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub bytes: u32,
    pub sum: Sum,
}

impl List {
    /// `None` if anything in it is missing, twice or makes no sense.
    pub fn read(text: &str) -> Option<List> {
        let mut lines = text.lines();
        if text.len() > MAX_LIST || lines.next()? != HEADER {
            return None;
        }
        let (mut number, mut version, mut messages) = (None, None, None);
        let mut files = Vec::new();
        let mut names = BTreeSet::new();
        for line in lines {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            let is_new = match key {
                "number" => {
                    let value = value.parse().ok().filter(|number| *number > 0)?;
                    number.replace(value).is_none()
                }
                "version" => version.replace(word(value)?).is_none(),
                "messages" => messages.replace(word(value)?).is_none(),
                "file" => {
                    let file = File::read(value)?;
                    let is_new = names.insert(file.name.clone());
                    files.push(file);
                    is_new
                }
                _ => true,
            };
            if !is_new || files.len() > MAX_FILES {
                return None;
            }
        }
        if files.is_empty() {
            return None;
        }
        Some(List {
            number: number?,
            version: version?,
            messages: messages?,
            files,
        })
    }

    pub fn file(&self, name: &str) -> Option<&File> {
        self.files.iter().find(|file| file.name == name)
    }

    /// Whether every file that is different could be replaced while the other
    /// version runs.
    pub fn differs_only_in(&self, other: &List, can_be_replaced: impl Fn(&str) -> bool) -> bool {
        let is_known = |list: &List, name: &str| list.file(name).is_some();
        let mut changed = self.files.iter().filter(|file| !other.files.contains(file));
        self.messages == other.messages
            && changed.all(|file| can_be_replaced(&file.name) && is_known(other, &file.name))
            && other.files.iter().all(|file| is_known(self, &file.name))
    }
}

impl File {
    fn read(line: &str) -> Option<File> {
        let mut words = line.split(' ');
        let (name, bytes, hex) = (words.next()?, words.next()?, words.next()?);
        let bytes = bytes.parse().ok()?;
        let is_good = is_name(name) && (1..=MAX_FILE_BYTES).contains(&bytes);
        if !is_good || words.next().is_some() {
            return None;
        }
        Some(File {
            name: name.into(),
            bytes,
            sum: read_sum(hex)?,
        })
    }

    pub fn fits(&self, data: &[u8]) -> bool {
        data.len() == self.bytes as usize && sum(data) == self.sum
    }
}

/// A file name of the stick without any folder, such as "CLOCK.ELF".
fn is_name(name: &str) -> bool {
    let is_part = |part: &str, most: usize| {
        let mut bytes = part.bytes();
        (1..=most).contains(&part.len())
            && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    };
    name.split_once('.')
        .is_some_and(|(name, ending)| is_part(name, 8) && is_part(ending, 3))
}

/// Shown on the screen and part of an address, so nothing surprising is in it.
pub(crate) fn word(value: &str) -> Option<String> {
    let is_good = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'z' | b'.' | b'-');
    let is_word = (1..=MAX_WORD).contains(&value.len())
        && value.bytes().all(is_good)
        && !value.contains("..")
        && !value.starts_with(['.', '-']);
    is_word.then(|| value.into())
}

pub(crate) fn read_sum(hex: &str) -> Option<Sum> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let digits = hex.as_bytes();
    if digits.len() != 2 * size_of::<Sum>() {
        return None;
    }
    let mut sum = Sum::default();
    for (byte, pair) in sum.iter_mut().zip(digits.chunks(2)) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(sum)
}

#[cfg(test)]
pub mod tests {
    use std::fmt::Write;

    use super::*;

    pub fn text(number: u32, files: &[(&str, &[u8])]) -> String {
        let mut text =
            format!("{HEADER}\nnumber {number}\nversion 0.{number}.0\nmessages 4.12ab\n");
        for (name, data) in files {
            let hex = sum(data)
                .iter()
                .fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
            writeln!(text, "file {name} {} {hex}", data.len()).unwrap();
        }
        text
    }

    #[test]
    fn a_list_says_everything_about_its_files() {
        let list = List::read(&text(17, &[("CLOCK.ELF", b"tick"), ("A1.B", b"x")])).unwrap();
        assert_eq!((list.number, &*list.version), (17, "0.17.0"));
        assert_eq!(list.messages, "4.12ab");
        let clock = list.file("CLOCK.ELF").unwrap();
        assert!(clock.fits(b"tick"));
        assert!(!clock.fits(b"tock"));
        assert!(!clock.fits(b"ticks"));
        assert!(list.file("CLOCK").is_none());
    }

    #[test]
    fn pieces_have_the_sum_of_the_whole() {
        let mut growing = Growing::default();
        for piece in [&b"ti"[..], b"", b"ck"] {
            growing.add(piece);
        }
        assert_eq!(growing.end(), sum(b"tick"));
        assert_eq!(Growing::default().end(), sum(b""));
    }

    #[test]
    fn a_later_version_may_say_more() {
        let text = text(1, &[("A.B", b"x")]) + "since 2027\n\nalone\n";
        assert!(List::read(&text).is_some());
    }

    #[test]
    fn names_never_leave_the_folder() {
        let bad = [
            "../A.ELF",
            "SAVED/A.DAT",
            "SAVED\\A.DAT",
            "C:A.ELF",
            "A",
            ".ELF",
            "A.",
            "..",
            "a.elf",
            "NINELETTE.ELF",
            "A.ELFS",
            "A.B.C",
            "Ä.ELF",
            "",
        ];
        for name in bad {
            assert_eq!(List::read(&text(1, &[(name, b"x")])), None, "{name}");
        }
    }

    #[test]
    fn a_list_without_sense_is_refused() {
        let good = text(1, &[("A.B", b"x")]);
        let hex = good.trim_end().rsplit(' ').next().unwrap();
        let changes = [
            ("list 1", "list 2"),
            ("number 1", "number 0"),
            ("number 1", "number -1"),
            ("number 1", "number 4294967296"),
            ("number 1", "number"),
            ("number 1\n", ""),
            ("number 1\n", "number 1\nnumber 2\n"),
            ("version 0.1.0", "version ../../other"),
            ("version 0.1.0", "version 0.1..0"),
            ("version 0.1.0", "version "),
            ("version 0.1.0\n", ""),
            ("messages 4.12ab\n", ""),
            ("A.B 1", "A.B 0"),
            ("A.B 1", "A.B 16777217"),
            ("A.B 1", "A.B"),
            ("A.B 1", "A.B 1 1"),
            (hex, &hex[1..]),
            (hex, &hex.to_uppercase()),
            ("file", "fine"),
        ];
        assert!(List::read(&good).is_some());
        for (old, new) in changes {
            let changed = good.replace(old, new);
            assert_ne!(changed, good, "{old}");
            assert_eq!(List::read(&changed), None, "{old} -> {new}");
        }
        let twice = [("A.B", &b"x"[..]), ("A.B", b"y")];
        assert_eq!(List::read(&text(1, &twice)), None);
        assert_eq!(List::read(""), None);
    }

    #[test]
    fn endless_lists_are_refused() {
        let names: Vec<_> = (0..=MAX_FILES).map(|name| format!("{name}.ELF")).collect();
        let files: Vec<_> = names.iter().map(|name| (&**name, &b"x"[..])).collect();
        assert!(List::read(&text(1, &files[1..])).is_some());
        assert_eq!(List::read(&text(1, &files)), None);
        let long = text(1, &files[..1]) + &" ".repeat(MAX_LIST);
        assert_eq!(List::read(&long), None);
    }

    #[test]
    fn one_file_that_waits_makes_all_wait() {
        let list = |files| List::read(&text(1, files)).unwrap();
        let old = list(&[("A.ELF", b"1"), ("B.ELF", b"1")]);
        let only_a = |name: &str| name == "A.ELF";
        let can = |files| list(files).differs_only_in(&old, only_a);
        assert!(can(&[("A.ELF", b"2"), ("B.ELF", b"1")]));
        assert!(!can(&[("A.ELF", b"2"), ("B.ELF", b"2")]));
        assert!(!can(&[("A.ELF", b"2")]));
        assert!(!can(&[("A.ELF", b"2"), ("B.ELF", b"1"), ("C.ELF", b"1")]));
        let mut other = old.clone();
        other.messages = "5".into();
        assert!(!other.differs_only_in(&old, only_a));
    }
}
