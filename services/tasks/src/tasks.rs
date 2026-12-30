//! What parts of EvolOS and a person do with the tasks, and what each of them hears.
//! Every call about a part names it by its channel, never by what it says.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    MAX_LIVE_TASKS, MAX_PAST_TASKS, MAX_TASK_PARTS, NewTask, TaskEvent, TaskFileEvent,
    TaskFileRequest, TaskKeeping, TaskPart, TaskProblem, TaskRequest, TaskState, TasksEvent,
    TasksRequest, TimeEvent,
};

use crate::{
    allowance::Allowance,
    kept::{Kept, Words, is_key},
    moment::Moment,
    note::Note,
    saved,
    stick::Stick,
};

/// Longer than the storage waits for a stick. After that, it goes on without one.
pub const PATIENCE: Duration = Duration::from_secs(30);

pub struct Tasks {
    /// Those whose reason is gone are in the order in which they ended.
    all: Vec<Kept>,
    last_id: u32,
    parts: BTreeMap<TaskPart, Part>,
    /// When the steady clock began, in milliseconds since 1970.
    started: Option<u64>,
    stick: Stick,
    /// The tasks here come from the stick already.
    is_loaded: bool,
    /// Parts can ask for something. Before, nobody knows what they have already.
    is_ready: bool,
    began: Duration,
    /// What the chat knows about the stick.
    told: Option<TaskKeeping>,
    /// The chat knows these, and they do not exist any more.
    gone: Vec<u32>,
    counted: Option<(usize, usize)>,
    notes: Vec<Note>,
}

/// What this cell has to remember about one part.
struct Part {
    allowance: Allowance,
    /// It knows that it can begin.
    is_ready: bool,
    refused: Vec<(String, TaskProblem)>,
    was_refused: bool,
}

/// The storage and the clock.
impl Tasks {
    pub fn new(now: Duration) -> Self {
        Tasks {
            all: Vec::new(),
            last_id: 0,
            parts: BTreeMap::new(),
            started: None,
            stick: Stick::default(),
            is_loaded: false,
            is_ready: false,
            began: now,
            told: None,
            gone: Vec::new(),
            counted: None,
            notes: Vec::new(),
        }
    }

    pub fn tick(&mut self, now: Duration) {
        if !self.is_ready && now >= self.began + PATIENCE {
            self.go_on_without_stick();
        }
        // Also for a part that is gone, or its time would be over again and again.
        for part in self.parts.values_mut() {
            part.allowance.has_some(now);
        }
    }

    pub fn time(&mut self, event: TimeEvent, now: Duration) {
        let TimeEvent::Time { started, .. } = event;
        if self.started.replace(started) != Some(started) {
            let is_new = |time: Moment| matches!(time, Moment::Steady(_));
            for task in &mut self.all {
                if is_new(task.since) || task.finished.is_some_and(is_new) {
                    task.is_told = false;
                    self.stick.changed(now, false);
                }
            }
        }
    }

    pub fn storage_connected(&mut self) {
        self.stick.connected();
    }

    pub fn storage(&mut self, event: TaskFileEvent, now: Duration) {
        match event {
            TaskFileEvent::Content { data, last } => {
                if let Some(content) = self.stick.receive(data, last) {
                    self.read(content, now);
                }
            }
            TaskFileEvent::Saving(saving) => {
                if self.stick.saving(saving) && !self.is_ready {
                    self.go_on_without_stick();
                }
            }
        }
    }

    fn read(&mut self, content: Vec<u8>, now: Duration) {
        match saved::read(&content) {
            Ok(saved) => {
                self.stick.has(content);
                if self.is_loaded {
                    // Only the storage has started again, so what is here is newer.
                    self.stick.changed(now, true);
                } else {
                    self.is_loaded = true;
                    self.join(saved, now);
                }
            }
            Err(saved::Unreadable) => {
                self.stick.is_unreadable();
                self.notes.push(Note::Unreadable);
            }
        }
        self.is_ready = true;
        self.count();
    }

    fn go_on_without_stick(&mut self) {
        self.is_ready = true;
        self.notes.push(Note::NothingSaved);
        self.count();
    }

    /// The stick came. If it was late, there are new tasks here already, and those
    /// with the same cause become one.
    fn join(&mut self, saved: Vec<Kept>, now: Duration) {
        let new = core::mem::take(&mut self.all);
        if !new.is_empty() {
            self.stick.changed(now, true);
        }
        for task in saved {
            let id = self.next_id();
            self.all.push(Kept { id, ..task });
        }
        for task in new {
            let mut saved = self.all.iter_mut();
            let same = saved.find(|one| !task.is_over && one.is_live(task.part, &task.key));
            if let Some(same) = same {
                same.words = task.words;
                if task.state != TaskState::Open {
                    // A person said it later than what was saved.
                    (same.state, same.by_person) = (task.state, task.by_person);
                    same.finished = task.finished;
                }
                self.forget(task.id, task.is_told);
            } else if !task.is_over && self.is_full(task.part) {
                self.refuse(task.part, task.key, TaskProblem::Full);
                self.forget(task.id, task.is_told);
            } else {
                self.all.push(task);
            }
        }
        let parts: Vec<TaskPart> = self.all.iter().map(|task| task.part).collect();
        for part in parts {
            self.make_room(part);
        }
        for task in &mut self.all {
            task.is_known = false;
        }
        for part in self.parts.values_mut() {
            part.is_ready = false;
        }
    }

    pub fn next_for_storage(&mut self, now: Duration) -> Option<TaskFileRequest> {
        self.stick
            .next(now, || saved::write(&self.all, self.started))
    }

    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }
}

/// The parts, each on a channel of its own.
impl Tasks {
    /// Returns whether there is room for another part.
    pub fn part_connected(&mut self, part: TaskPart, now: Duration) -> bool {
        let mut known: Vec<TaskPart> = self.all.iter().map(|task| task.part).collect();
        known.extend(self.parts.keys());
        known.sort_unstable();
        known.dedup();
        if !known.contains(&part) && known.len() >= MAX_TASK_PARTS {
            return false;
        }
        // Whoever starts again and again does not get more for it.
        let old = self.parts.remove(&part);
        let new = Part {
            allowance: old.map_or_else(|| Allowance::new(now), |old| old.allowance),
            is_ready: false,
            refused: Vec::new(),
            was_refused: false,
        };
        self.parts.insert(part, new);
        for task in self.all.iter_mut().filter(|task| task.part == part) {
            task.is_known = false;
        }
        true
    }

    /// Whether the next request of this part can be read now.
    pub fn takes_from(&mut self, part: TaskPart, now: Duration) -> bool {
        let part = self.parts.get_mut(&part);
        self.is_ready && part.is_some_and(|part| part.allowance.has_some(now))
    }

    pub fn ask(&mut self, part: TaskPart, request: TaskRequest, now: Duration) {
        if let Some(part) = self.parts.get_mut(&part) {
            part.allowance.take();
        }
        match request {
            TaskRequest::Put(new) => self.put(part, new, now),
            TaskRequest::Close { key } => self.close(part, &key, now),
        }
        self.count();
    }

    fn put(&mut self, part: TaskPart, new: NewTask, now: Duration) {
        let (key, ago) = (new.key.clone(), new.ago);
        let words = Words::new(part, new).filter(|_| is_key(&key));
        let Some(words) = words else {
            return self.refuse(part, short_key(key), TaskProblem::Unusable);
        };
        let mut all = self.all.iter_mut();
        if let Some(task) = all.find(|task| task.is_live(part, &key)) {
            task.is_known = false;
            if task.words != words {
                task.words = words;
                task.is_told = false;
                self.stick.changed(now, false);
            }
            return;
        }
        if self.is_full(part) {
            return self.refuse(part, key, TaskProblem::Full);
        }
        let id = self.next_id();
        let since = Moment::before(now, ago);
        self.all.push(Kept::new(id, part, key, words, since));
        self.stick.changed(now, false);
    }

    fn close(&mut self, part: TaskPart, key: &str, now: Duration) {
        let mut all = self.all.iter();
        let Some(place) = all.position(|task| task.is_live(part, key)) else {
            return;
        };
        let mut task = self.all.remove(place);
        task.close(now);
        self.all.push(task);
        self.make_room(part);
        self.stick.changed(now, false);
    }

    fn is_full(&self, part: TaskPart) -> bool {
        let live = self.all.iter().filter(|task| task.is_live_of(part));
        live.count() >= MAX_LIVE_TASKS
    }

    /// The oldest one of the history goes, but only from the history of this part.
    fn make_room(&mut self, part: TaskPart) {
        let is_past = |task: &Kept| task.is_over && task.part == part;
        while self.all.iter().filter(|task| is_past(task)).count() > MAX_PAST_TASKS
            && let Some(oldest) = self.all.iter().position(is_past)
        {
            let task = self.all.remove(oldest);
            self.forget(task.id, task.is_told);
        }
    }

    /// A chat that reads nothing does not know it, so this list cannot grow.
    fn forget(&mut self, id: u32, was_told: bool) {
        if was_told {
            self.gone.push(id);
        }
    }

    fn refuse(&mut self, part: TaskPart, key: String, problem: TaskProblem) {
        let Some(known) = self.parts.get_mut(&part) else {
            return;
        };
        known.refused.push((key, problem));
        if !core::mem::replace(&mut known.was_refused, true) {
            self.notes.push(Note::Refused(part, problem));
        }
    }

    /// The next message for this part. It hears nothing about the tasks of others.
    pub fn next_for_part(&mut self, part: TaskPart) -> Option<TaskEvent> {
        let known = self.parts.get_mut(&part).filter(|_| self.is_ready)?;
        let mut own = self.all.iter_mut().filter(|task| task.is_live_of(part));
        if let Some(task) = own.find(|task| !task.is_known) {
            task.is_known = true;
            let (key, state) = (task.key.clone(), task.state);
            return Some(TaskEvent::Known { key, state });
        }
        if !core::mem::replace(&mut known.is_ready, true) {
            return Some(TaskEvent::Ready);
        }
        let (key, problem) = known.refused.pop()?;
        Some(TaskEvent::Refused { key, problem })
    }
}

/// A person, over the chat.
impl Tasks {
    pub fn chat_connected(&mut self) {
        self.told = None;
        self.gone.clear();
        for task in &mut self.all {
            task.is_told = false;
        }
    }

    pub fn person(&mut self, request: TasksRequest, now: Duration) {
        let TasksRequest::Set { id, state } = request;
        let mut all = self.all.iter_mut();
        let task = all.find(|task| task.id == id && !task.is_over && task.state != state);
        if let Some(task) = task {
            task.set(state, now);
            self.stick.changed(now, true);
            self.notes.push(Note::SetByPerson(state));
            self.count();
        }
    }

    pub fn next_for_chat(&mut self) -> Option<TasksEvent> {
        let keeping = if self.is_ready {
            self.stick.keeping()
        } else {
            TaskKeeping::Starting
        };
        if self.told.replace(keeping) != Some(keeping) {
            return Some(TasksEvent::Keeping(keeping));
        }
        if let Some(id) = self.gone.pop() {
            return Some(TasksEvent::Gone(id));
        }
        let task = self.all.iter_mut().find(|task| !task.is_told)?;
        task.is_told = true;
        Some(TasksEvent::Task(task.for_chat(self.started)))
    }
}

/// For the main loop.
impl Tasks {
    /// When something has to happen without a message.
    pub fn due(&self) -> Option<Duration> {
        let start = (!self.is_ready).then(|| self.began + PATIENCE);
        let parts = self.parts.values().filter(|_| self.is_ready);
        let parts = parts.filter_map(|part| part.allowance.due());
        let all = start.into_iter().chain(self.stick.due()).chain(parts);
        all.min()
    }

    pub fn take_notes(&mut self) -> Vec<Note> {
        core::mem::take(&mut self.notes)
    }

    fn count(&mut self) {
        let is_open = |task: &&Kept| task.state == TaskState::Open;
        let count = (self.all.len(), self.all.iter().filter(is_open).count());
        if self.is_ready && self.counted.replace(count) != Some(count) {
            let (all, open) = count;
            self.notes.push(Note::Count { all, open });
        }
    }
}

/// It goes back to whoever sent it, so it may be a part of a wrong one.
fn short_key(mut key: String) -> String {
    key.truncate(key.floor_char_boundary(evolos_protocol::MAX_TASK_KEY));
    key
}
