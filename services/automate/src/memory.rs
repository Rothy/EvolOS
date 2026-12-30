//! What was wanted last from each thing, and what each sensor is for. Device
//! management saves it and gives it back after a restart or on another EvolOS. It is
//! only compared and switches nothing.

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};
use evolos_device::MAX_NAME;
use evolos_protocol::{ControlRequest, MAX_TEXT, STATE_FORM, ThingId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{purpose::Purpose, watching::MOST_PURPOSES};

/// The first byte. Another one belongs to a version that this one cannot read.
const FORM: u8 = STATE_FORM;
/// Without purposes, it is written as before there were any, so an older EvolOS
/// beside this one can read it too.
const FORM_WITHOUT_PURPOSES: u8 = 1;
/// More are left out, and still more if there are many purposes.
pub const MOST_NOTES: usize = 1000;
const NOTE_BYTES: usize = 16 + 1 + MAX_NAME + 2;
/// The sensor, five numbers of up to three bytes, five single bytes and the name of
/// the device.
const PURPOSE_BYTES: usize = 16 + 1 + MAX_NAME + 4 * 3 + 5 + 1 + MAX_NAME;
/// Device management drops what is longer. `Follower::MOST_STATE` in `sdk/unit`.
pub const MOST_BYTES: usize = 44_000;
/// The form and two numbers that say how many follow.
const FRAME_BYTES: usize = 1 + 2 + 2;
const _: () = assert!(FRAME_BYTES + MOST_NOTES * NOTE_BYTES <= MOST_BYTES);
const _: () = assert!(room_for_notes(MOST_PURPOSES) >= 600);

/// Part of what is saved, so it keeps its form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub on: bool,
    /// It was measured that way at least once.
    pub was_measured: bool,
}

pub type Notes = BTreeMap<ThingId, Wanted>;
pub type Purposes = BTreeMap<ThingId, Purpose>;

/// All that is saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub notes: Notes,
    pub purposes: Purposes,
}

/// A purpose is something that a person said, so the notes make room for it.
pub const fn room_for_notes(purposes: usize) -> usize {
    let room = (MOST_BYTES - FRAME_BYTES - purposes * PURPOSE_BYTES) / NOTE_BYTES;
    if room < MOST_NOTES { room } else { MOST_NOTES }
}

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
    kept: Saved,
    /// The channel is new, and it has not said what it still has.
    is_unsure: bool,
    /// It was not saved, so it has to go again, even if it is the same.
    is_lost: bool,
    /// There may be something else to save than that.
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
        self.kept = Saved::default();
        self.arriving.clear();
    }

    /// Everything, once the last part is here.
    pub fn receive(&mut self, data: &[u8], last: bool) -> Option<Result<Saved, Unreadable>> {
        // One byte too many is enough to know that it is too long.
        let room = (MOST_BYTES + 1).saturating_sub(self.arriving.len());
        self.arriving.extend(data.iter().take(room));
        if !last {
            return None;
        }
        let saved = read(&core::mem::take(&mut self.arriving));
        self.is_foreign = saved == Err(Unreadable::Foreign);
        Some(saved)
    }

    /// What counts from now on. That of device management does, unless it has the same
    /// about a thing as before: then the own one is newer, such as that of a wish in
    /// the moment when the line broke. With `is_late`, device management did not know
    /// this state before, so everything of the own one is newer.
    pub fn take(&mut self, state: Saved, own: Saved, is_late: bool) -> Saved {
        let mut all = state.clone();
        let is_newer = |id: &ThingId| is_late || state.notes.get(id) == self.kept.notes.get(id);
        all.notes
            .extend(own.notes.into_iter().filter(|(id, _)| is_newer(id)));
        // One that is not in the state was ended, unless the state is late.
        let is_newer = |id: &ThingId| {
            let theirs = state.purposes.get(id);
            is_late || theirs.is_some_and(|theirs| self.kept.purposes.get(id) == Some(theirs))
        };
        all.purposes
            .extend(own.purposes.into_iter().filter(|(id, _)| is_newer(id)));
        self.kept = state;
        self.is_unsure = false;
        self.is_stale = true;
        all
    }

    /// There may be something new to save, or something is gone.
    pub fn changed(&mut self) {
        self.is_stale = true;
    }

    /// Device management could not save the last one.
    pub fn not_kept(&mut self) {
        (self.is_lost, self.is_stale) = (true, true);
    }

    /// Whether [`Memory::keep`] has something to compare.
    pub fn is_stale(&self) -> bool {
        self.is_stale && !self.is_foreign && self.arriving.is_empty()
    }

    /// Another version wrote what is saved, so nothing new can be.
    pub fn is_foreign(&self) -> bool {
        self.is_foreign
    }

    /// Sends it on its way if it is something else than the last time, or if somebody
    /// waits to hear that it is saved. Returns whether it did.
    pub fn keep(&mut self, mut new: Saved, is_awaited: bool) -> bool {
        self.is_stale = false;
        if core::mem::take(&mut self.is_unsure) {
            self.kept = Saved::default();
        }
        while new.notes.len() > room_for_notes(new.purposes.len()) {
            new.notes.pop_last();
        }
        let is_lost = core::mem::take(&mut self.is_lost);
        if new == self.kept && !is_awaited && !is_lost {
            return false;
        }
        let data = write(&new);
        let count = data.chunks(MAX_TEXT).count();
        let parts = data.chunks(MAX_TEXT).enumerate();
        self.leaving = parts
            .map(|(at, part)| ControlRequest::Keep {
                data: part.to_vec(),
                last: at + 1 == count,
                at_once: is_awaited,
            })
            .collect();
        self.kept = new;
        true
    }

    pub fn next(&mut self) -> Option<ControlRequest> {
        self.leaving.pop_front()
    }

    pub fn is_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }
}

fn write(saved: &Saved) -> Vec<u8> {
    let written = if saved.purposes.is_empty() {
        postcard::to_allocvec(&(FORM_WITHOUT_PURPOSES, &saved.notes))
    } else {
        let purposes: Vec<&Purpose> = saved.purposes.values().collect();
        postcard::to_allocvec(&(FORM, &saved.notes, purposes))
    };
    written.expect("it can always be written")
}

/// Another EvolOS may have written it, so nothing in it is believed.
fn read(data: &[u8]) -> Result<Saved, Unreadable> {
    let Some((form, rest)) = data.split_first() else {
        return Ok(Saved::default());
    };
    if ![FORM, FORM_WITHOUT_PURPOSES].contains(form) {
        return Err(Unreadable::Foreign);
    }
    if data.len() > MOST_BYTES {
        return Err(Unreadable::Damaged);
    }
    let (notes, rest) = read_all::<(ThingId, Wanted)>(rest, MOST_NOTES)?;
    let (purposes, rest) = match *form {
        FORM => read_all::<Purpose>(rest, MOST_PURPOSES)?,
        _ => (Vec::new(), rest),
    };
    let is_good = notes.iter().all(|(id, _)| id.name.len() <= MAX_NAME)
        && purposes.iter().all(|one| one.check().is_ok())
        && rest.is_empty();
    let purposes = purposes.into_iter().map(|one| (one.sensor.clone(), one));
    let saved = || Saved {
        notes: notes.into_iter().collect(),
        purposes: purposes.collect(),
    };
    is_good.then(saved).ok_or(Unreadable::Damaged)
}

/// One after the other, because the number before them can say anything.
fn read_all<T: DeserializeOwned>(data: &[u8], most: usize) -> Result<(Vec<T>, &[u8]), Unreadable> {
    let damaged = |_| Unreadable::Damaged;
    let (count, mut data) = postcard::take_from_bytes::<usize>(data).map_err(damaged)?;
    if count > most {
        return Err(Unreadable::Damaged);
    }
    let mut all = Vec::new();
    for _ in 0..count {
        let (one, rest) = postcard::take_from_bytes(data).map_err(damaged)?;
        all.push(one);
        data = rest;
    }
    Ok((all, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::Use;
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

    fn only(notes: Notes) -> Saved {
        Saved {
            notes,
            purposes: Purposes::new(),
        }
    }

    fn with_purposes(notes: Notes, purposes: impl IntoIterator<Item = Purpose>) -> Saved {
        let purposes = purposes.into_iter().map(|one| (one.sensor.clone(), one));
        Saved {
            notes,
            purposes: purposes.collect(),
        }
    }

    fn freezer(name: impl Into<String>) -> Purpose {
        Purpose::new(thing(name), "Board".into(), Use::Freezer)
    }

    /// Saved on sticks and sent to other EvolOS, so these bytes never change.
    #[test]
    fn what_is_saved_keeps_its_form() {
        assert_eq!(write(&Saved::default()), [1, 0]);
        let notes = only(Notes::from([
            (thing("fan"), wanted(false, true)),
            (thing("light"), wanted(true, false)),
        ]));
        let mut data = vec![1, 2];
        data.extend([0xFF; 16]);
        data.extend(b"\x03fan\x00\x01");
        data.extend([0xFF; 16]);
        data.extend(b"\x05light\x01\x00");
        assert_eq!(write(&notes), data);
        assert_eq!(read(&data), Ok(notes.clone()));
        assert_eq!(read(&[]), Ok(Saved::default()));

        let mut purpose = freezer("5F");
        (purpose.has_settled, purpose.is_quiet) = (true, false);
        let saved = with_purposes(notes.notes.clone(), [purpose]);
        data[0] = 2;
        data.push(1);
        data.extend([0xFF; 16]);
        // The freezer, above -12 degrees until -14 for 1200 seconds, silent for 1800.
        data.extend(b"\x025F\x00\x01\x00\xBF\xBB\x01\xDF\xDA\x01\xB0\x09\x88\x0E\x01\x00\x05Board");
        assert_eq!(write(&saved), data);
        assert_eq!(read(&data), Ok(saved));
    }

    #[test]
    fn the_longest_state_fits() {
        let long = |number: usize| format!("{number:0>MAX_NAME$}");
        let notes = || (0..MOST_NOTES).map(|number| (thing(long(number)), wanted(true, true)));
        let purposes = |count| {
            (0..count).map(|number| {
                let mut purpose = freezer(long(number));
                let limit = purpose.limit.as_mut().unwrap();
                (limit.at, limit.well, limit.lasts) = (-99_999, -100_000, 86_400);
                (purpose.silence, purpose.from) = (86_400, long(0));
                assert_eq!(purpose.check(), Ok(()));
                purpose
            })
        };
        for (count, expected) in [(0, MOST_NOTES), (1, MOST_NOTES), (MOST_PURPOSES, 600)] {
            // In parts, there and back.
            let (mut from, mut to) = (Memory::default(), Memory::default());
            assert!(from.keep(with_purposes(notes().collect(), purposes(count)), false));
            let (mut arrived, mut length) = (None, 0);
            while let Some(ControlRequest::Keep {
                data,
                last,
                at_once,
            }) = from.next()
            {
                assert!(!at_once && arrived.is_none() && data.len() <= MAX_TEXT);
                length += data.len();
                arrived = to.receive(&data, last);
            }
            let arrived = arrived.unwrap().unwrap();
            assert_eq!(arrived, from.kept);
            assert_eq!(arrived.purposes.len(), count, "a person said each of them");
            assert!(arrived.notes.len() >= expected, "{}", arrived.notes.len());
            assert!(length <= MOST_BYTES, "{length}");
            let most = arrived.notes.len() * NOTE_BYTES + count * PURPOSE_BYTES + FRAME_BYTES;
            assert!(length <= most && most - length <= 2, "{length} of {most}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_not_believed() {
        let notes = only(Notes::from([(thing("light"), wanted(true, true))]));
        let good = write(&with_purposes(notes.notes.clone(), [freezer("5F")]));
        for end in 1..good.len() {
            assert_eq!(read(&good[..end]), Err(Unreadable::Damaged), "{end}");
        }
        let broken: [fn(&mut Purpose); 3] = [
            |one| one.silence = 0,
            |one| one.sensor.name = "x".repeat(MAX_NAME + 1),
            |one| one.from = "x".repeat(MAX_NAME + 1),
        ];
        for change in broken {
            let mut purpose = freezer("5F");
            change(&mut purpose);
            let state = write(&with_purposes(Notes::new(), [purpose]));
            assert_eq!(read(&state), Err(Unreadable::Damaged));
        }
        let many = (0..=MOST_PURPOSES).map(|number| freezer(format!("{number}")));
        let state = write(&with_purposes(Notes::new(), many));
        assert_eq!(read(&state), Err(Unreadable::Damaged));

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
        for form in [0, 3, u8::MAX] {
            other[0] = form;
            assert_eq!(read(&other), Err(Unreadable::Foreign));
        }
        let name = "x".repeat(MAX_NAME + 1);
        let notes = only(Notes::from([(thing(name), wanted(true, true))]));
        assert_eq!(read(&write(&notes)), Err(Unreadable::Damaged));

        let many = (0..=MOST_NOTES).map(|number| (thing(format!("{number}")), wanted(true, true)));
        assert_eq!(
            read(&write(&only(many.collect()))),
            Err(Unreadable::Damaged)
        );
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
            assert_eq!(memory.receive(&[1, 0], true), Some(Ok(Saved::default())));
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
        let purposes = (0..5).map(|number| freezer(format!("{number}")));
        let good = write(&with_purposes(names.collect(), purposes));
        for _ in 0..20_000 {
            let mut data = good.clone();
            for _ in 0..=random() % 4 {
                let at = random() % data.len();
                data[at] = random() as u8;
            }
            if let Ok(saved) = read(&data) {
                assert!(saved.notes.len() <= MOST_NOTES);
                assert!(saved.notes.keys().all(|id| id.name.len() <= MAX_NAME));
                assert!(saved.purposes.values().all(|one| one.check().is_ok()));
            }
            let length = random() % 200;
            let mut data: Vec<u8> = (0..length).map(|_| random() as u8).collect();
            data.insert(0, FORM);
            let _ = read(&data);
        }
    }
}
