//! What this computer keeps about its unit for itself, as it is in `UNIT.DAT`:
//! docs/adr/0073-operate-another-evolos.md
//!
//! The first byte is 1. After it comes `(unit: [u8; 16], Vec<(u8, Vec<u8>)>)` in the
//! form of postcard: the id of the unit, and sections with a number and their
//! bytes. Section 1 is `(RemoteChoice, was_asked: bool)`. A section with another
//! number is from a newer EvolOS and stays as it is, byte for byte. So does the whole
//! file as long as this EvolOS has no unit: a newer one keeps there to which unit a
//! computer belongs that is only operated, and the list of devices does not say it.
//! A file without content is a new one. Any other first byte cannot be read, and
//! nothing is written over it.

use alloc::vec::Vec;
use evolos_protocol::RemoteChoice;
use evolos_unit::Unreadable;

/// The first byte.
const FORM: u8 = 1;
/// The section with what a person chose for managers.
const CHOICE: u8 = 1;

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
        let (_, data) = self.sections.iter().find(|(number, _)| *number == CHOICE)?;
        let (choice, was_asked): (_, bool) = postcard::from_bytes(data).ok()?;
        was_asked.then_some(choice)
    }

    pub fn choose(&mut self, choice: RemoteChoice) {
        let data = postcard::to_allocvec(&(choice, true)).expect("a choice can be written");
        let mut sections = self.sections.iter_mut();
        match sections.find(|(number, _)| *number == CHOICE) {
            Some((_, old)) => *old = data,
            None => self.sections.push((CHOICE, data)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::Choice;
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
