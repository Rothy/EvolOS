//! Keeps two files for the cell `devices`: the list of paired devices, and who
//! runs Automation. What they say is not looked at here, and nobody else gets it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{DeviceListEvent, MAX_TEXT, Saving};
use evolos_saved::{AUTOMATE, DEVICES, Id, Layout};

use crate::{Attempt, Watched, fat::Disk, file::SavedFile};

/// The list goes first in everything. The unit is in it, and without that,
/// nobody knows whether the other file still counts.
pub struct DeviceFiles {
    list: Kept,
    automation: Kept,
}

impl Default for DeviceFiles {
    fn default() -> Self {
        DeviceFiles {
            list: Kept::new(DEVICES, &OF_LIST),
            automation: Kept::new(AUTOMATE, &OF_AUTOMATION),
        }
    }
}

impl DeviceFiles {
    pub fn user_connected(&mut self) {
        self.list.user_connected();
        self.automation.user_connected();
    }

    pub fn stick_opened(&mut self) {
        self.list.stick_opened();
        self.automation.stick_opened();
    }

    pub fn stick_gone(&mut self) {
        self.list.stick_gone();
        self.automation.stick_gone();
    }

    /// The stick did not come in time. It can still come later.
    pub fn no_stick(&mut self) {
        self.list.no_stick();
        self.automation.no_stick();
    }

    pub fn due(&self) -> Option<Duration> {
        let automation = self.automation.due().filter(|_| self.list.was_read());
        self.list.due().into_iter().chain(automation).min()
    }

    /// The next message, so that a long content never has to wait in a channel.
    pub fn next_event(&mut self) -> Option<DeviceListEvent> {
        let list = self.list.next_news().map(|news| match news {
            News::Content { data, last } => DeviceListEvent::Content { data, last },
            News::Saving(saving) => DeviceListEvent::Saving(saving),
        });
        list.or_else(|| {
            self.automation.next_news().map(|news| match news {
                News::Content { data, last } => DeviceListEvent::Automation { data, last },
                News::Saving(saving) => DeviceListEvent::SavingAutomation(saving),
            })
        })
    }

    /// Takes a part of a new list.
    pub fn save_list(&mut self, data: Vec<u8>, last: bool) {
        self.list.save(data, last);
    }

    /// Takes a part of what the other file gets.
    pub fn save_automation(&mut self, data: Vec<u8>, last: bool) {
        self.automation.save(data, last);
    }

    /// Returns lines for the log.
    pub fn work(
        &mut self,
        disk: impl Disk,
        start: u64,
        id: &Id,
        now: Duration,
    ) -> Vec<&'static str> {
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let list = self.list.work(&mut disk, start, id, now);
        let automation = if self.list.was_read() {
            self.automation.work(&mut disk, start, id, now)
        } else {
            // Nobody could use it without the list.
            if self.list.due().is_none() {
                self.automation.no_stick();
            }
            None
        };
        list.into_iter().chain(automation).collect()
    }
}

/// For the log.
struct Lines {
    was_read: &'static str,
    was_saved: &'static str,
    is_missing: &'static str,
    cannot_be_read: &'static str,
    is_not_taken: &'static str,
}

const OF_LIST: Lines = Lines {
    was_read: "read the list of devices",
    was_saved: "saved the list of devices",
    is_missing: "the stick has no file for devices",
    cannot_be_read: "the list of devices cannot be read",
    is_not_taken: "the stick does not take the list of devices",
};
const OF_AUTOMATION: Lines = Lines {
    was_read: "read the state of automation",
    was_saved: "saved the state of automation",
    is_missing: "the stick has no file for automation",
    cannot_be_read: "the state of automation cannot be read",
    is_not_taken: "the stick does not take the state of automation",
};

/// What the user of this service hears about one file.
enum News {
    Content { data: Vec<u8>, last: bool },
    Saving(Saving),
}

/// One of the files.
struct Kept {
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
    is_missing: bool,
    saving: Option<Saving>,
}

impl Kept {
    fn new(layout: Layout, lines: &'static Lines) -> Self {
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

    fn was_read(&self) -> bool {
        self.content.is_some()
    }

    fn user_connected(&mut self) {
        self.parts.clear();
        self.told = self.content.is_some().then_some(0);
        self.saving = self.is_missing.then_some(Saving::Fails);
    }

    fn stick_opened(&mut self) {
        self.file = None;
        self.attempt = Some(Attempt::default());
    }

    fn stick_gone(&mut self) {
        self.file = None;
        self.attempt = None;
    }

    fn no_stick(&mut self) {
        if self.content.is_none() && !self.is_missing {
            self.fails();
        }
    }

    fn fails(&mut self) {
        self.is_missing = true;
        self.saving = Some(Saving::Fails);
    }

    fn due(&self) -> Option<Duration> {
        self.attempt.map(|attempt| attempt.due)
    }

    fn next_news(&mut self) -> Option<News> {
        if let (Some(start), Some(content)) = (self.told, &self.content) {
            let end = content.len().min(start + MAX_TEXT);
            let last = end == content.len();
            self.told = (!last).then_some(end);
            let data = content[start..end].into();
            return Some(News::Content { data, last });
        }
        self.saving.take().map(News::Saving)
    }

    fn save(&mut self, data: Vec<u8>, last: bool) {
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
                self.attempt = Some(Attempt::default());
            }
        }
    }

    /// Returns a line for the log.
    fn work(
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
                self.attempt = attempt.next(now);
                if self.attempt.is_none() {
                    self.fails();
                }
                return Some(lines.cannot_be_read);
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
            self.attempt = attempt.next(now);
            if self.attempt.is_none() {
                self.saving = Some(Saving::Fails);
            }
            return Some(lines.is_not_taken);
        }
        self.saving = Some(Saving::Done);
        Some(lines.was_saved)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        fat::tests::{START, Stick, stick},
        file::{self, tests::ID},
    };
    use alloc::vec;
    use evolos_saved::Record;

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

    /// As the boot part creates one.
    fn new_file(stick: &mut Stick, name: &[u8; 11], cluster: u32, layout: Layout) {
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        let mut data = record.write(layout.most).unwrap();
        data.resize(layout.bytes(), 0);
        stick.add_file(name, cluster, &data);
    }

    /// From before Automation had a file.
    fn old_stick() -> Stick {
        let mut stick = file::tests::new_stick();
        new_file(&mut stick, b"DEVICES DAT", 1000, DEVICES);
        stick
    }

    pub fn new_stick() -> Stick {
        let mut stick = old_stick();
        new_file(&mut stick, b"AUTOMATEDAT", 10_000, AUTOMATE);
        stick
    }

    /// The parts in which a cell sends it, and whether each is the last one.
    fn parts(content: &[u8]) -> Vec<(Vec<u8>, bool)> {
        let count = content.len().div_ceil(MAX_TEXT).max(1);
        let part = |index| content.chunks(MAX_TEXT).nth(index).unwrap_or_default();
        (0..count)
            .map(|index| (part(index).into(), index + 1 == count))
            .collect()
    }

    fn save(files: &mut DeviceFiles, content: &[u8]) {
        for (data, last) in parts(content) {
            files.save_list(data, last);
        }
    }

    fn save_automation(files: &mut DeviceFiles, content: &[u8]) {
        for (data, last) in parts(content) {
            files.save_automation(data, last);
        }
    }

    /// What the cell `devices` gets, with each content in one piece.
    #[derive(Debug, PartialEq, Eq)]
    enum Heard {
        List(Vec<u8>),
        Automation(Vec<u8>),
        Saving(Saving),
        SavingAutomation(Saving),
    }

    fn all_heard(files: &mut DeviceFiles) -> Vec<Heard> {
        let (mut all, mut whole) = (Vec::new(), Vec::new());
        while let Some(event) = files.next_event() {
            all.push(match event {
                DeviceListEvent::Content { data, last } => {
                    whole.extend(data);
                    if !last {
                        continue;
                    }
                    Heard::List(core::mem::take(&mut whole))
                }
                DeviceListEvent::Automation { data, last } => {
                    whole.extend(data);
                    if !last {
                        continue;
                    }
                    Heard::Automation(core::mem::take(&mut whole))
                }
                DeviceListEvent::Saving(state) => Heard::Saving(state),
                DeviceListEvent::SavingAutomation(state) => Heard::SavingAutomation(state),
                DeviceListEvent::Firmware { .. } => panic!("nobody asked for it"),
            });
        }
        all
    }

    /// Only about the list.
    fn heard(files: &mut DeviceFiles) -> (Option<Vec<u8>>, Vec<Saving>) {
        let (mut list, mut saving) = (None, Vec::new());
        for one in all_heard(files) {
            match one {
                Heard::List(content) => list = Some(content),
                Heard::Saving(state) => saving.push(state),
                Heard::Automation(_) | Heard::SavingAutomation(_) => {}
            }
        }
        (list, saving)
    }

    fn work(list: &mut DeviceFiles, stick: &mut Stick) {
        list.work(stick, START, &ID, NOW);
    }

    fn opened(stick: &mut Stick) -> DeviceFiles {
        let mut list = DeviceFiles::default();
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
        let mut list = DeviceFiles::default();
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

    #[test]
    fn both_files_survive_a_restart_and_the_list_comes_first() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        let nothing = [Heard::List(vec![]), Heard::Automation(vec![])];
        assert_eq!(all_heard(&mut files), nothing);
        assert_eq!((files.due(), stick.writes), (None, 0));
        for length in [1, MAX_TEXT, AUTOMATE.most] {
            let content = vec![length as u8; length];
            save_automation(&mut files, &content);
            assert_eq!(
                files.work(&mut stick, START, &ID, NOW),
                [OF_AUTOMATION.was_saved]
            );
            assert_eq!(
                all_heard(&mut files),
                [Heard::SavingAutomation(Saving::Done)]
            );
            let expected = [Heard::List(vec![]), Heard::Automation(content)];
            assert!(all_heard(&mut opened(&mut stick)) == expected, "{length}");
        }
        save(&mut files, b"devices");
        save_automation(&mut files, b"on");
        work(&mut files, &mut stick);
        let done = [
            Heard::Saving(Saving::Done),
            Heard::SavingAutomation(Saving::Done),
        ];
        assert_eq!(all_heard(&mut files), done);
        save_automation(&mut files, &vec![0; AUTOMATE.most + 1]);
        let fails = [Heard::SavingAutomation(Saving::Fails)];
        assert_eq!(all_heard(&mut files), fails);
        // The next cell gets both again.
        files.user_connected();
        let both = [
            Heard::List(b"devices".into()),
            Heard::Automation(b"on".into()),
        ];
        assert_eq!(all_heard(&mut files), both);
        assert_eq!(all_heard(&mut opened(&mut stick)), both);
    }

    #[test]
    fn a_power_cut_harms_neither_file() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, &[1; 3000]);
        save_automation(&mut files, &[11; 3000]);
        work(&mut files, &mut stick);
        let before = stick.writes;
        let mut changed = stick.clone();
        let change = |stick: &mut Stick| {
            let mut files = opened(stick);
            save(&mut files, &[2; 3000]);
            save_automation(&mut files, &[12; 3000]);
            work(&mut files, stick);
        };
        change(&mut changed);
        let writes = changed.writes - before;
        assert!(writes >= 12);
        let mut found = Vec::new();
        for (cut, seed) in (0..writes + 2).flat_map(|cut| [(cut, 1), (cut, 7)]) {
            let mut stick = stick.clone();
            stick.writes_left = Some(cut);
            change(&mut stick);
            stick.restart(seed);
            stick.writes_left = None;
            let mut files = opened(&mut stick);
            let [Heard::List(list), Heard::Automation(automation)] = &all_heard(&mut files)[..]
            else {
                panic!("a file is lost: {cut}");
            };
            assert!([1, 2].iter().any(|byte| *list == [*byte; 3000]), "{cut}");
            assert!(
                [11, 12].iter().any(|byte| *automation == [*byte; 3000]),
                "{cut}"
            );
            found.push((list[0], automation[0]));
            // The half that was cut off takes the next one.
            save_automation(&mut files, &[13; 3000]);
            work(&mut files, &mut stick);
            let expected = [Heard::List(list.clone()), Heard::Automation(vec![13; 3000])];
            assert!(all_heard(&mut opened(&mut stick)) == expected, "{cut}");
        }
        found.sort_unstable();
        found.dedup();
        // The list is always the first one to be there.
        assert_eq!(found, [(1, 11), (2, 11), (2, 12)]);
    }

    #[test]
    fn a_stick_from_before_takes_the_list_as_ever() {
        let mut stick = old_stick();
        let mut files = opened(&mut stick);
        let without = [Heard::List(vec![]), Heard::SavingAutomation(Saving::Fails)];
        assert_eq!(all_heard(&mut files), without);
        save_automation(&mut files, b"on");
        work(&mut files, &mut stick);
        assert_eq!(all_heard(&mut files), without[1..]);
        assert_eq!((files.due(), stick.writes), (None, 0));
        save(&mut files, b"devices");
        work(&mut files, &mut stick);
        assert_eq!(all_heard(&mut files), [Heard::Saving(Saving::Done)]);
        files.user_connected();
        assert_eq!(all_heard(&mut files)[1..], without[1..]);
    }

    #[test]
    fn a_damaged_half_gives_way_to_the_other_one() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        for content in [b"old", b"new"] {
            save_automation(&mut files, content);
            work(&mut files, &mut stick);
        }
        let halves = |stick: &Stick, content: &[u8]| {
            let is_it = |data: &Vec<u8>| {
                data.starts_with(b"EvolOS saved") && data[48..].starts_with(content)
            };
            let found = stick.blocks.iter().filter(|(_, data)| is_it(data));
            found.map(|(block, _)| *block).collect::<Vec<_>>()
        };
        for (damaged, left) in [(&b"new"[..], &b"old"[..]), (b"old", b"")] {
            let [block] = halves(&stick, damaged)[..] else {
                panic!("it is there once");
            };
            stick.blocks.get_mut(&block).unwrap()[48] ^= 1;
            let writes = stick.writes;
            let mut files = opened(&mut stick);
            let last = if left.is_empty() {
                Heard::SavingAutomation(Saving::Fails)
            } else {
                Heard::Automation(left.into())
            };
            let is_lost = left.is_empty();
            assert_eq!(all_heard(&mut files), [Heard::List(vec![]), last]);
            if is_lost {
                save_automation(&mut files, b"nothing is known");
                work(&mut files, &mut stick);
            }
            assert_eq!(stick.writes, writes, "what is damaged stays");
        }
    }

    /// Without the unit, nobody can say who runs it.
    #[test]
    fn automation_waits_for_the_list() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, b"devices");
        save_automation(&mut files, b"on");
        work(&mut files, &mut stick);

        let mut files = DeviceFiles::default();
        files.user_connected();
        files.stick_opened();
        stick.fails_after = Some(0);
        assert_eq!(
            files.work(&mut stick, START, &ID, NOW),
            [OF_LIST.cannot_be_read]
        );
        stick.fails_after = None;
        assert_eq!(all_heard(&mut files), []);
        assert_eq!(files.due(), Some(crate::PAUSE), "not at once and again");
        let lines = files.work(&mut stick, START, &ID, crate::PAUSE);
        assert_eq!(lines, [OF_LIST.was_read, OF_AUTOMATION.was_read]);
        let both = [
            Heard::List(b"devices".into()),
            Heard::Automation(b"on".into()),
        ];
        assert_eq!(all_heard(&mut files), both);

        // A stick that has no list at all, and then the right one.
        let mut other = stick.clone();
        other.add_file(b"DEVICES DAT", 1000, &[0; 512]);
        let mut files = opened(&mut other);
        let fails = [
            Heard::Saving(Saving::Fails),
            Heard::SavingAutomation(Saving::Fails),
        ];
        assert_eq!((all_heard(&mut files), files.due()), (fails.into(), None));
        files.stick_gone();
        files.stick_opened();
        work(&mut files, &mut stick);
        assert_eq!(all_heard(&mut files), both);
        save_automation(&mut files, b"off");
        work(&mut files, &mut stick);
        assert_eq!(
            all_heard(&mut files),
            [Heard::SavingAutomation(Saving::Done)]
        );
    }

    #[test]
    fn what_failed_before_the_stick_came_is_over() {
        let mut stick = new_stick();
        let mut files = DeviceFiles::default();
        files.user_connected();
        // Nobody reads that before the stick comes.
        files.no_stick();
        files.stick_opened();
        work(&mut files, &mut stick);
        let both = [Heard::List(vec![]), Heard::Automation(vec![])];
        assert_eq!(all_heard(&mut files), both);
    }
}
