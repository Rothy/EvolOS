//! Keeps three files for the cell `devices`: the list of paired devices, who runs
//! Automation, and what this computer keeps about its unit for itself. What they
//! say is not looked at here, and nobody else gets it.

use alloc::vec::Vec;
use core::time::Duration;
use evolos_protocol::{DeviceListEvent, MAX_TEXT, Saving};
use evolos_saved::{AUTOMATE, DEVICES, Id, Layout, UNIT};

use crate::{Attempt, Watched, fat::Disk, file::SavedFile};

/// The list goes first in everything. The unit is in it, and without that,
/// nobody knows whether the others still count.
pub struct DeviceFiles {
    list: Kept,
    automation: Kept,
    unit: Kept,
}

impl Default for DeviceFiles {
    fn default() -> Self {
        DeviceFiles {
            list: Kept::new(DEVICES, &OF_LIST),
            automation: Kept::new(AUTOMATE, &OF_AUTOMATION),
            unit: Kept::new(UNIT, &OF_UNIT),
        }
    }
}

impl DeviceFiles {
    fn all(&mut self) -> [&mut Kept; 3] {
        [&mut self.list, &mut self.automation, &mut self.unit]
    }

    pub fn user_connected(&mut self) {
        self.all().into_iter().for_each(Kept::user_connected);
    }

    pub fn stick_opened(&mut self) {
        self.all().into_iter().for_each(Kept::stick_opened);
    }

    pub fn stick_gone(&mut self) {
        self.all().into_iter().for_each(Kept::stick_gone);
    }

    /// The stick did not come in time. It can still come later.
    pub fn no_stick(&mut self) {
        self.all().into_iter().for_each(Kept::no_stick);
    }

    pub fn due(&self) -> Option<Duration> {
        let others = [self.automation.due(), self.unit.due()].into_iter();
        let others = others.flatten().filter(|_| self.list.was_read());
        self.list.due().into_iter().chain(others).min()
    }

    /// The next message, so that a long content never has to wait in a channel.
    pub fn next_event(&mut self) -> Option<DeviceListEvent> {
        use DeviceListEvent as Event;
        let list = self.list.next_news().and_then(|news| match news {
            News::Content { data, last } => Some(Event::Content { data, last }),
            News::Saving(saving) => Some(Event::Saving(saving)),
            // Nobody asks for it.
            News::Confirmed(_) => None,
        });
        let automation = || {
            self.automation.next_news().map(|news| match news {
                News::Content { data, last } => Event::Automation { data, last },
                News::Saving(saving) => Event::SavingAutomation(saving),
                News::Confirmed(number) => Event::AutomationConfirmed(number),
            })
        };
        list.or_else(automation).or_else(|| {
            self.unit.next_news().and_then(|news| match news {
                News::Content { data, last } => Some(Event::Unit { data, last }),
                News::Saving(saving) => Some(Event::SavingUnit(saving)),
                // Nobody asks for it.
                News::Confirmed(_) => None,
            })
        })
    }

    /// Takes a part of a new list.
    pub fn save_list(&mut self, data: Vec<u8>, last: bool) {
        self.list.save(data, last);
    }

    /// Takes a part of what the file of Automation gets.
    pub fn save_automation(&mut self, data: Vec<u8>, last: bool) {
        self.automation.save(data, last);
    }

    /// Somebody wants to know when the stick has what came last.
    pub fn confirm_automation(&mut self, number: u32) {
        self.automation.confirm(number);
    }

    /// Takes a part of what the file of the unit gets.
    pub fn save_unit(&mut self, data: Vec<u8>, last: bool) {
        self.unit.save(data, last);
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
        let mut lines = Vec::from_iter(self.list.work(&mut disk, start, id, now));
        for file in [&mut self.automation, &mut self.unit] {
            if self.list.was_read() {
                lines.extend(file.work(&mut disk, start, id, now));
            } else if self.list.is_missing {
                // Nobody could use it without the list.
                file.no_stick();
            }
        }
        lines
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
const OF_UNIT: Lines = Lines {
    was_read: "read what is kept about the unit",
    was_saved: "saved what is kept about the unit",
    is_missing: "the stick has no file for the unit",
    cannot_be_read: "what is kept about the unit cannot be read",
    is_not_taken: "the stick does not take what is kept about the unit",
};

/// What the user of this service hears about one file.
enum News {
    Content {
        data: Vec<u8>,
        last: bool,
    },
    Saving(Saving),
    /// The stick has what came before the question with this number.
    Confirmed(u32),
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
    /// What the user of this service sent last does not count, so nothing says that the
    /// stick has it.
    was_dropped: bool,
    /// A question that waits until the stick has it.
    asked: Option<u32>,
    confirmed: Option<u32>,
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
            was_dropped: false,
            asked: None,
            confirmed: None,
        }
    }

    fn was_read(&self) -> bool {
        self.content.is_some()
    }

    fn user_connected(&mut self) {
        self.parts.clear();
        self.told = self.content.is_some().then_some(0);
        self.saving = self.is_failing().then_some(Saving::Fails);
        (self.was_dropped, self.asked, self.confirmed) = (false, None, None);
    }

    fn confirm(&mut self, number: u32) {
        if !self.was_dropped {
            self.asked = Some(number);
            self.look_at_question();
        }
    }

    /// Only a copy that was read back from the stick answers it.
    fn look_at_question(&mut self) {
        if let (Some(file), Some(content)) = (&self.file, &self.content)
            && file.has(content)
        {
            self.confirmed = self.asked.take().or(self.confirmed);
        }
    }

    /// What is new now would not get to the stick, as far as anybody knows.
    fn is_failing(&self) -> bool {
        let is_gone = self.was_read() && self.file.is_none() && self.attempt.is_none();
        self.is_missing || is_gone || self.attempt.is_some_and(Attempt::is_slow)
    }

    fn stick_opened(&mut self) {
        self.file = None;
        self.attempt = Some(Attempt::default());
    }

    fn stick_gone(&mut self) {
        self.file = None;
        self.attempt = None;
        if self.was_read() {
            self.saving = Some(Saving::Fails);
        }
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
        let saving = self.saving.take().map(News::Saving);
        saving.or_else(|| self.confirmed.take().map(News::Confirmed))
    }

    fn save(&mut self, data: Vec<u8>, last: bool) {
        self.parts.extend(data);
        if self.parts.len() > self.layout.most {
            // Only a cell that has gone mad sends so much.
            self.parts.clear();
            (self.was_dropped, self.asked) = (true, None);
            self.saving = Some(Saving::Fails);
        } else if last {
            let content = core::mem::take(&mut self.parts);
            self.was_dropped = self.content.is_none();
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
        if !file.has(content) && file.save(disk, content.clone()).is_none() {
            if self.try_again(attempt, now) {
                self.saving = Some(Saving::Fails);
            }
            return (!attempt.is_slow()).then_some(lines.is_not_taken);
        }
        self.saving = Some(Saving::Done);
        self.look_at_question();
        Some(lines.was_saved)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        PAUSE, SLOW_PAUSE, TRIES,
        fat::tests::{START, Stick, stick},
        file::{self, tests::ID},
    };
    use alloc::vec;
    use evolos_saved::Record;

    const NOW: Duration = Duration::ZERO;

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

    /// From before a computer kept something about its unit for itself.
    fn stick_without_unit() -> Stick {
        let mut stick = old_stick();
        new_file(&mut stick, b"AUTOMATEDAT", 10_000, AUTOMATE);
        stick
    }

    pub fn new_stick() -> Stick {
        let mut stick = stick_without_unit();
        new_file(&mut stick, b"UNIT    DAT", 13_000, UNIT);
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

    fn save_unit(files: &mut DeviceFiles, content: &[u8]) {
        for (data, last) in parts(content) {
            files.save_unit(data, last);
        }
    }

    /// What the cell `devices` gets, with each content in one piece.
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Heard {
        List(Vec<u8>),
        Automation(Vec<u8>),
        Unit(Vec<u8>),
        Saving(Saving),
        SavingAutomation(Saving),
        Confirmed(u32),
        SavingUnit(Saving),
    }

    /// About the list and Automation. The file of the unit has tests of its own.
    fn all_heard(files: &mut DeviceFiles) -> Vec<Heard> {
        let mut all = every_file_heard(files);
        all.retain(|one| !matches!(one, Heard::Unit(_) | Heard::SavingUnit(_)));
        all
    }

    fn every_file_heard(files: &mut DeviceFiles) -> Vec<Heard> {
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
                DeviceListEvent::Unit { data, last } => {
                    whole.extend(data);
                    if !last {
                        continue;
                    }
                    Heard::Unit(core::mem::take(&mut whole))
                }
                DeviceListEvent::Saving(state) => Heard::Saving(state),
                DeviceListEvent::SavingAutomation(state) => Heard::SavingAutomation(state),
                DeviceListEvent::AutomationConfirmed(number) => Heard::Confirmed(number),
                DeviceListEvent::SavingUnit(state) => Heard::SavingUnit(state),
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
                Heard::Automation(_)
                | Heard::SavingAutomation(_)
                | Heard::Confirmed(_)
                | Heard::Unit(_)
                | Heard::SavingUnit(_) => {}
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
        let all = [&OF_LIST, &OF_AUTOMATION, &OF_UNIT].map(|of| of.was_read);
        assert_eq!(lines, all);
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

    const DONE: Heard = Heard::SavingAutomation(Saving::Done);
    const FAILS: Heard = Heard::SavingAutomation(Saving::Fails);

    #[test]
    fn it_is_confirmed_only_once_the_stick_has_it() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        all_heard(&mut files);
        files.confirm_automation(1);
        assert_eq!(all_heard(&mut files), [Heard::Confirmed(1)], "it is there");
        save_automation(&mut files, b"one");
        files.confirm_automation(2);
        save_automation(&mut files, b"two");
        files.confirm_automation(3);
        assert_eq!(all_heard(&mut files), []);
        work(&mut files, &mut stick);
        assert_eq!(all_heard(&mut files), [DONE, Heard::Confirmed(3)]);
        assert_eq!(all_heard(&mut files), []);

        // The stick fails, and a try later it works.
        stick.writes_left = Some(0);
        save_automation(&mut files, b"three");
        files.confirm_automation(4);
        let mut now = NOW;
        work_until(&mut files, &mut stick, &mut now, NOW + TRIES * PAUSE);
        assert_eq!(all_heard(&mut files), [FAILS]);
        stick.writes_left = None;
        let end = now + 2 * SLOW_PAUSE;
        work_until(&mut files, &mut stick, &mut now, end);
        assert_eq!(all_heard(&mut files), [DONE, Heard::Confirmed(4)]);
        let expected = Heard::Automation(b"three".into());
        assert_eq!(all_heard(&mut opened(&mut stick))[1], expected);

        // Another stick, which gets it too.
        files.stick_gone();
        files.confirm_automation(5);
        let both = [Heard::Saving(Saving::Fails), FAILS];
        assert_eq!(all_heard(&mut files), both);
        files.stick_opened();
        work(&mut files, &mut new_stick());
        let both = [Heard::Saving(Saving::Done), DONE, Heard::Confirmed(5)];
        assert_eq!(all_heard(&mut files), both);
    }

    /// All of a new one is on the stick, but the check fails. The next start would find it.
    #[test]
    fn what_was_before_a_write_that_failed_is_not_there_any_more() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save_automation(&mut files, b"one");
        work(&mut files, &mut stick);
        all_heard(&mut files);
        stick.fails_after = Some(0);
        save_automation(&mut files, b"two");
        work(&mut files, &mut stick);
        let on_stick = |stick: &mut Stick| all_heard(&mut opened(stick)).remove(1);
        let mut later = stick.clone();
        later.fails_after = None;
        assert_eq!(on_stick(&mut later), Heard::Automation(b"two".into()));
        save_automation(&mut files, b"one");
        files.confirm_automation(1);
        assert_eq!(all_heard(&mut files), []);
        stick.fails_after = None;
        work(&mut files, &mut stick);
        assert_eq!(all_heard(&mut files), [DONE, Heard::Confirmed(1)]);
        assert_eq!(on_stick(&mut stick), Heard::Automation(b"one".into()));
        // Now it is known again.
        let before = stick.writes;
        save_automation(&mut files, b"one");
        work(&mut files, &mut stick);
        assert_eq!(stick.writes, before);
    }

    #[test]
    fn what_was_dropped_is_never_confirmed() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save_automation(&mut files, &vec![0; AUTOMATE.most + 1]);
        files.confirm_automation(1);
        work(&mut files, &mut stick);
        assert!(!all_heard(&mut files).contains(&Heard::Confirmed(1)));
        save_automation(&mut files, b"next");
        files.confirm_automation(2);
        // The next cell asks for itself.
        files.user_connected();
        work(&mut files, &mut stick);
        let all = all_heard(&mut files);
        assert!(all.contains(&DONE) && !all.contains(&Heard::Confirmed(2)));

        let mut files = opened(&mut old_stick());
        save_automation(&mut files, b"no place for it");
        files.confirm_automation(3);
        work(&mut files, &mut old_stick());
        assert_eq!(all_heard(&mut files), [Heard::List(vec![]), FAILS]);
        // Nobody has read what is there.
        files.stick_opened();
        work(&mut files, &mut stick);
        let next = Heard::Automation(b"next".into());
        assert_eq!(all_heard(&mut files), [Heard::Saving(Saving::Done), next]);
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

    /// Works whenever something is due, until this moment. Returns the lines.
    fn work_until(
        files: &mut DeviceFiles,
        stick: &mut Stick,
        now: &mut Duration,
        end: Duration,
    ) -> Vec<&'static str> {
        let mut lines = Vec::new();
        while let Some(due) = files.due().filter(|due| *due <= end) {
            assert!(due > *now || lines.is_empty(), "it never sleeps");
            *now = due.max(*now);
            lines.extend(files.work(&mut *stick, START, &ID, *now));
        }
        *now = end;
        lines
    }

    #[test]
    fn a_stick_that_takes_nothing_for_a_while_gets_the_newest_later() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, b"devices");
        save_automation(&mut files, b"old");
        work(&mut files, &mut stick);
        all_heard(&mut files);

        stick.writes_left = Some(0);
        let mut now = NOW;
        save_automation(&mut files, b"new");
        let lines = work_until(&mut files, &mut stick, &mut now, 10 * PAUSE);
        assert_eq!(lines, [OF_AUTOMATION.is_not_taken; TRIES as usize]);
        let fails = [Heard::SavingAutomation(Saving::Fails)];
        assert_eq!(all_heard(&mut files), fails);
        // It goes on slowly, and says nothing new about that.
        for _ in 0..100 {
            let before = now;
            let end = now + SLOW_PAUSE;
            assert!(files.due().is_some_and(|due| due > before && due <= end));
            let lines = work_until(&mut files, &mut stick, &mut now, end);
            assert_eq!((lines, all_heard(&mut files)), (vec![], vec![]));
        }
        // One more change makes the stick no better.
        save_automation(&mut files, b"newest");
        let end = now + PAUSE;
        let lines = work_until(&mut files, &mut stick, &mut now, end);
        assert_eq!((lines, all_heard(&mut files)), (vec![], vec![]));
        // A new cell must not take it for saved.
        files.user_connected();
        let known = [
            Heard::List(b"devices".into()),
            Heard::Automation(b"newest".into()),
            Heard::SavingAutomation(Saving::Fails),
        ];
        assert_eq!(all_heard(&mut files), known);

        stick.writes_left = None;
        let end = now + SLOW_PAUSE;
        let lines = work_until(&mut files, &mut stick, &mut now, end);
        assert_eq!(lines, [OF_AUTOMATION.was_saved]);
        let done = [Heard::SavingAutomation(Saving::Done)];
        assert_eq!((all_heard(&mut files), files.due()), (done.into(), None));
        assert_eq!(all_heard(&mut opened(&mut stick)), known[..2]);
        files.user_connected();
        assert_eq!(all_heard(&mut files), known[..2]);
    }

    /// Changes that come faster than the tries end must not hide it.
    #[test]
    fn many_changes_do_not_hide_that_the_stick_takes_nothing() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        all_heard(&mut files);
        stick.writes_left = Some(0);
        for second in 0..TRIES {
            assert_eq!(all_heard(&mut files), []);
            save_automation(&mut files, &[second as u8]);
            files.work(&mut stick, START, &ID, second * PAUSE);
        }
        let fails = [Heard::SavingAutomation(Saving::Fails)];
        assert_eq!(all_heard(&mut files), fails);
    }

    #[test]
    fn a_stick_that_cannot_be_read_for_a_while_is_read_later() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, b"devices");
        save_automation(&mut files, b"on");
        work(&mut files, &mut stick);
        let both = [
            Heard::List(b"devices".into()),
            Heard::Automation(b"on".into()),
        ];
        let fails = [
            Heard::Saving(Saving::Fails),
            Heard::SavingAutomation(Saving::Fails),
        ];

        // One that was never read here.
        let mut files = DeviceFiles::default();
        files.user_connected();
        files.stick_opened();
        let mut lines = Vec::new();
        for _ in 0..TRIES + 3 {
            stick.fails_after = Some(0);
            let due = files.due().unwrap();
            lines.extend(files.work(&mut stick, START, &ID, due));
        }
        assert_eq!(lines, [OF_LIST.cannot_be_read; TRIES as usize]);
        assert_eq!(all_heard(&mut files), fails);
        stick.fails_after = None;
        let due = files.due().unwrap();
        files.work(&mut stick, START, &ID, due);
        assert_eq!((all_heard(&mut files), files.due()), (both.into(), None));

        // One that was plugged in again. It keeps what is newer here.
        files.stick_gone();
        assert_eq!(all_heard(&mut files), fails);
        files.stick_opened();
        for _ in 0..TRIES + 3 {
            // All files begin to read at the same moment.
            for file in files.all() {
                stick.fails_after = Some(0);
                let due = file.due().unwrap();
                let mut disk = Watched {
                    disk: &mut stick,
                    has_failed: false,
                };
                file.work(&mut disk, START, &ID, due);
            }
        }
        assert_eq!(all_heard(&mut files), fails);
        save_automation(&mut files, b"off");
        assert_eq!(all_heard(&mut files), fails[1..]);
        stick.fails_after = None;
        let due = files.due().unwrap() + SLOW_PAUSE;
        files.work(&mut stick, START, &ID, due);
        let done = [
            Heard::Saving(Saving::Done),
            Heard::SavingAutomation(Saving::Done),
        ];
        assert_eq!((all_heard(&mut files), files.due()), (done.into(), None));
        let expected = Heard::Automation(b"off".into());
        assert_eq!(all_heard(&mut opened(&mut stick))[1], expected);
    }

    #[test]
    fn a_stick_that_is_pulled_out_cannot_save() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        let content = [Heard::List(vec![]), Heard::Automation(vec![])];
        assert_eq!(all_heard(&mut files), content);
        files.stick_gone();
        let fails = [
            Heard::Saving(Saving::Fails),
            Heard::SavingAutomation(Saving::Fails),
        ];
        assert_eq!(all_heard(&mut files), fails);
        assert_eq!(files.due(), None);
        // A new cell hears it too, after what it has to know.
        files.user_connected();
        let known = [
            Heard::List(vec![]),
            Heard::Saving(Saving::Fails),
            Heard::Automation(vec![]),
            Heard::SavingAutomation(Saving::Fails),
        ];
        assert_eq!(all_heard(&mut files), known);
        files.stick_opened();
        work(&mut files, &mut stick);
        let done = [
            Heard::Saving(Saving::Done),
            Heard::SavingAutomation(Saving::Done),
        ];
        assert_eq!(all_heard(&mut files), done);
        assert_eq!(stick.writes, 0, "nothing is different");
        files.user_connected();
        assert_eq!(all_heard(&mut files), content);
    }

    #[test]
    fn the_file_of_the_unit_survives_a_restart_and_comes_last() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        let with_unit = |content: &[u8]| {
            let unit = Heard::Unit(content.into());
            [Heard::List(vec![]), Heard::Automation(vec![]), unit]
        };
        assert_eq!(every_file_heard(&mut files), with_unit(b""));
        for length in [1, MAX_TEXT, UNIT.most] {
            let content: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
            save_unit(&mut files, &content);
            assert_eq!(files.work(&mut stick, START, &ID, NOW), [OF_UNIT.was_saved]);
            let done = [Heard::SavingUnit(Saving::Done)];
            assert_eq!(every_file_heard(&mut files), done);
            let heard = every_file_heard(&mut opened(&mut stick));
            assert!(heard == with_unit(&content), "{length}");
            // The next cell gets it again.
            files.user_connected();
            assert!(every_file_heard(&mut files) == with_unit(&content));
        }
        save_unit(&mut files, &vec![0; UNIT.most + 1]);
        let fails = [Heard::SavingUnit(Saving::Fails)];
        assert_eq!(every_file_heard(&mut files), fails);
    }

    #[test]
    fn a_power_cut_leaves_the_old_or_the_new_file_of_the_unit() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, &[1; 3000]);
        save_automation(&mut files, &[11; 3000]);
        save_unit(&mut files, &[21; 3000]);
        work(&mut files, &mut stick);
        let before = every_file_heard(&mut opened(&mut stick));
        let change = |stick: &mut Stick, byte: u8| {
            let mut files = opened(stick);
            save_unit(&mut files, &[byte; 3000]);
            work(&mut files, stick);
        };
        let mut changed = stick.clone();
        change(&mut changed, 22);
        let writes = changed.writes - stick.writes;
        assert!(writes >= 6, "{writes}");
        let mut found = Vec::new();
        for (cut, seed) in (0..writes + 2).flat_map(|cut| [(cut, 1), (cut, 7)]) {
            let mut stick = stick.clone();
            stick.writes_left = Some(cut);
            change(&mut stick, 22);
            stick.restart(seed);
            stick.writes_left = None;
            let heard = every_file_heard(&mut opened(&mut stick));
            assert!(heard[..2] == before[..2], "another file changed: {cut}");
            let [_, _, Heard::Unit(unit)] = &heard[..] else {
                panic!("it is lost: {cut}");
            };
            assert!([21, 22].iter().any(|byte| *unit == [*byte; 3000]), "{cut}");
            found.push(unit[0]);
            // The half that was cut off takes the next one.
            change(&mut stick, 23);
            let heard = every_file_heard(&mut opened(&mut stick));
            assert!(heard[2] == Heard::Unit(vec![23; 3000]), "{cut}");
        }
        assert!(found.contains(&21) && found.contains(&22));
    }

    /// The boot part of an older EvolOS does not create it.
    #[test]
    fn without_a_file_for_the_unit_everything_else_goes_on() {
        let mut stick = stick_without_unit();
        let mut files = opened(&mut stick);
        let fails = Heard::SavingUnit(Saving::Fails);
        let expected = [
            Heard::List(vec![]),
            Heard::Automation(vec![]),
            fails.clone(),
        ];
        assert_eq!(every_file_heard(&mut files), expected);
        save_unit(&mut files, b"always");
        work(&mut files, &mut stick);
        assert_eq!(every_file_heard(&mut files), [fails]);
        assert_eq!((files.due(), stick.writes), (None, 0));
        save(&mut files, b"devices");
        save_automation(&mut files, b"on");
        work(&mut files, &mut stick);
        let done = [
            Heard::Saving(Saving::Done),
            Heard::SavingAutomation(Saving::Done),
        ];
        assert_eq!(every_file_heard(&mut files), done);
        files.user_connected();
        assert_eq!(every_file_heard(&mut files)[2..], expected[2..]);
    }

    /// The list says to which unit this computer belongs.
    #[test]
    fn the_file_of_the_unit_waits_for_the_list_and_not_for_automation() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        save(&mut files, b"devices");
        save_unit(&mut files, b"always");
        work(&mut files, &mut stick);

        let mut files = DeviceFiles::default();
        files.user_connected();
        files.stick_opened();
        stick.fails_after = Some(0);
        work(&mut files, &mut stick);
        assert_eq!(every_file_heard(&mut files), []);
        stick.fails_after = None;
        files.work(&mut stick, START, &ID, PAUSE);
        let all = [
            Heard::List(b"devices".into()),
            Heard::Automation(vec![]),
            Heard::Unit(b"always".into()),
        ];
        assert_eq!(every_file_heard(&mut files), all);

        // No list at all: whoever waits for an answer gets one.
        let mut other = stick.clone();
        other.add_file(b"DEVICES DAT", 1000, &[0; 512]);
        let mut files = opened(&mut other);
        let fails = [
            Heard::Saving(Saving::Fails),
            Heard::SavingAutomation(Saving::Fails),
            Heard::SavingUnit(Saving::Fails),
        ];
        assert_eq!(
            (every_file_heard(&mut files), files.due()),
            (fails.into(), None)
        );

        // Automation is damaged, and the rest is not.
        let mut other = stick.clone();
        other.add_file(b"AUTOMATEDAT", 10_000, &[0; 512]);
        let mut files = opened(&mut other);
        let expected = [
            Heard::List(b"devices".into()),
            Heard::SavingAutomation(Saving::Fails),
            Heard::Unit(b"always".into()),
        ];
        assert_eq!(every_file_heard(&mut files), expected);
    }

    #[test]
    fn the_file_of_the_unit_follows_the_stick() {
        let mut stick = new_stick();
        let mut files = opened(&mut stick);
        every_file_heard(&mut files);
        files.stick_gone();
        let fails = Heard::SavingUnit(Saving::Fails);
        assert_eq!(every_file_heard(&mut files).last(), Some(&fails));
        save_unit(&mut files, b"never");
        assert_eq!(every_file_heard(&mut files), [fails]);
        files.stick_opened();
        work(&mut files, &mut stick);
        let done = Heard::SavingUnit(Saving::Done);
        assert_eq!(every_file_heard(&mut files).last(), Some(&done));
        let heard = every_file_heard(&mut opened(&mut stick));
        assert_eq!(heard.last(), Some(&Heard::Unit(b"never".into())));
    }
}
