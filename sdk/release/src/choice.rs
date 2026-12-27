//! Which version starts. The first program follows it at every start, and it is
//! never updated, so this must stay readable for the oldest one.

use alloc::{format, string::String, vec::Vec};
use evolos_saved::{Id, Layout, Record};

use crate::sum;

/// Two copies, so that a power cut leaves one.
pub const CHOICE: Layout = Layout {
    name: "CHOICE.DAT",
    half: 4096,
    most: 256,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// The files in the folder EVOLOS, which somebody copied there.
    #[default]
    Copied,
    A,
    B,
}

impl Place {
    const ALL: [(Place, &str); 3] = [(Place::Copied, "copied"), (Place::A, "a"), (Place::B, "b")];

    fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    fn read(name: &str) -> Option<Place> {
        let mut all = Self::ALL.into_iter();
        all.find_map(|(place, known)| (known == name).then_some(place))
    }

    /// The file with the version, one of [`PLACE_FILES`](crate::PLACE_FILES).
    pub fn file(self) -> Option<usize> {
        (self as usize).checked_sub(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trial {
    pub place: Place,
    /// If it says so before the start, the trial has failed.
    pub has_begun: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// Has run before.
    pub good: Place,
    pub trial: Option<Trial>,
}

/// The id of the copied version, by its list. A choice with another id does not
/// count, so whoever copies a version onto the stick gets it.
pub fn base(list: &[u8]) -> Id {
    let mut id = Id::default();
    id.copy_from_slice(&sum(list)[..size_of::<Id>()]);
    id
}

impl Choice {
    /// `None` if a later version wrote something else.
    pub fn read(content: &[u8]) -> Option<Choice> {
        let mut lines = core::str::from_utf8(content).ok()?.lines();
        let mut choice = Choice {
            good: Place::read(lines.next()?.strip_prefix("good ")?)?,
            trial: None,
        };
        for line in lines {
            let (word, place) = line.split_once(' ')?;
            let has_begun = match word {
                "trial" => false,
                "begun" => true,
                _ => return None,
            };
            let place = Place::read(place)?;
            choice.trial = Some(Trial { place, has_begun });
        }
        Some(choice)
    }

    pub fn write(&self) -> String {
        let mut text = format!("good {}\n", self.good.name());
        if let Some(Trial { place, has_begun }) = self.trial {
            let word = if has_begun { "begun" } else { "trial" };
            text += &format!("{word} {}\n", place.name());
        }
        text
    }

    pub fn works(place: Place) -> Choice {
        Choice {
            good: place,
            trial: None,
        }
    }

    pub fn with_trial(self, place: Place) -> Choice {
        let trial = Some(Trial {
            place,
            has_begun: false,
        });
        Choice { trial, ..self }
    }

    /// The version to try once, and what has to be written before it starts.
    pub fn begin(self) -> Option<(Place, Choice)> {
        let trial = self.trial.filter(|trial| !trial.has_begun)?;
        let begun = Some(Trial {
            has_begun: true,
            ..trial
        });
        Some((
            trial.place,
            Choice {
                trial: begun,
                ..self
            },
        ))
    }

    /// Where a new version may go.
    pub fn free(self) -> Place {
        match self.good {
            Place::A => Place::B,
            _ => Place::A,
        }
    }
}

/// The newest of both copies, whether it counts or not.
fn newest(file: &[u8]) -> Option<(usize, Record)> {
    let copies = file.chunks(CHOICE.half).enumerate();
    let copies = copies.filter_map(|(half, data)| Some((half, Record::read(data, CHOICE.most)?)));
    copies.max_by_key(|(_, copy)| copy.counter)
}

/// What the whole file says for this copied version.
pub fn read_choice(file: &[u8], base: &Id) -> Option<Choice> {
    let (_, record) = newest(file).filter(|(_, record)| record.id == *base)?;
    Choice::read(&record.content)
}

/// What to write into the whole file, and where. The copy that counts until
/// then stays.
pub fn write_choice(file: &[u8], base: &Id, choice: Choice) -> Option<(usize, Vec<u8>)> {
    let (half, counter) = newest(file).map_or((1, 0), |(half, record)| (half, record.counter));
    let record = Record {
        id: *base,
        counter: counter.checked_add(1)?,
        content: choice.write().into(),
    };
    Some(((1 - half) * CHOICE.half, record.write(CHOICE.most)?))
}

/// What the first program tells the one that it starts.
pub fn options(place: Place, is_trial: bool) -> String {
    format!("{}{}", place.name(), if is_trial { " trial" } else { "" })
}

/// Without any, somebody started the program directly.
pub fn read_options(text: &str) -> (Place, bool) {
    let mut words = text.split_ascii_whitespace();
    let place = words.next().and_then(Place::read).unwrap_or_default();
    (place, words.next() == Some("trial"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Place; 3] = [Place::Copied, Place::A, Place::B];

    #[test]
    fn a_choice_survives_the_stick() {
        for good in ALL {
            let choice = Choice::works(good);
            let next = choice.with_trial(choice.free());
            let (_, begun) = next.begin().unwrap();
            for choice in [choice, next, begun] {
                assert_eq!(Choice::read(choice.write().as_bytes()), Some(choice));
                assert!(choice.write().len() <= CHOICE.most);
            }
        }
        for bad in ["", "good", "good c\n", "trial a\n", "good a\nlater b\n"] {
            assert_eq!(Choice::read(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn a_trial_begins_only_once() {
        let choice = Choice::default();
        assert_eq!(choice.begin(), None);
        let (place, begun) = choice.with_trial(Place::A).begin().unwrap();
        assert_eq!(place, Place::A);
        assert_eq!((begun.good, begun.begin()), (Place::Copied, None));
        assert_eq!(Choice::works(Place::A).begin(), None);
    }

    #[test]
    fn a_version_that_works_is_never_overwritten() {
        for good in ALL {
            let free = Choice::works(good).free();
            assert!(free != good && free != Place::Copied);
        }
    }

    #[test]
    fn the_started_program_knows_where_its_files_are() {
        for place in ALL {
            for is_trial in [false, true] {
                let options = options(place, is_trial);
                assert_eq!(read_options(&options), (place, is_trial));
            }
        }
        assert_eq!(read_options(""), (Place::Copied, false));
        assert_eq!(read_options("\\EFI\\BOOT x"), (Place::Copied, false));
    }

    fn save(file: &mut [u8], base: &Id, choice: Choice) {
        let (start, data) = write_choice(file, base, choice).unwrap();
        file[start..start + data.len()].copy_from_slice(&data);
    }

    #[test]
    fn a_choice_belongs_to_the_copied_version() {
        let [one, two] = [b"list 1", b"list 2"].map(|list| base(list));
        let mut file = vec![0; CHOICE.bytes()];
        assert_eq!(read_choice(&file, &one), None);
        save(&mut file, &one, Choice::works(Place::A));
        assert_eq!(read_choice(&file, &one), Some(Choice::works(Place::A)));
        assert_eq!(read_choice(&file, &two), None);
        save(&mut file, &two, Choice::works(Place::B));
        assert_eq!(read_choice(&file, &two), Some(Choice::works(Place::B)));
        assert_eq!(read_choice(&file, &one), None, "only the newest counts");
    }

    #[test]
    fn a_power_cut_leaves_the_old_choice() {
        let id = base(b"list");
        let old = Choice::works(Place::A);
        let mut file = vec![0; CHOICE.bytes()];
        save(&mut file, &id, Choice::default());
        save(&mut file, &id, old);
        let (start, data) = write_choice(&file, &id, old.with_trial(Place::B)).unwrap();
        // Behind it are only zeros.
        let last = data.iter().rposition(|byte| *byte != 0).unwrap();
        for length in 0..=last {
            let mut cut = file.clone();
            cut[start..start + length].copy_from_slice(&data[..length]);
            assert_eq!(read_choice(&cut, &id), Some(old), "{length}");
        }
        file[start..start + data.len()].copy_from_slice(&data);
        assert_eq!(read_choice(&file, &id), Some(old.with_trial(Place::B)));
    }
}
