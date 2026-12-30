//! Keeps the file on the stick the same as the tasks here. The storage writes it
//! and does not read it. Only bytes matter here.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{MAX_TEXT, Saving, TaskFileRequest, TaskKeeping};

/// From one save to the next, however often a part changes something.
pub const PAUSE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Stick {
    /// What is still arriving.
    parts: Vec<u8>,
    /// What the storage has or is getting. `None` until it has said what is there,
    /// and forever if that cannot be read. Then nothing is saved.
    content: Option<Vec<u8>>,
    /// How much of it was sent. `None` if there is nothing to send.
    sent: Option<usize>,
    /// The storage has not said yet what became of it.
    waits: bool,
    fails: bool,
    is_unreadable: bool,
    /// When to look whether something else has to be saved.
    wanted: Option<Duration>,
    last: Option<Duration>,
}

impl Stick {
    /// A new storage says first what is there.
    pub fn connected(&mut self) {
        let (wanted, last) = (self.wanted, self.last);
        *self = Stick {
            wanted,
            last,
            ..Stick::default()
        };
    }

    /// Takes a part. Returns all of it after the last one.
    pub fn receive(&mut self, data: Vec<u8>, last: bool) -> Option<Vec<u8>> {
        self.parts.extend(data);
        last.then(|| core::mem::take(&mut self.parts))
    }

    /// This is there and could be read. What was missing before counts no more.
    pub fn has(&mut self, content: Vec<u8>) {
        self.content = Some(content);
        self.fails = false;
    }

    pub fn is_unreadable(&mut self) {
        self.is_unreadable = true;
    }

    /// Returns whether there is nothing to read.
    pub fn saving(&mut self, saving: Saving) -> bool {
        self.fails = saving == Saving::Fails;
        self.waits = false;
        self.fails && self.content.is_none()
    }

    /// Something is different now. What a person did cannot wait.
    pub fn changed(&mut self, now: Duration, by_person: bool) {
        let next = self.last.map_or(now, |last| now.max(last + PAUSE));
        let at = if by_person { now } else { next };
        self.wanted = Some(self.wanted.map_or(at, |wanted| wanted.min(at)));
    }

    /// One content is sent to its end, and the storage has to answer, before the
    /// next one begins.
    pub fn next(
        &mut self,
        now: Duration,
        write: impl FnOnce() -> Vec<u8>,
    ) -> Option<TaskFileRequest> {
        if self.due().is_some_and(|due| due <= now) {
            self.wanted = None;
            let new = write();
            if self.content.as_ref() != Some(&new) {
                self.content = Some(new);
                (self.sent, self.last, self.waits) = (Some(0), Some(now), true);
            }
        }
        let (start, content) = (self.sent?, self.content.as_ref()?);
        let end = content.len().min(start + MAX_TEXT);
        let last = end == content.len();
        self.sent = (!last).then_some(end);
        let data = content[start..end].into();
        Some(TaskFileRequest::Save { data, last })
    }

    pub fn due(&self) -> Option<Duration> {
        let can_begin = self.content.is_some() && !self.waits;
        self.wanted.filter(|_| can_begin)
    }

    pub fn keeping(&self) -> TaskKeeping {
        if self.is_unreadable {
            TaskKeeping::Unreadable
        } else if self.content.is_some() && !self.fails {
            TaskKeeping::Kept
        } else {
            TaskKeeping::NotKept
        }
    }
}
