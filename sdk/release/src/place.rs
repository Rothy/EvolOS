//! A whole version in one file: its list, and behind it the files in the order
//! of the list. The file never changes its size, so only its blocks are
//! written.

use alloc::vec::Vec;

use crate::{File, List, MAX_LIST};

/// In the folder EVOLOS of the stick.
pub const FOLDER: &str = "SYSTEM";
pub const PLACE_FILES: [&str; 2] = ["A.EVO", "B.EVO"];
/// The places on a stick never grow, so `tools/versions.py` keeps room for
/// later versions.
pub const PLACE_BYTES: usize = 64 << 20;
pub const KERNEL: &str = "KERNEL.EFI";
pub const MANAGER: &str = "MANAGER.ELF";

const MAGIC: &[u8; 16] = b"EvolOS version 1";
const HEAD: usize = MAGIC.len() + 4;
/// Files begin at whole pages behind the list.
const PAGE: usize = 4096;
const FIRST: usize = (HEAD + MAX_LIST).next_multiple_of(PAGE);

/// What a place begins with, with zeros up to the first file.
pub fn head(list: &str) -> Option<Vec<u8>> {
    if list.len() > MAX_LIST {
        return None;
    }
    let mut data = Vec::with_capacity(FIRST);
    data.extend(MAGIC);
    data.extend((list.len() as u32).to_le_bytes());
    data.extend(list.as_bytes());
    data.resize(FIRST, 0);
    Some(data)
}

/// Returns the list. `None` if there is no version.
pub fn read_head(data: &[u8]) -> Option<&str> {
    let (length, rest) = data.strip_prefix(MAGIC)?.split_at_checked(4)?;
    let length = u32::from_le_bytes(length.try_into().ok()?) as usize;
    core::str::from_utf8(rest.get(..length)?).ok()
}

/// Where the files of a version are in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Of each file, in the order of the list.
    pub starts: Vec<usize>,
    pub bytes: usize,
}

impl Shape {
    pub const HEAD_BYTES: usize = FIRST;

    /// `None` if this is no whole version or if it is too large.
    pub fn new(list: &List) -> Option<Shape> {
        list.file(KERNEL)?;
        list.file(MANAGER)?;
        let mut bytes = FIRST;
        let starts = list.files.iter().map(|file| {
            let start = bytes;
            bytes += (file.bytes as usize).next_multiple_of(PAGE);
            start
        });
        let starts = starts.collect();
        (bytes <= PLACE_BYTES).then_some(Shape { starts, bytes })
    }

    pub fn files<'a>(&'a self, list: &'a List) -> impl Iterator<Item = (usize, &'a File)> {
        self.starts.iter().copied().zip(&list.files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::tests::text;

    #[test]
    fn files_lie_behind_the_list_and_never_overlap() {
        let files = [
            (KERNEL, &[1; 5000][..]),
            ("A.ELF", &[2]),
            (MANAGER, &[3; 4096]),
        ];
        let text = text(1, &files);
        let list = List::read(&text).unwrap();
        let shape = Shape::new(&list).unwrap();
        assert_eq!(shape.starts, [FIRST, FIRST + 8192, FIRST + 12288]);
        assert_eq!(shape.bytes, FIRST + 16384);
        let head = head(&text).unwrap();
        assert_eq!(head.len(), FIRST);
        assert_eq!(read_head(&head), Some(&*text));
    }

    #[test]
    fn a_version_without_its_core_is_none() {
        for name in [KERNEL, MANAGER] {
            let list = List::read(&text(1, &[(name, b"x"), ("A.ELF", b"x")])).unwrap();
            assert_eq!(Shape::new(&list), None);
        }
    }

    #[test]
    fn a_version_that_is_too_large_is_refused() {
        let text = text(1, &[(KERNEL, b"x"), (MANAGER, b"x"), ("A.ELF", b"x")]);
        let mut list = List::read(&text).unwrap();
        let half = (PLACE_BYTES / 2) as u32;
        list.files[0].bytes = half;
        assert!(Shape::new(&list).is_some());
        list.files[1].bytes = half;
        assert_eq!(Shape::new(&list), None);
    }

    #[test]
    fn an_empty_or_damaged_place_has_no_version() {
        let mut data = head("text").unwrap();
        assert_eq!(read_head(&[0; 512]), None);
        assert_eq!(read_head(&data[..10]), None);
        assert_eq!(read_head(&data[..HEAD + 3]), None);
        data[HEAD] = 0xFF;
        assert_eq!(read_head(&data), None);
        assert_eq!(head(&"x".repeat(MAX_LIST + 1)), None);
    }
}
