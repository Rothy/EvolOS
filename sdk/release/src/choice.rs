//! Which version starts. The first program follows it at every start, and it is
//! never updated, so this must stay readable for the oldest one.

use alloc::{format, string::String};
use evolos_saved::{Id, Layout};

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

    #[test]
    fn a_choice_belongs_to_the_copied_version() {
        assert_ne!(base(b"list 1"), base(b"list 2"));
        assert_eq!(base(b"list 1"), base(b"list 1"));
    }
}
