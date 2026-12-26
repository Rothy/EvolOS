//! Keeps the list of paired devices for the cell `devices`, in a file of its
//! own. What it says is not looked at here, and nobody else gets it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{DeviceListEvent, DeviceListRequest, MAX_TEXT, Saving};
use evolos_saved::{DEVICES, Id};

use crate::{Attempt, Watched, fat::Disk, file::SavedFile};

#[derive(Default)]
pub struct DeviceList {
    file: Option<SavedFile>,
    /// The newest list. `None` until it was read, and until then nothing is
    /// saved: a new list must never replace one that was not seen yet.
    content: Option<Vec<u8>>,
    /// The list that is still arriving.
    parts: Vec<u8>,
    /// Set while there is something to do on the stick.
    attempt: Option<Attempt>,
    /// How much of the list the user of this service has. `None` if there is
    /// nothing to tell.
    told: Option<usize>,
    /// There is no stick with a list, as far as anybody knows.
    is_missing: bool,
    saving: Option<Saving>,
}

impl DeviceList {
    pub fn user_connected(&mut self) {
        self.parts.clear();
        self.told = self.content.is_some().then_some(0);
        self.saving = self.is_missing.then_some(Saving::Fails);
    }

    pub fn stick_opened(&mut self) {
        self.file = None;
        self.attempt = Some(Attempt::default());
    }

    pub fn stick_gone(&mut self) {
        self.file = None;
        self.attempt = None;
    }

    /// The stick did not come in time. It can still come later.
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

    /// The next message, so that a long list never has to wait in a channel.
    pub fn next_event(&mut self) -> Option<DeviceListEvent> {
        if let (Some(start), Some(content)) = (self.told, &self.content) {
            let end = content.len().min(start + MAX_TEXT);
            let last = end == content.len();
            self.told = (!last).then_some(end);
            let data = content[start..end].into();
            return Some(DeviceListEvent::Content { data, last });
        }
        self.saving.take().map(DeviceListEvent::Saving)
    }

    pub fn request(&mut self, request: DeviceListRequest) {
        let DeviceListRequest::Save { data, last } = request;
        self.parts.extend(data);
        if self.parts.len() > DEVICES.most {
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
                self.attempt = Some(Attempt::default());
            }
        }
    }

    /// Returns a line for the log.
    pub fn work(
        &mut self,
        disk: impl Disk,
        start: u64,
        id: &Id,
        now: Duration,
    ) -> Option<&'static str> {
        let attempt = self.attempt.take_if(|attempt| attempt.due <= now)?;
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        if self.file.is_none() {
            self.file = SavedFile::open(&mut disk, start, id, DEVICES);
            // Without one half, the other could be the older one.
            if disk.has_failed {
                self.file = None;
                self.attempt = attempt.next(now);
                if self.attempt.is_none() {
                    self.fails();
                }
                return Some("the list of devices cannot be read");
            }
            let Some(file) = &self.file else {
                self.fails();
                return Some("the stick has no file for devices");
            };
            self.is_missing = false;
            if self.content.is_none() {
                self.content = Some(file.content().into());
                self.told = Some(0);
                return Some("read the list of devices");
            }
        }
        let (file, content) = (self.file.as_mut()?, self.content.as_ref()?);
        if file.content() != content && file.save(&mut disk, content.clone()).is_none() {
            self.attempt = attempt.next(now);
            if self.attempt.is_none() {
                self.saving = Some(Saving::Fails);
            }
            return Some("the stick does not take the list of devices");
        }
        self.saving = Some(Saving::Done);
        Some("saved the list of devices")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fat::tests::{START, Stick, stick};
    use alloc::vec;
    use evolos_saved::Record;

    const ID: Id = *b"0123456789abcdef";
    const NOW: Duration = Duration::ZERO;

    impl Disk for &mut Stick {
        fn read(&mut self, block: u64) -> Option<Vec<u8>> {
            (**self).read(block)
        }
        fn write(&mut self, block: u64, data: &[u8]) -> Option<()> {
            (**self).write(block, data)
        }
        fn flush(&mut self) -> Option<()> {
            (**self).flush()
        }
    }

    fn new_stick() -> Stick {
        let mut stick = stick(3000);
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        let mut data = record.write(DEVICES.most).unwrap();
        data.resize(DEVICES.bytes(), 0);
        stick.add_file(b"DEVICES DAT", 1000, &data);
        stick.writes = 0;
        stick
    }

    fn save(list: &mut DeviceList, content: &[u8]) {
        let count = content.len().div_ceil(MAX_TEXT).max(1);
        for index in 0..count {
            let part = content.chunks(MAX_TEXT).nth(index).unwrap_or_default();
            list.request(DeviceListRequest::Save {
                data: part.into(),
                last: index + 1 == count,
            });
        }
    }

    /// What the cell `devices` gets, with the list in one piece.
    fn heard(list: &mut DeviceList) -> (Option<Vec<u8>>, Vec<Saving>) {
        let (mut whole, mut data, mut saving) = (None, Vec::new(), Vec::new());
        while let Some(event) = list.next_event() {
            match event {
                DeviceListEvent::Content { data: part, last } => {
                    data.extend(part);
                    if last {
                        whole = Some(core::mem::take(&mut data));
                    }
                }
                DeviceListEvent::Saving(state) => saving.push(state),
            }
        }
        (whole, saving)
    }

    fn work(list: &mut DeviceList, stick: &mut Stick) {
        list.work(stick, START, &ID, NOW);
    }

    fn opened(stick: &mut Stick) -> DeviceList {
        let mut list = DeviceList::default();
        list.user_connected();
        list.stick_opened();
        work(&mut list, stick);
        list
    }

    #[test]
    fn the_longest_list_survives_a_restart() {
        let mut stick = new_stick();
        let mut list = opened(&mut stick);
        assert_eq!(heard(&mut list), (Some(vec![]), vec![]));
        for length in [1, MAX_TEXT, DEVICES.most] {
            let content: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
            save(&mut list, &content);
            work(&mut list, &mut stick);
            assert_eq!(heard(&mut list), (None, vec![Saving::Done]));
            let mut next = opened(&mut stick);
            assert!(heard(&mut next).0 == Some(content), "{length}");
        }
        save(&mut list, &vec![0; DEVICES.most + 1]);
        assert_eq!(heard(&mut list).1, [Saving::Fails]);
    }

    #[test]
    fn a_stick_that_comes_late_keeps_its_list() {
        let mut stick = new_stick();
        let mut before = opened(&mut stick);
        save(&mut before, b"old");
        work(&mut before, &mut stick);
        let mut list = DeviceList::default();
        list.user_connected();
        list.no_stick();
        assert_eq!(heard(&mut list), (None, vec![Saving::Fails]));
        save(&mut list, b"new and nearly empty");
        assert_eq!(heard(&mut list), (None, vec![Saving::Fails]));
        list.stick_opened();
        work(&mut list, &mut stick);
        assert_eq!(heard(&mut list).0.unwrap(), b"old");
    }

    #[test]
    fn a_change_waits_for_the_stick() {
        let mut stick = new_stick();
        let mut list = opened(&mut stick);
        heard(&mut list);
        list.stick_gone();
        save(&mut list, b"changed");
        assert_eq!(heard(&mut list).1, [Saving::Fails]);
        list.stick_opened();
        work(&mut list, &mut stick);
        assert_eq!(heard(&mut list), (None, vec![Saving::Done]));
        assert_eq!(heard(&mut opened(&mut stick)).0.unwrap(), b"changed");
        // A cell that was restarted gets the newest list.
        list.user_connected();
        assert_eq!(heard(&mut list).0.unwrap(), b"changed");
    }

    #[test]
    fn a_power_cut_leaves_a_whole_list() {
        let mut stick = new_stick();
        let mut list = opened(&mut stick);
        save(&mut list, &[1; 3000]);
        work(&mut list, &mut stick);
        for writes in 0..6 {
            let mut cut = stick.clone();
            cut.writes_left = Some(writes);
            let mut list = opened(&mut cut);
            save(&mut list, &[2; 3000]);
            work(&mut list, &mut cut);
            cut.writes_left = None;
            assert_eq!(heard(&mut opened(&mut cut)).0.unwrap(), [1; 3000]);
        }
    }

    #[test]
    fn a_stick_without_the_file_is_not_written() {
        let mut stick = stick(3000);
        let mut list = opened(&mut stick);
        assert_eq!(heard(&mut list), (None, vec![Saving::Fails]));
        save(&mut list, b"new");
        work(&mut list, &mut stick);
        assert_eq!(stick.writes, 0);
        let mut other = new_stick();
        list.stick_opened();
        list.work(&mut other, START, b"another stick...", NOW);
        assert_eq!(other.writes, 0);
    }
}
