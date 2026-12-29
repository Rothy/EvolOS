//! What is worth a line in the log. It never contains a name.

use core::fmt;
use evolos_protocol::{ControlProblem, DevicesState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Whether the things can be used, and how many there are.
    Devices(DevicesState, usize),
    /// A person has to agree first. Whether they see the question is up to the chat.
    Waiting,
    /// Measured after a wish.
    Measured(bool),
    /// The device did not do what was wanted.
    NotAsWanted,
    NotSwitched(ControlProblem),
    ChangedElsewhere,
    /// From how many things something was wanted before Automation ran here.
    Remembers(usize),
    /// What was wanted before is damaged, or another version wrote it.
    CannotRemember,
    /// It is longer than allowed, or there are too many.
    Ignored,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Note::Devices(DevicesState::Missing, _) => {
                f.write_str("waits for all things of device management")
            }
            Note::Devices(DevicesState::Passive, count) => {
                write!(f, "things: {count}, used by another EvolOS")
            }
            Note::Devices(DevicesState::Active, count) => write!(f, "things: {count}, ready"),
            Note::Waiting => f.write_str("a person has to agree first"),
            Note::Measured(true) => f.write_str("measured on"),
            Note::Measured(false) => f.write_str("measured off"),
            Note::NotAsWanted => f.write_str("measured something else than wanted"),
            Note::NotSwitched(problem) => write!(f, "not switched: {problem:?}"),
            Note::ChangedElsewhere => f.write_str("something was changed elsewhere"),
            Note::Remembers(count) => write!(f, "knows what was wanted: {count}"),
            Note::CannotRemember => f.write_str("cannot read what was wanted"),
            Note::Ignored => f.write_str("ignored a thing"),
        }
    }
}
