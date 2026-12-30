//! How all tasks are written. The first byte names the form. What another version
//! wrote in a form of its own is not read, and so never written over.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    MAX_LIVE_TASKS, MAX_PAST_TASKS, MAX_TASK_KEY, MAX_TASK_PARTS, MAX_TASK_STEP, MAX_TASK_TEXT,
    MAX_TASK_THING, MAX_TASK_TITLE, MAX_TASKS, TaskPart, TaskState, TaskTag,
};
use evolos_saved::TASKS;
use serde::{Deserialize, Serialize};

use crate::{
    kept::{Kept, Words, is_key},
    moment::Moment,
};

/// A change of anything below needs a new number here.
const FORM: u8 = 1;

#[derive(Serialize, Deserialize)]
struct Saved {
    part: TaskPart,
    key: String,
    title: String,
    text: String,
    step: String,
    thing: String,
    tags: Vec<TaskTag>,
    state: TaskState,
    is_over: bool,
    by_person: bool,
    since: Option<u64>,
    finished: Option<u64>,
    until: Option<u64>,
}

/// Bytes of the longest one: its texts, their lengths, and everything else.
const LONGEST: usize = MAX_TASK_KEY
    + MAX_TASK_TITLE
    + MAX_TASK_TEXT
    + MAX_TASK_STEP
    + MAX_TASK_THING
    + 5 * 2
    + (1 + TaskTag::COUNT)
    + 4
    + 3 * 11;
/// The form and the number of tasks come first.
const _: () = assert!(3 + MAX_TASKS * LONGEST <= TASKS.most);

#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// The tasks in their order. `started` says when the steady clock began.
pub fn write(tasks: &[Kept], started: Option<u64>) -> Vec<u8> {
    let tasks: Vec<Saved> = tasks.iter().map(|task| Saved::new(task, started)).collect();
    postcard::to_extend(&tasks, Vec::from([FORM])).expect("tasks can always be written")
}

/// Without numbers. A new file is empty. Everything that this version would not
/// write means that something is wrong.
pub fn read(data: &[u8]) -> Result<Vec<Kept>, Unreadable> {
    let (form, rest) = match data {
        [] => return Ok(Vec::new()),
        [form, rest @ ..] => (*form, rest),
    };
    if form != FORM {
        return Err(Unreadable);
    }
    let Ok((saved, [])) = postcard::take_from_bytes::<Vec<Saved>>(rest) else {
        return Err(Unreadable);
    };
    let tasks: Vec<Kept> = saved.into_iter().map(Saved::kept).collect();
    are_possible(&tasks).then_some(tasks).ok_or(Unreadable)
}

fn are_possible(tasks: &[Kept]) -> bool {
    let mut parts: Vec<TaskPart> = tasks.iter().map(|task| task.part).collect();
    parts.sort_unstable();
    parts.dedup();
    let has_room = |part: &TaskPart| {
        let all = tasks.iter().filter(|task| task.part == *part);
        let live = tasks.iter().filter(|task| task.is_live_of(*part)).count();
        live <= MAX_LIVE_TASKS && all.count() - live <= MAX_PAST_TASKS
    };
    let is_possible = |(index, task): (usize, &Kept)| {
        let mut before = tasks[..index].iter();
        let is_double = !task.is_over && before.any(|one| one.is_live(task.part, &task.key));
        let is_done = task.state == TaskState::Done;
        is_key(&task.key)
            && task.words.are_in_limits()
            && !is_double
            && (is_done || !task.is_over && !task.by_person)
    };
    parts.len() <= MAX_TASK_PARTS
        && parts.iter().all(has_room)
        && tasks.iter().enumerate().all(is_possible)
}

impl Saved {
    fn new(task: &Kept, started: Option<u64>) -> Saved {
        let words = task.words.clone();
        Saved {
            part: task.part,
            key: task.key.clone(),
            title: words.title,
            text: words.text,
            step: words.step,
            thing: words.thing,
            tags: words.tags,
            state: task.state,
            is_over: task.is_over,
            by_person: task.by_person,
            since: task.since.date(started),
            finished: task.finished.and_then(|time| time.date(started)),
            until: words.until,
        }
    }

    fn kept(self) -> Kept {
        let words = Words {
            title: self.title,
            text: self.text,
            step: self.step,
            thing: self.thing,
            tags: self.tags,
            until: self.until,
        };
        let since = Moment::saved(self.since);
        let is_done = self.state == TaskState::Done;
        Kept {
            state: self.state,
            is_over: self.is_over,
            by_person: self.by_person,
            finished: is_done.then(|| Moment::saved(self.finished)),
            ..Kept::new(0, self.part, self.key, words, since)
        }
    }
}
