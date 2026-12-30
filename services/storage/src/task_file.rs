//! Keeps the file for the cell `tasks`. Nobody else gets it.

use core::time::Duration;
use evolos_protocol::{TaskFileEvent, TaskFileRequest};
use evolos_saved::{Id, TASKS};

use crate::{
    Watched,
    fat::Disk,
    kept::{Kept, Lines, News},
};

pub struct TaskFile(Kept);

impl Default for TaskFile {
    fn default() -> Self {
        TaskFile(Kept::new(TASKS, &LINES))
    }
}

const LINES: Lines = Lines {
    was_read: "read the tasks",
    was_saved: "saved the tasks",
    is_missing: "the stick has no file for tasks",
    cannot_be_read: "the tasks cannot be read",
    is_not_taken: "the stick does not take the tasks",
};

impl TaskFile {
    pub fn user_connected(&mut self) {
        self.0.user_connected();
    }

    pub fn stick_opened(&mut self) {
        self.0.stick_opened();
    }

    pub fn stick_gone(&mut self) {
        self.0.stick_gone();
    }

    /// The stick did not come in time. It can still come later.
    pub fn no_stick(&mut self) {
        self.0.no_stick();
    }

    pub fn due(&self) -> Option<Duration> {
        self.0.due()
    }

    pub fn request(&mut self, request: TaskFileRequest) {
        let TaskFileRequest::Save { data, last } = request;
        self.0.save(data, last);
    }

    /// The next message, so that a long content never has to wait in a channel.
    pub fn next_event(&mut self) -> Option<TaskFileEvent> {
        self.0.next_news().and_then(|news| match news {
            News::Content { data, last } => Some(TaskFileEvent::Content { data, last }),
            News::Saving(saving) => Some(TaskFileEvent::Saving(saving)),
            // Nobody asks for that here.
            News::Confirmed(_) => None,
        })
    }

    /// Returns a line for the log.
    pub fn work(
        &mut self,
        disk: impl Disk,
        start: u64,
        id: &Id,
        now: Duration,
    ) -> Option<&'static str> {
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        self.0.work(&mut disk, start, id, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fat::tests::{START, Stick},
        file::{self, tests::ID},
    };
    use alloc::vec;
    use evolos_protocol::{MAX_TEXT, Saving};
    use evolos_saved::Record;

    /// As the boot part creates it.
    fn new_stick() -> Stick {
        let record = Record {
            id: ID,
            counter: 1,
            content: vec![],
        };
        let mut data = record.write(TASKS.most).unwrap();
        data.resize(TASKS.bytes(), 0);
        let mut stick = file::tests::new_stick();
        stick.add_file(b"TASKS   DAT", 1000, &data);
        stick
    }

    fn opened(stick: &mut Stick) -> TaskFile {
        let mut file = TaskFile::default();
        file.user_connected();
        file.stick_opened();
        file.work(stick, START, &ID, Duration::ZERO);
        file
    }

    fn save(file: &mut TaskFile, content: &[u8]) {
        let count = content.len().div_ceil(MAX_TEXT);
        for (index, part) in content.chunks(MAX_TEXT).enumerate() {
            let (data, last) = (part.into(), index + 1 == count);
            file.request(TaskFileRequest::Save { data, last });
        }
    }

    fn heard(file: &mut TaskFile) -> (Option<Vec<u8>>, Vec<Saving>) {
        let (mut whole, mut is_whole, mut saving) = (Vec::new(), false, Vec::new());
        while let Some(event) = file.next_event() {
            match event {
                TaskFileEvent::Content { data, last } => {
                    whole.extend(data);
                    is_whole |= last;
                }
                TaskFileEvent::Saving(state) => saving.push(state),
            }
        }
        (is_whole.then_some(whole), saving)
    }

    #[test]
    fn the_longest_content_survives_a_restart() {
        let mut stick = new_stick();
        let mut file = opened(&mut stick);
        assert_eq!(heard(&mut file), (Some(vec![]), vec![]));
        let content: Vec<u8> = (0..TASKS.most).map(|at| (at % 251) as u8).collect();
        save(&mut file, &content);
        let line = file.work(&mut stick, START, &ID, Duration::ZERO);
        assert_eq!(line, Some(LINES.was_saved));
        assert_eq!(heard(&mut file), (None, vec![Saving::Done]));
        assert!(heard(&mut opened(&mut stick)).0 == Some(content));
    }

    #[test]
    fn a_power_cut_leaves_what_was_there() {
        let mut stick = new_stick();
        let mut file = opened(&mut stick);
        save(&mut file, &[1; 3000]);
        file.work(&mut stick, START, &ID, Duration::ZERO);
        for writes in 0..6 {
            let mut cut = stick.clone();
            cut.writes_left = Some(writes);
            let mut file = opened(&mut cut);
            save(&mut file, &[2; 3000]);
            file.work(&mut cut, START, &ID, Duration::ZERO);
            cut.writes_left = None;
            assert_eq!(heard(&mut opened(&mut cut)).0.unwrap(), [1; 3000]);
        }
    }
}
