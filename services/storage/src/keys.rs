//! Hands the file with the keys on, still locked, and saves it when its cell
//! changed it.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    KEY_FILE, KeyFileEvent, KeyFileRequest, MAX_KEY_FILE, MAX_TEXT, SettingsEvent,
};

use crate::{
    Attempt, Storage, Watched,
    fat::{Disk, TooLarge, read_file},
    models::new_keys::{Asker, Outcome},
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
        let mut events = core::mem::take(&mut self.events);
        events.retain(|event| matches!(event, KeyFileEvent::Saved(_)));
        *self = KeyFile {
            attempt: Some(Attempt::default()),
            events,
            ..KeyFile::default()
        };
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
        if is_too_large {
            self.is_told = true;
            self.events.push(KeyFileEvent::TooLarge);
        } else {
            self.tell(&content);
        }
        self.content = Some(content);
        Some(line.into())
    }

    /// An empty file is like none.
    fn tell(&mut self, data: &[u8]) {
        self.is_told = true;
        let count = data.len().div_ceil(MAX_TEXT);
        let parts = data.chunks(MAX_TEXT).enumerate();
        let parts = parts.map(|(index, part)| KeyFileEvent::Content {
            data: part.into(),
            last: index + 1 == count,
        });
        self.events.extend(parts);
        if data.is_empty() {
            self.events.push(KeyFileEvent::Missing);
        }
    }
}

/// The parts of a changed file, until it is complete.
#[derive(Default)]
pub struct Changed(Vec<u8>);

impl Changed {
    /// `None` until then. A file that is too large comes back empty.
    fn add(&mut self, data: &[u8], last: bool) -> Option<Vec<u8>> {
        // One byte more than allowed is enough to notice it.
        let room = MAX_KEY_FILE + 1 - self.0.len();
        self.0.extend(&data[..data.len().min(room)]);
        let file = last.then(|| core::mem::take(&mut self.0))?;
        Some(if file.len() > MAX_KEY_FILE {
            Vec::new()
        } else {
            file
        })
    }
}

impl Storage {
    pub fn keys_connected(&mut self) {
        self.changed_keys = Changed::default();
        self.key_file = KeyFile::default();
        self.key_file.read_again();
        self.restart.keys_connected();
    }

    pub fn key_request(&mut self, request: KeyFileRequest) {
        let (base, data, last) = match request {
            KeyFileRequest::Save { base, data, last } => (base, data, last),
            KeyFileRequest::ForRestart(login) => return self.restart.keep(login),
        };
        match self.changed_keys.add(&data, last) {
            None => {}
            Some(file) if file.is_empty() => {
                self.key_file.events.push(KeyFileEvent::Saved(false));
            }
            Some(file) => self.models.replace_keys(Asker::Keys { base }, file),
        }
    }

    /// For the cell with the keys.
    pub fn take_key_events(&mut self) -> Vec<KeyFileEvent> {
        let mut events = core::mem::take(&mut self.key_file.events);
        events.extend(self.restart.take_event());
        events
    }

    pub(crate) fn tell_of_keys(&mut self) {
        for (asker, outcome) in self.models.take_keys_answers() {
            // Without the disk there is nothing to read, and the keys that are
            // open stay open until it is back.
            if outcome != Outcome::Failed && self.open.is_some() {
                self.key_file.read_again();
            }
            let is_saved = outcome == Outcome::Saved;
            match asker {
                Asker::Person => self.events.push(SettingsEvent::KeysCopied(is_saved)),
                Asker::Keys { .. } => self.key_file.events.push(KeyFileEvent::Saved(is_saved)),
            }
        }
    }
}
