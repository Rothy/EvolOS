//! Hands the file with the keys on, still locked.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{KEY_FILE, KeyFileEvent, MAX_KEY_FILE, MAX_TEXT};

use crate::{
    Attempt, Watched,
    fat::{Disk, TooLarge, read_file},
};

#[derive(Default)]
pub struct KeyFile {
    /// Set while it has to be read.
    attempt: Option<Attempt>,
    /// The user of this service knows what there is, or soon will.
    is_told: bool,
    /// Empty if there is none that can be used, `None` until it was read.
    content: Option<Vec<u8>>,
    events: Vec<KeyFileEvent>,
}

impl KeyFile {
    /// Somebody new wants to know, or there is another stick.
    pub fn read_again(&mut self) {
        *self = KeyFile {
            attempt: Some(Attempt::default()),
            ..KeyFile::default()
        };
    }

    pub fn take_events(&mut self) -> Vec<KeyFileEvent> {
        core::mem::take(&mut self.events)
    }

    pub fn content(&self) -> Option<&[u8]> {
        self.content.as_deref()
    }

    pub fn due(&self) -> Option<Duration> {
        self.attempt.map(|attempt| attempt.due)
    }

    pub fn no_stick(&mut self) {
        if !self.is_told {
            self.tell(&[]);
        }
    }

    /// The volume with the file begins at the block `start`. Returns a line
    /// for the log.
    pub fn work(&mut self, disk: impl Disk, start: u64, now: Duration) -> Option<String> {
        let attempt = self.attempt.take_if(|attempt| attempt.due <= now)?;
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let content = read_file(&mut disk, start, KEY_FILE, MAX_KEY_FILE);
        if disk.has_failed {
            self.attempt = attempt.next(now);
            if self.attempt.is_some() {
                return Some("the file with the keys cannot be read".into());
            }
        }
        let line = match &content {
            Some(Ok(_)) => "found a file with keys",
            Some(Err(_)) => "the file with the keys is too large",
            None => "found no file with keys",
        };
        let is_too_large = matches!(content, Some(Err(TooLarge)));
        let content = content.and_then(Result::ok).unwrap_or_default();
        self.tell(&content);
        if is_too_large {
            self.events = [KeyFileEvent::TooLarge].into();
        }
        self.content = Some(content);
        Some(line.into())
    }

    /// An empty file is like none.
    fn tell(&mut self, data: &[u8]) {
        self.is_told = true;
        let count = data.len().div_ceil(MAX_TEXT);
        let parts = data.chunks(MAX_TEXT).enumerate();
        self.events = parts
            .map(|(index, part)| KeyFileEvent::Content {
                data: part.into(),
                last: index + 1 == count,
            })
            .collect();
        if data.is_empty() {
            self.events.push(KeyFileEvent::Missing);
        }
    }
}
