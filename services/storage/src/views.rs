//! Keeps the views of the user in a file with a place for each. What they
//! consist of is only known to the program that sends them.

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{MAX_TEXT, SavedFiles, Saving, ViewsEvent, ViewsRequest};
use evolos_saved::{BLOCK, FOLDER, MAX_VIEW, MAX_VIEWS, Record, VIEW, VIEWS, VIEWS_BYTES};

use crate::{
    Attempt, Watched,
    fat::{Disk, Place, find},
    file::Copies,
};

#[derive(Default)]
pub struct Views {
    /// Set while the file on this stick is worth another attempt.
    attempt: Option<Attempt>,
    file: Option<Place>,
    /// The place to read next. `None` if nobody waits for one.
    next: Option<usize>,
    found: usize,
    /// The parts of a view so far.
    coming: Vec<u8>,
    is_too_long: bool,
    /// Not on the stick yet, by their place.
    unsaved: BTreeMap<usize, Vec<u8>>,
    /// What the user of this service heard last.
    saving: Option<Saving>,
    events: Vec<ViewsEvent>,
    is_behind: bool,
}

impl Views {
    pub fn connected(&mut self) {
        *self = Views {
            attempt: Some(Attempt::default()),
            next: Some(0),
            unsaved: core::mem::take(&mut self.unsaved),
            ..Views::default()
        };
    }

    pub fn stick_is_new(&mut self) {
        self.attempt = Some(Attempt::default());
        self.file = None;
    }

    pub fn no_stick(&mut self) {
        if self.next.is_some() || !self.unsaved.is_empty() {
            self.tell(Saving::Fails);
        }
    }

    pub fn request(&mut self, request: ViewsRequest) {
        let ViewsRequest::Save { place, data, last } = request;
        self.is_too_long |= self.coming.len() + data.len() > MAX_VIEW;
        if !self.is_too_long {
            self.coming.extend(data);
        }
        if !last {
            return;
        }
        let data = core::mem::take(&mut self.coming);
        let is_whole = !core::mem::take(&mut self.is_too_long);
        if is_whole && usize::from(place) < MAX_VIEWS {
            self.unsaved.insert(place.into(), data);
            self.saving.take_if(|saving| *saving == Saving::Done);
        }
    }

    pub fn take_events(&mut self, can_send: bool) -> Vec<ViewsEvent> {
        self.is_behind = !can_send;
        if self.is_behind {
            return Vec::new();
        }
        core::mem::take(&mut self.events)
    }

    pub fn due(&self) -> Option<Duration> {
        let can_read = self.next.is_some() && !self.is_behind;
        let has_work = can_read || !self.unsaved.is_empty();
        self.attempt.filter(|_| has_work).map(|attempt| attempt.due)
    }

    /// Reads or writes one view. Returns a line for the log.
    pub fn work(&mut self, disk: impl Disk, files: SavedFiles, now: Duration) -> Option<String> {
        self.due().filter(|due| *due <= now)?;
        let attempt = self.attempt.take()?;
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        if self.file.is_none() {
            let place = find(&mut disk, files.start, &["EVOLOS", FOLDER], VIEWS);
            self.file = place.filter(|place| place.bytes as usize == VIEWS_BYTES);
        }
        let line = match self.file.take() {
            Some(file) => {
                let line = self.step(&mut disk, &file, files);
                self.file = Some(file);
                line
            }
            None if disk.has_failed => Err("the views cannot be read"),
            None => {
                self.tell(Saving::Fails);
                return Some("found no file for views".into());
            }
        };
        let line = match line {
            Ok(line) => {
                self.attempt = Some(Attempt::default());
                return line;
            }
            Err(line) => line,
        };
        self.attempt = attempt.next(now);
        if self.attempt.is_none() {
            self.tell(Saving::Fails);
        }
        Some(line.into())
    }

    fn step<D: Disk>(
        &mut self,
        disk: &mut Watched<D>,
        file: &Place,
        files: SavedFiles,
    ) -> Result<Option<String>, &'static str> {
        let unsaved = self.unsaved.first_key_value().map(|(index, _)| *index);
        let Some(index) = unsaved.or(self.next) else {
            return Ok(None);
        };
        // Views stay if the settings and with them the number of the stick are
        // made again.
        let newest = copies(index).newest(disk, file, |_| true);
        if disk.has_failed {
            return Err("the views cannot be read");
        }
        let Some(content) = self.unsaved.get(&index) else {
            return Ok(self.hand_on(index, newest.map(|(_, record)| record.content)));
        };
        let (half, counter) = newest.as_ref().map_or((0, 1), |(half, record)| {
            (1 - half, record.counter.saturating_add(1))
        });
        if newest.is_none_or(|(_, record)| record.content != *content) {
            let record = Record {
                id: files.id,
                counter,
                content: content.clone(),
            };
            let written = copies(index).write(disk, file, half, &record);
            written.ok_or("the stick does not take a view")?;
        }
        self.unsaved.remove(&index);
        if self.unsaved.is_empty() {
            self.tell(Saving::Done);
        }
        Ok(Some("saved a view".into()))
    }

    fn hand_on(&mut self, index: usize, content: Option<Vec<u8>>) -> Option<String> {
        let content = content.unwrap_or_default();
        self.found += usize::from(!content.is_empty());
        let count = content.len().div_ceil(MAX_TEXT);
        let parts = content.chunks(MAX_TEXT).enumerate();
        self.events
            .extend(parts.map(|(part, data)| ViewsEvent::Content {
                place: index as u8,
                data: data.into(),
                last: part + 1 == count,
            }));
        self.next = Some(index + 1).filter(|next| *next < MAX_VIEWS);
        if self.next.is_some() {
            return None;
        }
        self.events.push(ViewsEvent::AllSent);
        Some(format!("found {} views", self.found))
    }

    fn tell(&mut self, saving: Saving) {
        if self.saving.replace(saving) != Some(saving) {
            self.events.push(ViewsEvent::Saving(saving));
        }
    }
}

fn copies(index: usize) -> Copies {
    Copies {
        first: [0, MAX_VIEWS].map(|before| (before + index) * VIEW / BLOCK),
        most: MAX_VIEW,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PAUSE, TRIES,
        fat::tests::{START, Stick},
        file::tests::{ID, new_stick},
    };
    use alloc::vec;

    const FILES: SavedFiles = SavedFiles {
        id: ID,
        start: START,
        partition: None,
    };
    const ALL_SENT: ViewsEvent = ViewsEvent::AllSent;
    const DONE: ViewsEvent = ViewsEvent::Saving(Saving::Done);
    const FAILS: ViewsEvent = ViewsEvent::Saving(Saving::Fails);

    fn stick() -> Stick {
        let mut stick = new_stick();
        stick.add_file(b"VIEWS   DAT", 200, &vec![0; VIEWS_BYTES]);
        stick
    }

    fn connected() -> Views {
        let mut views = Views::default();
        views.connected();
        views
    }

    fn save(views: &mut Views, place: u8, content: &[u8]) {
        let count = content.len().div_ceil(MAX_TEXT);
        for (index, data) in content.chunks(MAX_TEXT).enumerate() {
            views.request(ViewsRequest::Save {
                place,
                data: data.into(),
                last: index + 1 == count,
            });
        }
    }

    /// Until nothing is left to do. Returns the views and the other events.
    fn work_on(views: &mut Views, stick: &mut Stick) -> (Vec<(u8, Vec<u8>)>, Vec<ViewsEvent>) {
        let (mut found, mut others, mut coming) = (vec![], vec![], vec![]);
        let mut now = Duration::ZERO;
        while let Some(due) = views.due() {
            now = now.max(due);
            views.work(&mut *stick, FILES, now);
            for event in views.take_events(true) {
                let ViewsEvent::Content { place, data, last } = event else {
                    others.push(event);
                    continue;
                };
                assert!(!data.is_empty() && data.len() <= MAX_TEXT);
                coming.extend(data);
                if last {
                    found.push((place, core::mem::take(&mut coming)));
                }
            }
        }
        assert!(coming.is_empty());
        (found, others)
    }

    #[test]
    fn views_are_there_after_a_restart() {
        let mut stick = stick();
        let mut views = connected();
        assert_eq!(work_on(&mut views, &mut stick), (vec![], vec![ALL_SENT]));
        let all = [
            (0, vec![1; 10]),
            (5, vec![2; 3000]),
            (31, vec![3; MAX_VIEW]),
        ];
        for (place, content) in &all {
            save(&mut views, *place, content);
        }
        assert_eq!(work_on(&mut views, &mut stick), (vec![], vec![DONE]));
        let found = work_on(&mut connected(), &mut stick);
        assert_eq!(found, (all.to_vec(), vec![ALL_SENT]));

        let writes = stick.writes;
        save(&mut views, 0, &[1; 10]);
        assert_eq!(work_on(&mut views, &mut stick), (vec![], vec![DONE]));
        assert_eq!(stick.writes, writes, "nothing is new");
        for content in [[4; 900], [5; 900], [6; 900]] {
            save(&mut views, 5, &content);
            work_on(&mut views, &mut stick);
            let (found, _) = work_on(&mut connected(), &mut stick);
            assert_eq!(found[1], (5, content.into()));
            assert_eq!((&found[0], &found[2]), (&all[0], &all[2]));
        }
    }

    #[test]
    fn nothing_at_all_frees_a_place() {
        let mut stick = stick();
        let mut views = connected();
        work_on(&mut views, &mut stick);
        save(&mut views, 0, &[1; 10]);
        save(&mut views, 1, &[2; 3000]);
        work_on(&mut views, &mut stick);
        views.request(ViewsRequest::Save {
            place: 1,
            data: vec![],
            last: true,
        });
        assert_eq!(work_on(&mut views, &mut stick), (vec![], vec![DONE]));
        let found = work_on(&mut connected(), &mut stick);
        assert_eq!(found, (vec![(0, vec![1; 10])], vec![ALL_SENT]));
    }

    #[test]
    fn a_power_cut_at_any_moment_leaves_the_last_view() {
        let mut stick = stick();
        let mut views = connected();
        for content in [[1; 1000], [2; 1000]] {
            save(&mut views, 3, &content);
            work_on(&mut views, &mut stick);
        }
        for writes in 0..3 {
            let mut cut = stick.clone();
            cut.writes_left = Some(writes);
            let mut views = connected();
            save(&mut views, 3, &[3; 1000]);
            views.work(&mut cut, FILES, Duration::ZERO);
            cut.writes_left = None;
            let (found, _) = work_on(&mut connected(), &mut cut);
            assert_eq!(found, [(3, vec![2; 1000])], "after {writes}");
            work_on(&mut views, &mut cut);
            let (found, _) = work_on(&mut connected(), &mut cut);
            assert_eq!(found, [(3, vec![3; 1000])]);
        }
    }

    #[test]
    fn unsaved_views_wait_for_the_stick() {
        let mut stick = stick();
        let mut views = connected();
        work_on(&mut views, &mut stick);
        save(&mut views, 1, &[1; 10]);
        let mut now = Duration::ZERO;
        stick.writes_left = Some(0);
        for _ in 0..TRIES {
            assert_eq!(views.due(), Some(now));
            assert!(views.work(&mut stick, FILES, now).is_some());
            now += PAUSE;
        }
        assert_eq!(views.due(), None);
        assert_eq!(views.take_events(true), [FAILS]);
        stick.writes_left = None;
        views.connected();
        views.stick_is_new();
        let found = work_on(&mut views, &mut stick);
        assert_eq!(found, (vec![(1, vec![1; 10])], vec![DONE, ALL_SENT]));
    }

    #[test]
    fn without_the_file_nothing_is_written() {
        for mut stick in [new_stick(), {
            let mut stick = new_stick();
            stick.add_file(b"VIEWS   DAT", 200, &[0; 5000]);
            stick
        }] {
            let mut views = connected();
            save(&mut views, 1, &[1; 10]);
            assert_eq!(work_on(&mut views, &mut stick), (vec![], vec![FAILS]));
            assert_eq!(stick.writes, 0);
        }
        let mut views = connected();
        views.no_stick();
        views.no_stick();
        assert_eq!(views.take_events(true), [FAILS]);
    }

    #[test]
    fn views_that_cannot_be_read_are_tried_again() {
        let mut stick = stick();
        let mut views = connected();
        save(&mut views, 0, &[1; 1000]);
        work_on(&mut views, &mut stick);
        for fails_after in 0..8 {
            let mut views = connected();
            stick.fails_after = Some(fails_after);
            let line = views.work(&mut stick, FILES, Duration::ZERO);
            assert!(line.is_some() && views.take_events(true).is_empty());
            stick.fails_after = None;
            let (found, events) = work_on(&mut views, &mut stick);
            assert_eq!((found.len(), events), (1, vec![ALL_SENT]));
        }
    }

    #[test]
    fn too_much_at_once_is_refused() {
        let mut stick = stick();
        let mut views = connected();
        work_on(&mut views, &mut stick);
        save(&mut views, 0, &vec![1; MAX_VIEW + 1]);
        save(&mut views, 32, &[1]);
        assert_eq!(views.due(), None);
        save(&mut views, 0, &[1]);
        work_on(&mut views, &mut stick);
        let mut views = connected();
        views.take_events(false);
        assert_eq!(views.due(), None, "nobody takes them now");
        views.take_events(true);
        assert_eq!(work_on(&mut views, &mut stick).0, [(0, vec![1])]);
    }
}
