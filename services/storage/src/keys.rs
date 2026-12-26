//! Hands the file with the keys on, still locked. It is never written.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{KEY_FILE, KeyFileEvent, MAX_KEY_FILE, MAX_TEXT};

use crate::{
    Attempt, Watched,
    fat::{Disk, find},
};

#[derive(Default)]
pub struct KeyFile {
    /// Set while it has to be read.
    attempt: Option<Attempt>,
    /// The user of this service knows what there is, or soon will.
    is_told: bool,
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
        let content = read(&mut disk, start);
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
        match content {
            Some(Ok(data)) => self.tell(&data),
            Some(Err(TooLarge)) => {
                self.is_told = true;
                self.events = [KeyFileEvent::TooLarge].into();
            }
            None => self.tell(&[]),
        }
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

struct TooLarge;

fn read(disk: &mut impl Disk, start: u64) -> Option<Result<Vec<u8>, TooLarge>> {
    let place = find(disk, start, &["EVOLOS"], KEY_FILE)?;
    let bytes = place.bytes as usize;
    if bytes > MAX_KEY_FILE {
        return Some(Err(TooLarge));
    }
    let mut data = Vec::with_capacity(bytes);
    let mut index = 0;
    while let Some(block) = place.block(index) {
        data.extend(disk.read(block)?);
        index += 1;
    }
    data.truncate(bytes);
    Some(Ok(data))
}
