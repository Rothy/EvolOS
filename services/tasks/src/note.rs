//! Lines for the log. They say nothing of what is in a task.

use core::fmt;
use evolos_protocol::{TaskPart, TaskProblem, TaskState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Count {
        all: usize,
        open: usize,
    },
    SetByPerson(TaskState),
    /// Only the first time for each channel.
    Refused(TaskPart, TaskProblem),
    Unreadable,
    /// Nobody told what was saved.
    NothingSaved,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Note::Count { all, open } => write!(f, "tasks: {all}, open: {open}"),
            Note::SetByPerson(state) => write!(f, "a person says: {state:?}"),
            Note::Refused(part, problem) => {
                write!(f, "refused a task of part {}: {problem:?}", part.0)
            }
            Note::Unreadable => f.write_str("the saved tasks cannot be read, so they stay"),
            Note::NothingSaved => f.write_str("goes on without saved tasks"),
        }
    }
}
