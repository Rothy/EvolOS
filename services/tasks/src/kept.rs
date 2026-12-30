//! One task, with limits for everything in it.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    MAX_TASK_KEY, MAX_TASK_STEP, MAX_TASK_TEXT, MAX_TASK_THING, MAX_TASK_TITLE, NewTask, Task,
    TaskPart, TaskState, TaskTag,
};

use crate::moment::Moment;

pub struct Kept {
    pub id: u32,
    pub part: TaskPart,
    pub key: String,
    pub words: Words,
    pub state: TaskState,
    /// The reason is gone.
    pub is_over: bool,
    /// A person said that it is done.
    pub by_person: bool,
    pub since: Moment,
    pub finished: Option<Moment>,
    /// The chat knows it as it is.
    pub is_told: bool,
    /// The same for its part.
    pub is_known: bool,
}

/// What the part says about its task, and can change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub text: String,
    pub step: String,
    pub thing: String,
    pub tags: Vec<TaskTag>,
    pub until: Option<u64>,
}

impl Words {
    /// `None` if the title is empty.
    pub fn new(part: TaskPart, new: NewTask) -> Option<Words> {
        let words = Words {
            title: short(new.title, MAX_TASK_TITLE),
            text: short(new.text, MAX_TASK_TEXT),
            step: short(new.step, MAX_TASK_STEP),
            thing: short(new.thing, MAX_TASK_THING),
            tags: tags(part, &new.tags),
            until: new.until,
        };
        (!words.title.trim().is_empty()).then_some(words)
    }

    /// Whether they could have been made here.
    pub fn are_in_limits(&self) -> bool {
        let limits = [
            (&self.title, MAX_TASK_TITLE),
            (&self.text, MAX_TASK_TEXT),
            (&self.step, MAX_TASK_STEP),
            (&self.thing, MAX_TASK_THING),
        ];
        limits.iter().all(|(text, most)| text.len() <= *most) && self.tags.len() <= TaskTag::COUNT
    }
}

impl Kept {
    pub fn new(id: u32, part: TaskPart, key: String, words: Words, since: Moment) -> Kept {
        Kept {
            id,
            part,
            key,
            words,
            state: TaskState::Open,
            is_over: false,
            by_person: false,
            since,
            finished: None,
            is_told: false,
            is_known: false,
        }
    }

    pub fn is_live(&self, part: TaskPart, key: &str) -> bool {
        self.is_live_of(part) && self.key == key
    }

    pub fn is_live_of(&self, part: TaskPart) -> bool {
        !self.is_over && self.part == part
    }

    /// Both have to hear about it again.
    pub fn changed(&mut self) {
        (self.is_told, self.is_known) = (false, false);
    }

    /// The reason is gone. If a person said earlier that it is done, that stays.
    pub fn close(&mut self, now: Duration) {
        self.is_over = true;
        self.finished
            .get_or_insert(Moment::before(now, Duration::ZERO));
        self.state = TaskState::Done;
        self.changed();
    }

    pub fn set(&mut self, state: TaskState, now: Duration) {
        let is_done = state == TaskState::Done;
        self.state = state;
        self.by_person = is_done;
        self.finished = is_done.then(|| Moment::before(now, Duration::ZERO));
        self.changed();
    }

    pub fn for_chat(&self, started: Option<u64>) -> Task {
        let words = self.words.clone();
        Task {
            id: self.id,
            part: self.part,
            title: words.title,
            text: words.text,
            step: words.step,
            thing: words.thing,
            tags: words.tags,
            state: self.state,
            is_over: self.is_over,
            by_person: self.by_person,
            since: self.since.date(started),
            finished: self.finished.and_then(|time| time.date(started)),
            until: words.until,
        }
    }
}

pub fn is_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_TASK_KEY
}

/// Where a task comes from is known by its channel. What the part says about that
/// does not count.
fn tags(part: TaskPart, wanted: &[TaskTag]) -> Vec<TaskTag> {
    let origin = (part == TaskPart::AUTOMATION).then_some(TaskTag::Automation);
    let operator = wanted.contains(&TaskTag::Operator);
    let operator = operator.then_some(TaskTag::Operator);
    origin.into_iter().chain(operator).collect()
}

/// Cuts between two characters.
fn short(mut text: String, most: usize) -> String {
    text.truncate(text.floor_char_boundary(most));
    text
}
