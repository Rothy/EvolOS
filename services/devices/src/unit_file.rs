//! What this computer keeps about its unit for itself, as it is in `UNIT.DAT`:
//! docs/adr/0073-operate-another-evolos.md
//!
//! The first byte is 1. After it comes `(unit: [u8; 16], Vec<(u8, Vec<u8>)>)` in the
//! form of postcard: the id of the unit, and sections with a number and their
//! bytes. Section 1 is `(RemoteChoice, was_asked: bool)`. Section 2 is `Vec<Visit>`, the
//! newest one first. A section with another number is from a newer EvolOS and stays as it
//! is, byte for byte, and so does the second one until the next visit. So does the whole
//! file as long as this EvolOS has no unit: a newer one keeps there to which unit a
//! computer belongs that is only operated, and the list of devices does not say it.
//! A file without content is a new one. Any other first byte cannot be read, and
//! nothing is written over it.

use alloc::vec::Vec;
use evolos_protocol::{MOST_VISITS, RemoteChoice, Visit};
use evolos_unit::Unreadable;

/// The first byte.
const FORM: u8 = 1;
/// The section with what a person chose for managers.
const CHOICE: u8 = 1;
/// The section with who was here.
const VISITS: u8 = 2;

/// The content of the file, with everything that this EvolOS does not know.
#[derive(Clone)]
pub struct UnitFile {
    pub unit: [u8; 16],
    sections: Vec<(u8, Vec<u8>)>,
}

impl UnitFile {
    pub fn new(unit: [u8; 16]) -> UnitFile {
        UnitFile {
            unit,
            sections: Vec::new(),
        }
    }

    /// `None` if nothing is in it yet.
    pub fn read(data: &[u8]) -> Result<Option<UnitFile>, Unreadable> {
        let data = match data {
            [] => return Ok(None),
            [FORM, data @ ..] => data,
            _ => return Err(Unreadable),
        };
        // What stands behind it would get lost with the next change.
        match postcard::take_from_bytes(data) {
            Ok(((unit, sections), [])) => Ok(Some(UnitFile { unit, sections })),
            _ => Err(Unreadable),
        }
    }

    pub fn write(&self) -> Vec<u8> {
        postcard::to_extend(&(self.unit, &self.sections), Vec::from([FORM]))
            .expect("sections can always be written")
    }

    /// `None` if nobody was asked yet, or if this EvolOS cannot read the answer.
    pub fn choice(&self) -> Option<RemoteChoice> {
        let data = self.section(CHOICE)?;
        let (choice, was_asked): (_, bool) = postcard::from_bytes(data).ok()?;
        was_asked.then_some(choice)
    }

    pub fn choose(&mut self, choice: RemoteChoice) {
        let data = postcard::to_allocvec(&(choice, true)).expect("a choice can be written");
        self.set_section(CHOICE, data);
    }

    /// The newest one first. None if this EvolOS cannot read them.
    pub fn visits(&self) -> Vec<Visit> {
        let visits = self.section(VISITS).map(postcard::from_bytes);
        let mut visits: Vec<Visit> = visits.and_then(Result::ok).unwrap_or_default();
        visits.truncate(MOST_VISITS);
        visits
    }

    pub fn set_visits(&mut self, visits: &[Visit]) {
        let visits = &visits[..visits.len().min(MOST_VISITS)];
        let data = postcard::to_allocvec(visits).expect("visits can be written");
        self.set_section(VISITS, data);
    }

    fn section(&self, number: u8) -> Option<&[u8]> {
        let mut sections = self.sections.iter();
        let (_, data) = sections.find(|(one, _)| *one == number)?;
        Some(data)
    }

    fn set_section(&mut self, number: u8, data: Vec<u8>) {
        let mut sections = self.sections.iter_mut();
        match sections.find(|(one, _)| *one == number) {
            Some((_, old)) => *old = data,
            None => self.sections.push((number, data)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_device::PublicKey;
    use evolos_protocol::{Choice, RemoteEnd, What};
    use evolos_saved::UNIT;

    const HOME: [u8; 16] = [7; 16];

    fn read(data: &[u8]) -> UnitFile {
        UnitFile::read(data).ok().flatten().unwrap()
    }

    /// The first byte, the unit, and these sections.
    fn file(sections: &[&[u8]]) -> Vec<u8> {
        let count = [sections.len() as u8];
        [&[1], &HOME[..], &count, &sections.concat()].concat()
    }

    /// They are on sticks, and newer versions read them too.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let mut new = UnitFile::new(HOME);
        assert_eq!((new.choice(), new.write()), (None, file(&[])));
        new.choose(RemoteChoice::new(Choice::Always, Choice::Ask));
        let expected = file(&[&[1, 3, 2, 1, 1]]);
        assert_eq!(new.write(), expected);
        let again = read(&expected);
        assert_eq!((again.unit, again.choice()), (HOME, new.choice()));
        // Every choice, as a person can make it.
        for (operate, number) in [(Choice::Never, 0), (Choice::Ask, 1), (Choice::Always, 2)] {
            let choice = RemoteChoice::new(Choice::Never, operate);
            new.choose(choice);
            assert_eq!(new.write(), file(&[&[1, 3, number, number, 1]]));
            assert_eq!(read(&new.write()).choice(), Some(choice));
        }
    }

    #[test]
    fn what_a_newer_one_wrote_stays() {
        let visits = [&[2, 0x80, 2][..], &[9; 256]].concat();
        let before = file(&[&visits, &[1, 3, 0, 0, 1], &[200, 0], &[6, 2, 1, 1]]);
        let mut unit = read(&before);
        assert_eq!(unit.write(), before);
        for _ in 0..5 {
            for (choice, byte) in [(Choice::Always, 2), (Choice::Ask, 1)] {
                unit.choose(RemoteChoice::new(choice, choice));
                let changed = unit.write();
                let section = [1, 3, byte, byte, 1];
                assert_eq!(
                    changed,
                    file(&[&visits, &section, &[200, 0], &[6, 2, 1, 1]])
                );
                unit = read(&changed);
            }
        }
    }

    #[test]
    fn without_a_readable_answer_nobody_was_asked() {
        let choice = Some(RemoteChoice::new(Choice::Always, Choice::Always));
        for (section, expected) in [
            // A newer one added something.
            (&[1, 5, 2, 2, 1, 8, 8][..], choice),
            (&[1, 3, 2, 2, 0], None),
            (&[1, 0], None),
            (&[1, 2, 2, 2], None),
            (&[1, 3, 3, 3, 1], None),
            (&[1, 3, 2, 2, 7], None),
        ] {
            let mut unit = read(&file(&[section]));
            assert_eq!(unit.choice(), expected, "{section:?}");
            assert_eq!(unit.write(), file(&[section]), "it stays");
            unit.choose(RemoteChoice::default());
            assert_eq!(unit.write(), file(&[&[1, 3, 0, 0, 1]]));
        }
    }

    fn visit(began: u64) -> Visit {
        Visit {
            began: Some(began),
            seconds: Some(7),
            who: PublicKey([9; 32]),
            name: "Study".into(),
            what: What::See,
            end: Some(RemoteEnd::Closed),
        }
    }

    /// Newer versions read them too.
    #[test]
    fn the_bytes_of_the_visits_stay_as_they_are() {
        let mut unit = read(&file(&[&[1, 3, 2, 2, 1], &[200, 0]]));
        assert_eq!(unit.visits(), []);
        unit.set_visits(&[visit(5)]);
        let who = [9; 32];
        let one = [&[1, 1, 5, 1, 7], &who[..], b"\x05Study\x00\x01\x00"].concat();
        let section = [&[2, one.len() as u8], &one[..]].concat();
        let expected = file(&[&[1, 3, 2, 2, 1], &[200, 0], &section]);
        assert_eq!(unit.write(), expected);
        assert_eq!(read(&expected).visits(), [visit(5)]);
        assert!(read(&expected).choice().is_some());
    }

    #[test]
    fn the_oldest_visits_go() {
        let mut unit = UnitFile::new(HOME);
        let all: Vec<Visit> = (0..60).rev().map(visit).collect();
        unit.set_visits(&all);
        assert_eq!(read(&unit.write()).visits(), all[..MOST_VISITS]);
    }

    #[test]
    fn visits_that_nobody_can_read_are_none() {
        for section in [&[2, 2, 1, 7][..], &[2, 5, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]] {
            let mut unit = read(&file(&[section]));
            assert_eq!(unit.visits(), []);
            assert_eq!(unit.write(), file(&[section]), "they stay");
            unit.set_visits(&[visit(1)]);
            assert_eq!(unit.visits(), [visit(1)]);
        }
    }

    #[test]
    fn whatever_is_not_whole_cannot_be_read() {
        assert!(matches!(UnitFile::read(&[]), Ok(None)));
        let whole = file(&[&[1, 3, 2, 2, 1], &[2, 1, 5]]);
        for end in 1..whole.len() {
            assert!(UnitFile::read(&whole[..end]).is_err(), "{end}");
        }
        assert!(UnitFile::read(&[&whole[..], &[0]].concat()).is_err());
        for first in [0, 2, 0xFF] {
            assert!(UnitFile::read(&[&[first], &whole[1..]].concat()).is_err());
        }
        // Four billion sections, and a section of four billion bytes.
        let count = [0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
        let many = [&[1], &HOME[..], &count].concat();
        let long = [&[1], &HOME[..], &[1, 2], &count].concat();
        assert!(UnitFile::read(&many).is_err() && UnitFile::read(&long).is_err());
        assert!(UnitFile::read(&[0xFF; UNIT.most]).is_err());
    }
}
