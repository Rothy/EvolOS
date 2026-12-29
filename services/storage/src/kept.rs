//! Keeps one file for another cell. What it says is not looked at here.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{MAX_TEXT, Saving};
use evolos_saved::{Id, Layout};

use crate::{Attempt, Watched, fat::Disk, file::SavedFile};

/// For the log.
pub struct Lines {
    pub was_read: &'static str,
    pub was_saved: &'static str,
    pub is_missing: &'static str,
    pub cannot_be_read: &'static str,
    pub is_not_taken: &'static str,
}

/// What the user of this service hears about one file.
pub enum News {
    Content { data: Vec<u8>, last: bool },
    Saving(Saving),
}

/// One of the files.
pub struct Kept {
    layout: Layout,
    lines: &'static Lines,
    file: Option<SavedFile>,
    /// The newest one. `None` until it was read, and until then nothing is
    /// saved: something new must never replace what was not seen yet.
    content: Option<Vec<u8>>,
    /// The new content that is still arriving.
    parts: Vec<u8>,
    /// Set while there is something to do on the stick.
    attempt: Option<Attempt>,
    /// How much of the content the user of this service has. `None` if there is
    /// nothing to tell.
    told: Option<usize>,
    /// There is no stick with this file, as far as anybody knows.
    pub is_missing: bool,
    saving: Option<Saving>,
}

impl Kept {
    pub fn new(layout: Layout, lines: &'static Lines) -> Self {
        Kept {
            layout,
            lines,
            file: None,
            content: None,
            parts: Vec::new(),
            attempt: None,
            told: None,
            is_missing: false,
            saving: None,
        }
    }

    pub fn was_read(&self) -> bool {
        self.content.is_some()
    }

    pub fn user_connected(&mut self) {
        self.parts.clear();
        self.told = self.content.is_some().then_some(0);
        self.saving = self.is_failing().then_some(Saving::Fails);
    }

    /// What is new now would not get to the stick, as far as anybody knows.
    fn is_failing(&self) -> bool {
        let is_gone = self.was_read() && self.file.is_none() && self.attempt.is_none();
        self.is_missing || is_gone || self.attempt.is_some_and(Attempt::is_slow)
    }

    pub fn stick_opened(&mut self) {
        self.file = None;
        self.attempt = Some(Attempt::default());
    }

    pub fn stick_gone(&mut self) {
        self.file = None;
        self.attempt = None;
        if self.was_read() {
            self.saving = Some(Saving::Fails);
        }
    }

    pub fn no_stick(&mut self) {
        if self.content.is_none() && !self.is_missing {
            self.fails();
        }
    }

    fn fails(&mut self) {
        self.is_missing = true;
        self.saving = Some(Saving::Fails);
    }

    pub fn due(&self) -> Option<Duration> {
        self.attempt.map(|attempt| attempt.due)
    }

    pub fn next_news(&mut self) -> Option<News> {
        if let (Some(start), Some(content)) = (self.told, &self.content) {
            let end = content.len().min(start + MAX_TEXT);
            let last = end == content.len();
            self.told = (!last).then_some(end);
            let data = content[start..end].into();
            return Some(News::Content { data, last });
        }
        self.saving.take().map(News::Saving)
    }

    pub fn save(&mut self, data: Vec<u8>, last: bool) {
        self.parts.extend(data);
        if self.parts.len() > self.layout.most {
            // Only a cell that has gone mad sends so much.
            self.parts.clear();
            self.saving = Some(Saving::Fails);
        } else if last {
            let content = core::mem::take(&mut self.parts);
            if self.content.is_none() {
                self.saving = Some(Saving::Fails);
                return;
            }
            self.content = Some(content);
            if self.is_missing || self.file.is_none() && self.attempt.is_none() {
                self.saving = Some(Saving::Fails);
            } else {
                // At once, but a change makes a stick that fails no better.
                self.attempt.get_or_insert_default().due = Duration::ZERO;
            }
        }
    }

    /// Goes on for as long as the stick is there: it can get better without being
    /// plugged in again, and then a person must not have to do that. Returns
    /// whether the quick tries have ended with this one.
    fn try_again(&mut self, attempt: Attempt, now: Duration) -> bool {
        let next = attempt.next_or_slow(now);
        self.attempt = Some(next);
        next.is_slow() && !attempt.is_slow()
    }

    /// Returns a line for the log. The slow tries say only that one worked, or
    /// they would fill it.
    pub fn work(
        &mut self,
        disk: &mut Watched<impl Disk>,
        start: u64,
        id: &Id,
        now: Duration,
    ) -> Option<&'static str> {
        let attempt = self.attempt.take_if(|attempt| attempt.due <= now)?;
        let lines = self.lines;
        if self.file.is_none() {
            disk.has_failed = false;
            self.file = SavedFile::open(disk, start, id, self.layout);
            // Without one half, the other could be the older one.
            if disk.has_failed {
                self.file = None;
                if self.try_again(attempt, now) {
                    self.fails();
                }
                return (!attempt.is_slow()).then_some(lines.cannot_be_read);
            }
            let Some(file) = &self.file else {
                self.fails();
                return Some(lines.is_missing);
            };
            self.is_missing = false;
            if self.content.is_none() {
                self.content = Some(file.content().into());
                self.told = Some(0);
                // That it failed before does not count any more.
                self.saving = None;
                return Some(lines.was_read);
            }
        }
        let (file, content) = (self.file.as_mut()?, self.content.as_ref()?);
        if file.content() != content && file.save(disk, content.clone()).is_none() {
            if self.try_again(attempt, now) {
                self.saving = Some(Saving::Fails);
            }
            return (!attempt.is_slow()).then_some(lines.is_not_taken);
        }
        self.saving = Some(Saving::Done);
        Some(lines.was_saved)
    }
}
