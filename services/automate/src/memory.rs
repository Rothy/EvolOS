//! What was wanted last from each thing. Device management saves it and gives it back
//! after a restart or on another EvolOS. It is only compared and switches nothing.

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};
use evolos_device::MAX_NAME;
use evolos_protocol::{ControlRequest, MAX_TEXT, STATE_FORM, ThingId};
use serde::{Deserialize, Serialize};

/// The first byte. Another one belongs to a version that this one cannot read.
const FORM: u8 = STATE_FORM;
/// More are left out.
pub const MOST_NOTES: usize = 1000;
/// The form, their number, and 43 bytes for each of them.
pub const MOST_BYTES: usize = 1 + 2 + MOST_NOTES * (16 + 1 + MAX_NAME + 2);

/// Part of what is saved, so it keeps its form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub on: bool,
    /// It was measured that way at least once.
    pub was_measured: bool,
}

pub type Notes = BTreeMap<ThingId, Wanted>;

#[derive(Debug, PartialEq, Eq)]
pub enum Unreadable {
    Damaged,
    /// Written by another version. Nothing may be written over it.
    Foreign,
}

#[derive(Default)]
pub struct Memory {
    /// About things that nobody has named yet. Empty once all of them are.
    pub waiting: Notes,
    /// What device management has, as far as Automation knows.
    kept: Notes,
    /// The channel is new, and it has not said what it still has.
    is_unsure: bool,
    /// The notes may be others than that.
    is_stale: bool,
    is_foreign: bool,
    /// The parts that came so far.
    arriving: Vec<u8>,
    /// The parts that still have to go.
    leaving: VecDeque<ControlRequest>,
}

impl Memory {
    /// The channel is new, or everything comes again on it. What waits stays, and so
    /// does what was kept, for [`Memory::take`].
    pub fn disconnected(&mut self) {
        *self = Memory {
            waiting: core::mem::take(&mut self.waiting),
            kept: core::mem::take(&mut self.kept),
            is_unsure: true,
            is_stale: true,
            ..Memory::default()
        };
    }

    /// Automation runs on another EvolOS now, which has all of it.
    pub fn forget(&mut self) {
        self.waiting.clear();
        self.kept.clear();
        self.arriving.clear();
    }

    /// All notes, once the last part is here.
    pub fn receive(&mut self, data: &[u8], last: bool) -> Option<Result<Notes, Unreadable>> {
        // One byte too many is enough to know that it is too long.
        let room = (MOST_BYTES + 1).saturating_sub(self.arriving.len());
        self.arriving.extend(data.iter().take(room));
        if !last {
            return None;
        }
        let notes = read(&core::mem::take(&mut self.arriving));
        self.is_foreign = notes == Err(Unreadable::Foreign);
        Some(notes)
    }

    /// The notes that count from now on. Those of device management do, unless it has
    /// the same about a thing as before: then the own one is newer, such as that of a
    /// wish in the moment when the line broke. With `is_late`, device management did
    /// not know this state before, so each own note is newer.
    pub fn take(
        &mut self,
        state: Notes,
        own: impl Iterator<Item = (ThingId, Wanted)>,
        is_late: bool,
    ) -> Notes {
        let newer = own.filter(|(id, _)| is_late || state.get(id) == self.kept.get(id));
        let mut notes = state.clone();
        notes.extend(newer);
        self.kept = state;
        self.is_unsure = false;
        self.is_stale = true;
        notes
    }

    /// A note may be new, another one or gone.
    pub fn changed(&mut self) {
        self.is_stale = true;
    }

    /// Whether [`Memory::keep`] has something to compare.
    pub fn is_stale(&self) -> bool {
        self.is_stale && !self.is_foreign && self.arriving.is_empty()
    }

    /// Sends the notes on their way, if they are others than the last ones.
    pub fn keep(&mut self, notes: Notes) {
        self.is_stale = false;
        if core::mem::take(&mut self.is_unsure) {
            self.kept.clear();
        }
        if notes == self.kept {
            return;
        }
        let data = write(&notes);
        let count = data.chunks(MAX_TEXT).count();
        let parts = data.chunks(MAX_TEXT).enumerate();
        self.leaving = parts
            .map(|(at, part)| ControlRequest::Keep {
                data: part.to_vec(),
                last: at + 1 == count,
                at_once: false,
            })
            .collect();
        self.kept = notes;
    }

    pub fn next(&mut self) -> Option<ControlRequest> {
        self.leaving.pop_front()
    }

    pub fn is_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }
}

fn write(notes: &Notes) -> Vec<u8> {
    postcard::to_allocvec(&(FORM, notes)).expect("notes can always be written")
}

/// Another EvolOS may have written it, so nothing in it is believed.
fn read(data: &[u8]) -> Result<Notes, Unreadable> {
    let Some((form, data)) = data.split_first() else {
        return Ok(Notes::new());
    };
    if *form != FORM {
        return Err(Unreadable::Foreign);
    }
    if data.len() >= MOST_BYTES {
        return Err(Unreadable::Damaged);
    }
    let damaged = |_| Unreadable::Damaged;
    let (count, mut data) = postcard::take_from_bytes::<usize>(data).map_err(damaged)?;
    if count > MOST_NOTES {
        return Err(Unreadable::Damaged);
    }
    let mut notes = Notes::new();
    for _ in 0..count {
        let ((thing, wanted), rest) =
            postcard::take_from_bytes::<(ThingId, Wanted)>(data).map_err(damaged)?;
        if thing.name.len() > MAX_NAME {
            return Err(Unreadable::Damaged);
        }
        notes.insert(thing, wanted);
        data = rest;
    }
    data.is_empty().then_some(notes).ok_or(Unreadable::Damaged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{format, string::String, vec};

    fn thing(name: impl Into<String>) -> ThingId {
        let name = name.into();
        ThingId {
            owner: [0xFF; 16],
            name,
        }
    }

    fn wanted(on: bool, was_measured: bool) -> Wanted {
        Wanted { on, was_measured }
    }

    /// Saved on sticks and sent to other EvolOS, so these bytes never change.
    #[test]
    fn the_notes_keep_their_form() {
        assert_eq!(write(&Notes::new()), [1, 0]);
        let notes = Notes::from([
            (thing("fan"), wanted(false, true)),
            (thing("light"), wanted(true, false)),
        ]);
        let mut data = vec![1, 2];
        data.extend([0xFF; 16]);
        data.extend(b"\x03fan\x00\x01");
        data.extend([0xFF; 16]);
        data.extend(b"\x05light\x01\x00");
        assert_eq!(write(&notes), data);
        assert_eq!(read(&data), Ok(notes));
        assert_eq!(read(&[]), Ok(Notes::new()));
    }

    #[test]
    fn the_longest_notes_fit() {
        let names = (0..MOST_NOTES).map(|number| format!("{number:0>MAX_NAME$}"));
        let notes: Notes = names
            .map(|name| (thing(name), wanted(true, true)))
            .collect();
        let data = write(&notes);
        assert_eq!(data.len(), MOST_BYTES);
        // `Follower::MOST_STATE` in `sdk/unit`. Device management drops what is longer.
        const { assert!(MOST_BYTES <= 44_000) };
        assert_eq!(read(&data), Ok(notes.clone()));

        // In parts, there and back.
        let (mut from, mut to) = (Memory::default(), Memory::default());
        from.keep(notes.clone());
        let mut arrived = None;
        while let Some(ControlRequest::Keep { data, last, .. }) = from.next() {
            assert!(arrived.is_none() && data.len() <= MAX_TEXT);
            arrived = to.receive(&data, last);
        }
        assert_eq!(arrived, Some(Ok(notes)));
    }

    #[test]
    fn what_makes_no_sense_is_not_believed() {
        let notes = Notes::from([(thing("light"), wanted(true, true))]);
        let good = write(&notes);
        for end in 1..good.len() {
            assert_eq!(read(&good[..end]), Err(Unreadable::Damaged), "{end}");
        }
        let mut long = good.clone();
        long.push(0);
        assert_eq!(read(&long), Err(Unreadable::Damaged));
        let mut other = good.clone();
        *other.last_mut().unwrap() = 2;
        assert_eq!(read(&other), Err(Unreadable::Damaged), "no yes and no no");
        for form in [0, 2, u8::MAX] {
            other[0] = form;
            assert_eq!(read(&other), Err(Unreadable::Foreign));
        }
        let name = "x".repeat(MAX_NAME + 1);
        let notes = Notes::from([(thing(name), wanted(true, true))]);
        assert_eq!(read(&write(&notes)), Err(Unreadable::Damaged));

        let many = (0..=MOST_NOTES).map(|number| (thing(format!("{number}")), wanted(true, true)));
        assert_eq!(read(&write(&many.collect())), Err(Unreadable::Damaged));
        // It says that there are more than any memory can hold.
        let mut huge = vec![FORM];
        huge.extend([0xFF; 9]);
        huge.push(1);
        assert_eq!(read(&huge), Err(Unreadable::Damaged));
    }

    #[test]
    fn too_many_parts_take_no_memory() {
        for (form, expected) in [(FORM, Unreadable::Damaged), (9, Unreadable::Foreign)] {
            let mut memory = Memory::default();
            for _ in 0..1000 {
                assert_eq!(memory.receive(&[form; MAX_TEXT], false), None);
                assert!(memory.arriving.len() <= MOST_BYTES + 1);
            }
            assert_eq!(memory.receive(&[], true), Some(Err(expected)));
            // The next one begins anew.
            assert_eq!(memory.receive(&[1, 0], true), Some(Ok(Notes::new())));
        }
    }

    #[test]
    fn random_bytes_are_read_without_harm() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as usize
        };
        let names = (0..5).map(|number| (thing(format!("{number}")), wanted(true, false)));
        let good = write(&names.collect());
        for _ in 0..20_000 {
            let mut data = good.clone();
            for _ in 0..=random() % 4 {
                let at = random() % data.len();
                data[at] = random() as u8;
            }
            if let Ok(notes) = read(&data) {
                assert!(notes.len() <= MOST_NOTES);
                assert!(notes.keys().all(|thing| thing.name.len() <= MAX_NAME));
            }
            let length = random() % 200;
            let mut data: Vec<u8> = (0..length).map(|_| random() as u8).collect();
            data.insert(0, FORM);
            let _ = read(&data);
        }
    }
}
