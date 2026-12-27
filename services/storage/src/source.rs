//! Hands on the document that a person put on the stick for a new driver.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{MAX_SOURCE, SOURCE_FILE, SourceEvent, parts};

use crate::{
    Watched,
    fat::{Disk, TooLarge, read_file},
};

#[derive(Default)]
pub struct SourceFile {
    is_wanted: bool,
    events: Vec<SourceEvent>,
}

impl SourceFile {
    pub fn request(&mut self) {
        self.is_wanted = true;
        self.events.clear();
    }

    pub fn is_wanted(&self) -> bool {
        self.is_wanted
    }

    pub fn take_events(&mut self) -> Vec<SourceEvent> {
        core::mem::take(&mut self.events)
    }

    pub fn no_stick(&mut self) {
        if core::mem::take(&mut self.is_wanted) {
            self.events.push(SourceEvent::Missing);
        }
    }

    /// The volume with the file begins at the block `start`.
    pub fn work(&mut self, disk: impl Disk, start: u64) {
        if !core::mem::take(&mut self.is_wanted) {
            return;
        }
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let content = read_file(&mut disk, start, SOURCE_FILE, MAX_SOURCE);
        self.events = match content {
            _ if disk.has_failed => [SourceEvent::Unreadable].into(),
            None => [SourceEvent::Missing].into(),
            Some(Err(TooLarge)) => [SourceEvent::TooLong].into(),
            Some(Ok(data)) if !is_text(&data) => [SourceEvent::Unreadable].into(),
            Some(Ok(data)) => {
                let text = String::from_utf8_lossy(&data);
                let mut rest = parts(&text).peekable();
                let mut events = Vec::new();
                while let Some(part) = rest.next() {
                    events.push(SourceEvent::Part {
                        text: part.into(),
                        last: rest.peek().is_none(),
                    });
                }
                events
            }
        };
    }
}

fn is_text(data: &[u8]) -> bool {
    !data.contains(&0) && !data.starts_with(b"%PDF")
}
