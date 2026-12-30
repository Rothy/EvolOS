//! Gives what EvolOS saved a new id. Otherwise the disk and the stick could be
//! mistaken for each other.

use alloc::{vec, vec::Vec};
use evolos_saved::{
    AUTOMATE, DEVICES, FOLDER, Id, Layout, MAX_VIEW, RESTART, Record, SETTINGS, TASKS, UNIT, VIEW,
    VIEWS, VIEWS_BYTES,
};
use evolos_storage::{UNFINISHED_MODEL, fat::short_name};

use crate::tree::Name;

/// A file made of records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Bytes from one record to the next.
    step: usize,
    /// Most bytes of content.
    most: usize,
}

/// `None` for every file that is copied as it is.
pub fn kind(path: &[Name], name: &Name, bytes: u32) -> Option<Saved> {
    let of = |layout: Layout| {
        let kind = Saved {
            step: layout.half,
            most: layout.most,
        };
        (layout.name, layout.bytes(), kind)
    };
    let views = Saved {
        step: VIEW,
        most: MAX_VIEW,
    };
    let known = [
        of(SETTINGS),
        of(DEVICES),
        of(AUTOMATE),
        of(UNIT),
        of(RESTART),
        of(TASKS),
        (VIEWS, VIEWS_BYTES, views),
    ];
    let folder = ["EVOLOS", FOLDER].map(short_name);
    if !path.iter().copied().map(Some).eq(folder) {
        return None;
    }
    let mut known = known.into_iter();
    let (_, _, kind) = known
        .find(|(known, length, _)| short_name(known) == Some(*name) && *length == bytes as usize)?;
    Some(kind)
}

impl Saved {
    /// A record that was not written to the end is left out.
    pub fn renew(self, data: &[u8], id: Id) -> Vec<u8> {
        let mut new = vec![0; data.len()];
        for (old, new) in data.chunks(self.step).zip(new.chunks_mut(self.step)) {
            let Some(mut record) = Record::read(old, self.most) else {
                continue;
            };
            record.id = id;
            if self.most == SETTINGS.most {
                record.content = without_note(&record.content);
            } else if self.most == RESTART.most {
                // It is for the next start of this one disk only.
                record.content.clear();
            }
            if let Some(data) = record.write(self.most) {
                new[..data.len()].copy_from_slice(&data);
            }
        }
        new
    }
}

/// The note names clusters of the old volume.
fn without_note(settings: &[u8]) -> Vec<u8> {
    let lines = settings.split_inclusive(|byte| *byte == b'\n');
    let is_note = |line: &[u8]| {
        let rest = line.strip_prefix(UNFINISHED_MODEL.as_bytes());
        rest.is_some_and(|rest| rest.starts_with(b" "))
    };
    lines
        .filter(|line| !is_note(line))
        .flatten()
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: [Name; 2] = [*b"EVOLOS     ", *b"SAVED      "];

    fn record(counter: u64, content: &[u8]) -> Record {
        Record {
            id: [1; 16],
            counter,
            content: content.into(),
        }
    }

    #[test]
    fn every_record_gets_the_new_id() {
        let settings = kind(&PATH, b"SETTINGSDAT", 1 << 20).unwrap();
        let old = record(4, b"a 1\nstorage.writing 1 2 3 4\nstorage.file.1 x 5 6\n");
        let mut data = old.write(SETTINGS.most).unwrap();
        data.resize(1 << 20, 0);
        data[1 << 19..][..3].copy_from_slice(b"Evo");
        let new = settings.renew(&data, [2; 16]);
        assert_eq!(new.len(), data.len());
        assert!(new[1 << 19..].iter().all(|byte| *byte == 0));
        let expected = Record {
            id: [2; 16],
            ..record(4, b"a 1\nstorage.file.1 x 5 6\n")
        };
        assert_eq!(Record::read(&new, SETTINGS.most), Some(expected));

        let views = kind(&PATH, b"VIEWS   DAT", VIEWS_BYTES as u32).unwrap();
        let mut data = vec![0; VIEWS_BYTES];
        let last = VIEWS_BYTES - VIEW;
        let longest = record(9, &vec![b'x'; MAX_VIEW]);
        data[last..].copy_from_slice(&longest.write(MAX_VIEW).unwrap());
        let new = views.renew(&data, [2; 16]);
        let copy = Record::read(&new[last..], MAX_VIEW).unwrap();
        assert_eq!((copy.id, copy.counter), ([2; 16], 9));
        assert_eq!(copy.content, longest.content);
    }

    /// During the first start of a new version, it can still be there.
    #[test]
    fn the_password_for_a_restart_is_never_copied() {
        let restart = kind(&PATH, b"RESTART DAT", RESTART.bytes() as u32).unwrap();
        let half = |counter| {
            let record = record(counter, b"made-up password");
            let mut half = record.write(RESTART.most).unwrap();
            half.resize(RESTART.half, 0);
            half
        };
        let new = restart.renew(&[half(3), half(4)].concat(), [2; 16]);
        assert_eq!(new.len(), RESTART.bytes());
        assert!(!new.windows(7).any(|part| part == b"made-up"));
        for (half, counter) in new.chunks(RESTART.half).zip([3, 4]) {
            let expected = Record {
                id: [2; 16],
                ..record(counter, b"")
            };
            assert_eq!(Record::read(half, RESTART.most), Some(expected));
        }
    }

    #[test]
    fn other_files_stay_as_they_are() {
        assert!(kind(&PATH, b"DEVICES DAT", 4 << 20).is_some());
        assert_eq!(kind(&PATH, b"DEVICES DAT", 5), None);
        assert!(kind(&PATH, b"AUTOMATEDAT", 1 << 20).is_some());
        assert_eq!(kind(&PATH, b"AUTOMATEDAT", 4 << 20), None);
        assert_eq!(kind(&PATH[..1], b"AUTOMATEDAT", 1 << 20), None);
        assert!(kind(&PATH, b"UNIT    DAT", 512 << 10).is_some());
        assert_eq!(kind(&PATH, b"UNIT    DAT", 1 << 20), None);
        assert_eq!(kind(&PATH[..1], b"UNIT    DAT", 512 << 10), None);
        assert!(kind(&PATH, b"RESTART DAT", 128 << 10).is_some());
        assert!(kind(&PATH, b"TASKS   DAT", 1 << 20).is_some());
        assert_eq!(kind(&PATH, b"MODEL1  GGU", 1 << 20), None);
        assert_eq!(kind(&PATH[..1], b"SETTINGSDAT", 1 << 20), None);
        assert_eq!(kind(&[], b"SETTINGSDAT", 1 << 20), None);
    }
}
