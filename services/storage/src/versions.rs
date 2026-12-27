//! Writes another version of EvolOS beside the one that runs, and which of them
//! starts. The manager decides both.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::BLOCK;
use evolos_release::{CHOICE, Choice, FOLDER, PLACE_BYTES, PLACE_FILES, write_choice};

use crate::{
    Attempt, Watched,
    fat::{Disk, MANY, Place, find},
    file::pieces,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Part {
        place: usize,
        start: usize,
        data: Vec<u8>,
    },
    Choose {
        base: [u8; 16],
        choice: String,
    },
}

#[derive(Default)]
pub struct Versions {
    job: Option<(Job, Attempt)>,
    /// The file of the last part.
    known: Option<(usize, Place)>,
    done: Option<bool>,
}

impl Versions {
    /// The manager waits for the answer before it sends the next one.
    pub fn request(&mut self, job: Job) {
        self.job = Some((job, Attempt::default()));
        self.done = None;
    }

    /// Whether the last job is done.
    pub fn take_answer(&mut self) -> Option<bool> {
        self.done.take()
    }

    pub fn stick_is_new(&mut self) {
        self.known = None;
    }

    pub fn no_stick(&mut self) {
        if self.job.take().is_some() {
            self.done = Some(false);
        }
    }

    pub fn due(&self) -> Option<Duration> {
        self.job.as_ref().map(|(_, attempt)| attempt.due)
    }

    /// The volume with the files begins at the block `start`. Returns a line for
    /// the log.
    pub fn work(&mut self, disk: impl Disk, start: u64, now: Duration) -> Option<&'static str> {
        self.due().filter(|due| *due <= now)?;
        let (job, attempt) = self.job.take()?;
        let mut disk = Watched {
            disk,
            has_failed: false,
        };
        let result = match &job {
            Job::Part {
                place,
                start: first,
                data,
            } => self.write(&mut disk, start, *place, *first, data),
            Job::Choose { base, choice } => choose(&mut disk, start, base, choice),
        };
        let Err(line) = result else {
            self.done = Some(true);
            return None;
        };
        self.known = None;
        match attempt.next(now) {
            Some(attempt) => self.job = Some((job, attempt)),
            None => self.done = Some(false),
        }
        Some(line)
    }

    fn write(
        &mut self,
        disk: &mut impl Disk,
        volume: u64,
        place: usize,
        start: usize,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let count = data.len().div_ceil(BLOCK);
        let end = start.checked_add(count * BLOCK);
        let is_inside = end.is_some_and(|end| end <= PLACE_BYTES);
        if !start.is_multiple_of(BLOCK) || count > MANY || !is_inside {
            return Err("a part of an update has no place");
        }
        let known = self.known.take().filter(|(known, _)| *known == place);
        let file = known.map(|(_, file)| file).or_else(|| {
            let file = find(disk, volume, &["EVOLOS", FOLDER], PLACE_FILES.get(place)?)?;
            (file.bytes as usize == PLACE_BYTES).then_some(file)
        });
        let file = file.ok_or("found no room for updates")?;
        let mut data = data.to_vec();
        data.resize(count * BLOCK, 0);
        let first = start / BLOCK;
        for (index, count) in pieces(&file, first, count) {
            let part = &data[index * BLOCK..(index + count) * BLOCK];
            let block = file.block(first + index);
            block
                .and_then(|block| disk.write_many(block, part))
                .ok_or("the stick does not take an update")?;
        }
        self.known = Some((place, file));
        Ok(())
    }
}

/// All parts are on the stick for certain before the choice is.
fn choose(
    disk: &mut impl Disk,
    volume: u64,
    base: &[u8; 16],
    choice: &str,
) -> Result<(), &'static str> {
    let choice = Choice::read(choice.as_bytes()).ok_or("the choice makes no sense")?;
    let file = find(disk, volume, &["EVOLOS", FOLDER], CHOICE.name);
    let file = file.filter(|file| file.bytes as usize == CHOICE.bytes());
    let file = file.ok_or("found no file for the choice")?;
    save(disk, &file, base, choice).ok_or("the stick does not take the choice")
}

fn save(disk: &mut impl Disk, file: &Place, base: &[u8; 16], choice: Choice) -> Option<()> {
    let (start, data) = write_choice(&read(disk, file)?, base, choice)?;
    disk.flush()?;
    for (index, data) in data.chunks(BLOCK).enumerate() {
        disk.write(file.block(start / BLOCK + index)?, data)?;
    }
    disk.flush()?;
    read(disk, file)?[start..].starts_with(&data).then_some(())
}

fn read(disk: &mut impl Disk, file: &Place) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(CHOICE.bytes());
    for index in 0..CHOICE.bytes() / BLOCK {
        data.extend(disk.read(file.block(index)?)?);
    }
    Some(data)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        PAUSE, TRIES,
        fat::tests::{START, Stick, add_folder},
        file::tests::new_stick,
    };
    use alloc::vec;
    use evolos_release::{Place as Version, base, read_choice};

    /// With an empty place A and no file for the other one.
    fn stick() -> Stick {
        with_places(new_stick())
    }

    pub fn with_places(mut stick: Stick) -> Stick {
        let files: [(&[u8; 11], u32, usize); 2] = [
            (b"A       EVO", 30_000, PLACE_BYTES),
            (b"CHOICE  DAT", 150, CHOICE.bytes()),
        ];
        add_folder(&mut stick, b"SYSTEM     ", 140, &files);
        stick
    }

    pub fn part(start: usize, data: &[u8]) -> Job {
        Job::Part {
            place: 0,
            start,
            data: data.into(),
        }
    }

    fn works(place: Version) -> Job {
        Job::Choose {
            base: base(b"list"),
            choice: Choice::works(place).write(),
        }
    }

    fn work_on(versions: &mut Versions, stick: &mut Stick, job: Job) -> bool {
        versions.request(job);
        for _ in 0..TRIES {
            versions.work(&mut *stick, START, versions.due().unwrap());
            if let Some(answer) = versions.take_answer() {
                assert_eq!(versions.due(), None);
                return answer;
            }
        }
        panic!("it never ends");
    }

    fn content(stick: &mut Stick, start: usize, bytes: usize) -> Vec<u8> {
        let file = find(stick, START, &["EVOLOS", FOLDER], PLACE_FILES[0]).unwrap();
        let blocks = start / BLOCK..(start + bytes).div_ceil(BLOCK);
        let blocks = blocks.flat_map(|index| stick.read(file.block(index).unwrap()).unwrap());
        blocks.collect()
    }

    fn chosen(stick: &mut Stick) -> Option<Choice> {
        let file = find(stick, START, &["EVOLOS", FOLDER], CHOICE.name).unwrap();
        read_choice(&read(stick, &file).unwrap(), &base(b"list"))
    }

    #[test]
    fn a_version_is_written_part_by_part() {
        let (mut stick, mut versions) = (stick(), Versions::default());
        let last = PLACE_BYTES - MANY * BLOCK;
        for (start, data) in [(0, vec![1; MANY * BLOCK]), (last, vec![2; MANY * BLOCK])] {
            assert!(work_on(&mut versions, &mut stick, part(start, &data)));
            assert_eq!(content(&mut stick, start, data.len()), data);
        }
        assert!(work_on(&mut versions, &mut stick, part(4096, &[3; 5])));
        let after = content(&mut stick, 4096, 2 * BLOCK);
        assert_eq!(
            (&after[..5], &after[5..BLOCK]),
            (&[3; 5][..], &[0; 507][..])
        );
        assert_eq!(after[BLOCK..], [1; BLOCK]);
    }

    #[test]
    fn nothing_is_written_outside_of_a_place() {
        let (mut stick, mut versions) = (stick(), Versions::default());
        let nowhere = |place, start, bytes| Job::Part {
            place,
            start,
            data: vec![1; bytes],
        };
        for job in [
            nowhere(0, PLACE_BYTES, 1),
            nowhere(0, PLACE_BYTES - BLOCK, BLOCK + 1),
            nowhere(0, usize::MAX - BLOCK + 1, BLOCK),
            nowhere(0, 1, BLOCK),
            nowhere(0, 0, MANY * BLOCK + 1),
            nowhere(1, 0, 1),
            nowhere(2, 0, 1),
            Job::Choose {
                base: base(b"list"),
                choice: "good c\n".into(),
            },
        ] {
            assert!(!work_on(&mut versions, &mut stick, job.clone()), "{job:?}");
        }
        assert_eq!(stick.writes, 0);
        assert!(!work_on(&mut versions, &mut new_stick(), works(Version::A)));
    }

    #[test]
    fn a_power_cut_leaves_a_choice() {
        let (mut stick, mut versions) = (stick(), Versions::default());
        assert!(work_on(&mut versions, &mut stick, works(Version::A)));
        assert!(work_on(&mut versions, &mut stick, works(Version::B)));
        assert_eq!(chosen(&mut stick), Some(Choice::works(Version::B)));
        let mut cut = stick.clone();
        cut.writes_left = Some(0);
        assert!(!work_on(&mut versions, &mut cut, works(Version::A)));
        assert_eq!(chosen(&mut cut), Some(Choice::works(Version::B)));
    }

    #[test]
    fn all_parts_are_on_the_stick_before_the_choice() {
        let (mut stick, mut versions) = (stick(), Versions::default());
        assert!(work_on(&mut versions, &mut stick, part(0, &[1; 100])));
        let flushes = stick.flushes;
        stick.writes_left = Some(0);
        versions.request(works(Version::A));
        versions.work(&mut stick, START, Duration::ZERO);
        assert_eq!(stick.flushes, flushes + 1);
    }

    #[test]
    fn a_busy_stick_is_tried_again() {
        let (mut stick, mut versions) = (stick(), Versions::default());
        stick.writes_left = Some(0);
        versions.request(part(0, &[1]));
        assert!(versions.work(&mut stick, START, Duration::ZERO).is_some());
        assert_eq!(
            (versions.take_answer(), versions.due()),
            (None, Some(PAUSE))
        );
        stick.writes_left = None;
        assert!(versions.work(&mut stick, START, Duration::ZERO).is_none());
        versions.work(&mut stick, START, PAUSE);
        assert_eq!(versions.take_answer(), Some(true));

        versions.request(part(0, &[1]));
        versions.no_stick();
        assert_eq!(versions.take_answer(), Some(false));
        versions.no_stick();
        assert_eq!(versions.take_answer(), None);
    }
}
