//! Tasks: what remains until it is done, whoever noticed it, see
//! docs/adr/0059-monitoring-and-tasks.md

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use serde::{Deserialize, Serialize};

use crate::Saving;

/// A part of EvolOS that can have tasks. The manager names it when it connects the
/// two cells, and no message can. The number is saved with the tasks, so it always
/// stays with this part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TaskPart(pub u8);

impl TaskPart {
    pub const AUTOMATION: TaskPart = TaskPart(1);
}

/// Most parts that can have tasks. The file with all of them has room for so many.
pub const MAX_TASK_PARTS: usize = 4;
/// Most tasks of one part whose reason is not gone.
pub const MAX_LIVE_TASKS: usize = 64;
/// Most tasks of one part whose reason is gone. The oldest one makes room.
pub const MAX_PAST_TASKS: usize = 50;
/// Whoever receives more ignores them.
pub const MAX_TASKS: usize = MAX_TASK_PARTS * (MAX_LIVE_TASKS + MAX_PAST_TASKS);

// All in bytes. A longer key is refused, and a longer text is cut.
pub const MAX_TASK_KEY: usize = 96;
pub const MAX_TASK_TITLE: usize = 100;
pub const MAX_TASK_TEXT: usize = 400;
pub const MAX_TASK_STEP: usize = 200;
pub const MAX_TASK_THING: usize = 64;

/// What helps to sort tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskTag {
    /// It comes from Automation. Only the cell `tasks` sets it.
    Automation,
    /// Whoever looks after this EvolOS takes care of it.
    Operator,
}

impl TaskTag {
    pub const COUNT: usize = 2;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    #[default]
    Open,
    Done,
    NotNow,
}

/// From a part, about its own tasks. It should wait for [`TaskEvent::Ready`] first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskRequest {
    /// Adds a task. If the part has one with this key already, only its words
    /// change: it keeps its beginning and what a person said about it.
    Put(NewTask),
    /// The reason is gone. The task closes and stays in the history. After that,
    /// the same key begins a new one.
    Close { key: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTask {
    /// Names the cause, in words that only this part has to understand.
    pub key: String,
    /// What is to be done.
    pub title: String,
    /// More about it, such as what depends on it. Can be empty.
    pub text: String,
    /// One next step for a person.
    pub step: String,
    /// The name of the thing it is about. Can be empty.
    pub thing: String,
    pub tags: Vec<TaskTag>,
    /// How long ago it began.
    pub ago: Duration,
    /// When it has to be done, in seconds since 1970.
    pub until: Option<u64>,
}

/// For a part, about its own tasks and no others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskEvent {
    /// Comes for each one whose reason is not gone before [`TaskEvent::Ready`], as
    /// the answer to [`TaskRequest::Put`], and after a person changed it.
    Known {
        key: String,
        state: TaskState,
    },
    /// The part knows all of its tasks. It closes those whose reason went away while
    /// it was not there. Comes again if a stick with more of them came late.
    Ready,
    Refused {
        key: String,
        problem: TaskProblem,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskProblem {
    /// The part has [`MAX_LIVE_TASKS`] already.
    Full,
    /// The key or the title is empty, or the key is too long.
    Unusable,
}

/// From a person. Only a person can say that a task is done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TasksRequest {
    Set { id: u32, state: TaskState },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TasksEvent {
    /// Sent first and with every change.
    Keeping(TaskKeeping),
    /// Sent for each task at the beginning, and after every change.
    Task(Task),
    Gone(u32),
}

/// Whether the tasks are still there after a restart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKeeping {
    /// Nobody knows yet what was saved.
    #[default]
    Starting,
    Kept,
    /// There is nothing to save on, or it takes nothing.
    NotKept,
    /// What was saved cannot be read. It stays as it is, and nothing is saved.
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Belongs to this task on one channel.
    pub id: u32,
    pub part: TaskPart,
    pub title: String,
    pub text: String,
    pub step: String,
    pub thing: String,
    pub tags: Vec<TaskTag>,
    pub state: TaskState,
    /// Its part said that the reason is gone. Nobody can change it any more.
    pub is_over: bool,
    /// A person said that it is done. Otherwise, it closed by itself.
    pub by_person: bool,
    /// All in seconds since 1970. `None` if nobody knew the time.
    pub since: Option<u64>,
    pub finished: Option<u64>,
    pub until: Option<u64>,
}

/// From the cell `tasks` to the storage, which does not look at the content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskFileRequest {
    /// A part of the new content.
    Save { data: Vec<u8>, last: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskFileEvent {
    /// A part of what is saved. Comes after connecting, as soon as it was read.
    Content { data: Vec<u8>, last: bool },
    /// What became of the last [`TaskFileRequest::Save`]. `Fails` can also come
    /// before the content, if there is nothing to read.
    Saving(Saving),
}
