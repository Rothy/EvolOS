//! Keeps settings on the stick from which EvolOS started.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod fat;
mod file;
mod report;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{
    BlockEvent, MAX_SETTING_NAME, MAX_SETTING_VALUE, SavedFiles, Saving, SettingsEvent,
    SettingsRequest,
};

use fat::Disk;
use file::SettingsFile;

/// Together they always fit into the file.
const MAX_SETTINGS: usize = 64;
/// Several changes in a row are written once.
const DELAY: Duration = Duration::from_millis(300);
/// How long a change may wait for the stick before the user hears of it.
const PATIENCE: Duration = Duration::from_secs(20);
/// A device that comes and goes must not wear out the stick.
const MAX_REPORTS: u32 = 50;
/// More than anybody plugs in.
const MAX_DISKS: usize = 32;

/// All disks, by their number.
pub trait Disks {
    type Disk<'a>: Disk
    where
        Self: 'a;

    fn disk(&mut self, number: u32, blocks: u64) -> Self::Disk<'_>;
}

struct OpenFile {
    disk: u32,
    blocks: u64,
    file: SettingsFile,
}

#[derive(Default)]
pub struct Storage {
    /// `None` until the manager has spoken.
    files: Option<Option<SavedFiles>>,
    /// Not looked at yet.
    disks: Vec<(u32, u64)>,
    open: Option<OpenFile>,
    settings: BTreeMap<String, String>,
    /// Set before the stick was read, so they count more.
    early: BTreeSet<String>,
    was_read: bool,
    unsaved_since: Option<Duration>,
    /// What the user of this service heard last.
    saving: Option<Saving>,
    /// What the PC consists of.
    report: Option<String>,
    /// It may not be on this stick yet.
    is_report_new: bool,
    reports: u32,
    events: Vec<SettingsEvent>,
    notes: Vec<String>,
}

impl Storage {
    pub fn take_events(&mut self) -> Vec<SettingsEvent> {
        core::mem::take(&mut self.events)
    }

    /// Lines for the log.
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    fn note(&mut self, line: String) {
        self.notes.push(line);
    }

    pub fn files(&mut self, files: Option<SavedFiles>) {
        self.files = Some(files);
    }

    pub fn report(&mut self, text: String) {
        self.report = Some(text);
        self.is_report_new = true;
    }

    pub fn disk(&mut self, event: BlockEvent) {
        match event {
            BlockEvent::Disk { disk, blocks, .. } if self.disks.len() < MAX_DISKS => {
                self.disks.push((disk, blocks));
            }
            BlockEvent::Gone { disk } => {
                self.disks.retain(|(number, _)| *number != disk);
                self.open.take_if(|open| open.disk == disk);
            }
            _ => {}
        }
    }

    pub fn disks_lost(&mut self) {
        self.disks.clear();
        self.open = None;
    }

    pub fn user_connected(&mut self) {
        self.events.clear();
        self.saving = None;
        if self.was_read {
            self.tell_all();
        }
    }

    pub fn request(&mut self, request: SettingsRequest, now: Duration) {
        let SettingsRequest::Set { name, value } = request;
        let is_new = !self.settings.contains_key(&name);
        if !is_setting(&name, &value) || is_new && self.settings.len() >= MAX_SETTINGS {
            self.note("refused a setting".into());
            return;
        }
        if value.is_empty() {
            self.settings.remove(&name);
        } else {
            self.settings.insert(name.clone(), value);
        }
        if !self.was_read {
            self.early.insert(name);
        }
        self.unsaved_since.get_or_insert(now);
        if self.saving == Some(Saving::Done) {
            self.saving = None;
        }
    }

    /// Does what is due.
    pub fn work(&mut self, disks: &mut impl Disks, now: Duration) {
        if let Some(Some(files)) = self.files {
            while self.open.is_none()
                && let Some((disk, blocks)) = self.disks.pop()
            {
                self.open(disks, files, disk, blocks, now);
            }
            self.save_report(disks, files);
        }
        let Some(since) = self.unsaved_since else {
            return;
        };
        if self.open.is_some() {
            if now >= since + DELAY {
                self.save(disks);
            }
        } else if self.files == Some(None) || now >= since + PATIENCE {
            self.tell(Saving::Fails);
        }
    }

    pub fn deadline(&self) -> Option<Duration> {
        let since = self.unsaved_since?;
        if self.open.is_some() {
            Some(since + DELAY)
        } else {
            (self.saving != Some(Saving::Fails)).then_some(since + PATIENCE)
        }
    }

    fn open(
        &mut self,
        disks: &mut impl Disks,
        files: SavedFiles,
        disk: u32,
        blocks: u64,
        now: Duration,
    ) {
        let mut open = disks.disk(disk, blocks);
        let Some(file) = SettingsFile::open(&mut open, files.start, &files.id) else {
            self.note(format!("disk {disk} is another one"));
            return;
        };
        if !self.was_read {
            for (name, value) in read(file.content()) {
                if !self.early.contains(&name) {
                    self.settings.insert(name, value);
                }
            }
            self.was_read = true;
            self.early.clear();
            self.tell_all();
        }
        self.note(format!(
            "found {} settings on disk {disk}",
            self.settings.len()
        ));
        if file.content() != write(&self.settings) {
            self.unsaved_since.get_or_insert(now);
        }
        self.open = Some(OpenFile { disk, blocks, file });
        self.is_report_new = true;
    }

    fn save_report(&mut self, disks: &mut impl Disks, files: SavedFiles) {
        let (Some(open), Some(text)) = (&self.open, &self.report) else {
            return;
        };
        if !core::mem::take(&mut self.is_report_new) || self.reports >= MAX_REPORTS {
            return;
        }
        let mut disk = disks.disk(open.disk, open.blocks);
        match report::save(&mut disk, files.start, text) {
            Ok(written) => {
                self.reports += u32::from(written > 0);
                self.note("saved the hardware report".into());
            }
            Err(reason) => self.note(format!("the hardware report {reason}")),
        }
    }

    fn save(&mut self, disks: &mut impl Disks) {
        let Some(open) = &mut self.open else {
            return;
        };
        let content = write(&self.settings);
        if open.file.content() != content {
            let mut disk = disks.disk(open.disk, open.blocks);
            if open.file.save(&mut disk, content).is_none() {
                let disk = open.disk;
                self.open = None;
                self.note(format!("disk {disk} does not take the settings"));
                self.tell(Saving::Fails);
                return;
            }
            self.note(format!("saved {} settings", self.settings.len()));
        }
        self.unsaved_since = None;
        self.tell(Saving::Done);
    }

    fn tell(&mut self, saving: Saving) {
        if self.saving.replace(saving) != Some(saving) {
            self.events.push(SettingsEvent::Saving(saving));
        }
    }

    fn tell_all(&mut self) {
        let settings = self.settings.iter();
        self.events
            .extend(settings.map(|(name, value)| SettingsEvent::Value {
                name: name.clone(),
                value: value.clone(),
            }));
    }
}

/// A value can be empty.
fn is_setting(name: &str, value: &str) -> bool {
    let is_allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.');
    !name.is_empty()
        && name.len() <= MAX_SETTING_NAME
        && name.bytes().all(is_allowed)
        && value.len() <= MAX_SETTING_VALUE
        && !value.contains(char::is_control)
}

/// One line for each setting.
fn write(settings: &BTreeMap<String, String>) -> Vec<u8> {
    let lines = settings.iter();
    let lines = lines.flat_map(|(name, value)| [name, " ", value, "\n"]);
    lines.collect::<String>().into_bytes()
}

fn read(content: &[u8]) -> BTreeMap<String, String> {
    let text = core::str::from_utf8(content).unwrap_or_default();
    let settings = text.lines().filter_map(|line| line.split_once(' '));
    settings
        .filter(|(name, value)| is_setting(name, value) && !value.is_empty())
        .take(MAX_SETTINGS)
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fat::tests::{START, Stick},
        file::tests::{ID, new_stick},
        report::tests::{add_file, content as report_on},
    };
    use evolos_saved::{MAX_CONTENT, REPORT_HEADER, fill_report};

    #[derive(Default)]
    struct Shelf(BTreeMap<u32, Stick>);

    impl Disks for Shelf {
        type Disk<'a> = &'a mut Stick;

        fn disk(&mut self, number: u32, _: u64) -> &mut Stick {
            self.0.get_mut(&number).unwrap()
        }
    }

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

    const FILES: SavedFiles = SavedFiles {
        id: ID,
        start: START,
    };
    const LATER: Duration = Duration::from_secs(1);

    fn set(name: &str, value: &str) -> SettingsRequest {
        SettingsRequest::Set {
            name: name.into(),
            value: value.into(),
        }
    }

    fn value(name: &str, value: &str) -> SettingsEvent {
        SettingsEvent::Value {
            name: name.into(),
            value: value.into(),
        }
    }

    fn plugged(disk: u32) -> BlockEvent {
        BlockEvent::Disk {
            disk,
            blocks: 1 << 30,
            name: "stick".into(),
        }
    }

    fn started(shelf: &mut Shelf, disk: u32) -> Storage {
        let mut storage = Storage::default();
        storage.user_connected();
        storage.files(Some(FILES));
        storage.disk(plugged(disk));
        storage.work(shelf, Duration::ZERO);
        storage
    }

    const DONE: SettingsEvent = SettingsEvent::Saving(Saving::Done);
    const FAILS: SettingsEvent = SettingsEvent::Saving(Saving::Fails);

    #[test]
    fn settings_are_there_after_a_restart() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        assert_eq!(storage.take_events(), []);
        storage.request(set("keyboard", "german"), Duration::ZERO);
        storage.request(set("model.1", "192.168.1.30:11434 a b"), Duration::ZERO);
        assert_eq!(storage.deadline(), Some(DELAY));
        storage.work(&mut shelf, Duration::ZERO);
        assert_eq!(shelf.0[&1].writes, 0, "more may come");
        storage.work(&mut shelf, LATER);
        assert_eq!((shelf.0[&1].writes, storage.deadline()), (1, None));
        assert_eq!(storage.take_events(), [DONE]);

        storage.request(set("keyboard", "german"), LATER);
        storage.work(&mut shelf, 2 * LATER);
        assert_eq!(shelf.0[&1].writes, 1, "nothing is new");
        assert_eq!(storage.take_events(), [DONE]);

        let mut storage = started(&mut shelf, 1);
        let saved = [
            value("keyboard", "german"),
            value("model.1", "192.168.1.30:11434 a b"),
        ];
        assert_eq!(storage.take_events(), saved);
        storage.user_connected();
        assert_eq!(storage.take_events(), saved);
        storage.request(set("keyboard", ""), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        let mut storage = started(&mut shelf, 1);
        assert_eq!(storage.take_events(), saved[1..]);
    }

    #[test]
    fn early_changes_count_more_than_saved_ones() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        for name in ["a", "b", "c"] {
            storage.request(set(name, "old"), Duration::ZERO);
        }
        storage.work(&mut shelf, LATER);

        let mut storage = Storage::default();
        storage.request(set("a", "new"), Duration::ZERO);
        storage.request(set("b", ""), Duration::ZERO);
        storage.disk(plugged(1));
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.take_events(), [], "the manager says which stick");
        storage.files(Some(FILES));
        storage.work(&mut shelf, LATER);
        let expected = [value("a", "new"), value("c", "old"), DONE];
        assert_eq!(storage.take_events(), expected);
        let mut storage = started(&mut shelf, 1);
        assert_eq!(storage.take_events(), expected[..2]);
    }

    #[test]
    fn a_stick_can_come_back() {
        let mut shelf = Shelf([(1, new_stick()), (2, Stick::default())].into());
        let mut storage = started(&mut shelf, 1);
        storage.disk(BlockEvent::Gone { disk: 1 });
        storage.disk(plugged(2));
        storage.request(set("a", "1"), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.take_events(), []);
        assert_eq!(storage.deadline(), Some(PATIENCE));
        storage.work(&mut shelf, PATIENCE);
        assert_eq!(
            (storage.take_events(), storage.deadline()),
            ([FAILS].into(), None)
        );
        assert_eq!(shelf.0[&2].writes, 0);

        let stick = shelf.0.remove(&1).unwrap();
        shelf.0.insert(3, stick);
        storage.disk(plugged(3));
        storage.work(&mut shelf, PATIENCE);
        assert_eq!(storage.take_events(), [DONE]);
        assert_eq!(shelf.0[&3].writes, 1);
    }

    #[test]
    fn a_stick_that_cannot_be_written_is_reported_once() {
        let mut shelf = Shelf([(1, new_stick())].into());
        let mut storage = started(&mut shelf, 1);
        shelf.0.get_mut(&1).unwrap().writes_left = Some(0);
        for name in ["a", "b"] {
            storage.request(set(name, "1"), Duration::ZERO);
            storage.work(&mut shelf, LATER);
        }
        assert_eq!(
            (storage.take_events(), storage.deadline()),
            ([FAILS].into(), None)
        );

        let mut storage = Storage::default();
        storage.files(None);
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.take_events(), [], "nobody asked for it");
        storage.request(set("a", "1"), LATER);
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.take_events(), [FAILS]);
    }

    #[test]
    fn the_hardware_report_is_saved() {
        let report = |number: u32| format!("{REPORT_HEADER}device {number}\n");
        let mut stick = new_stick();
        add_file(&mut stick);
        let other = stick.clone();
        let mut shelf = Shelf([(1, stick), (2, new_stick()), (3, other)].into());
        let mut storage = Storage::default();
        storage.files(Some(FILES));
        storage.report(report(1));
        storage.work(&mut shelf, Duration::ZERO);
        storage.disk(plugged(1));
        for _ in 0..3 {
            storage.work(&mut shelf, Duration::ZERO);
        }
        assert_eq!(report_on(&shelf.0[&1]), fill_report(&report(1)).unwrap());
        assert_eq!((shelf.0[&1].writes, storage.deadline()), (1, None));
        assert_eq!(storage.take_events(), [], "nobody asked for it");

        for disk in [2, 3] {
            storage.disks_lost();
            storage.disk(plugged(disk));
            storage.work(&mut shelf, Duration::ZERO);
        }
        assert_eq!(shelf.0[&2].writes, 0, "from an older version");
        assert_eq!(report_on(&shelf.0[&3]), fill_report(&report(1)).unwrap());

        for number in 0..2 * MAX_REPORTS {
            storage.report(report(number));
            storage.work(&mut shelf, Duration::ZERO);
        }
        assert_eq!(shelf.0[&3].writes, MAX_REPORTS as usize - 1);
        storage.request(set("a", "1"), Duration::ZERO);
        storage.work(&mut shelf, LATER);
        assert_eq!(storage.take_events(), [DONE], "settings still work");
    }

    #[test]
    fn nonsense_is_refused() {
        let mut storage = Storage::default();
        let long = "a".repeat(MAX_SETTING_VALUE + 1);
        for (name, value) in [
            ("", "1"),
            ("A", "1"),
            ("a b", "1"),
            ("a\nb", "1"),
            ("a", "1\nb 2"),
            ("a", &long),
            (&long[..MAX_SETTING_NAME + 1], "1"),
        ] {
            storage.request(set(name, value), Duration::ZERO);
        }
        assert_eq!((storage.settings.len(), storage.deadline()), (0, None));
        for number in 0..1000 {
            let name = alloc::format!("{number:032}");
            let value = &long[1..];
            storage.request(set(&name, value), Duration::ZERO);
        }
        let content = write(&storage.settings);
        assert!(storage.settings.len() == MAX_SETTINGS && content.len() <= MAX_CONTENT);
        assert_eq!(read(&content), storage.settings);

        assert_eq!(read(b"\xFF\xFE"), BTreeMap::new());
        let read = read(b"a\nB 1\n 2\nc \nd 4\n");
        assert_eq!(read, [("d".into(), "4".into())].into());
    }
}
