//! Finds the files of a person on everything that they plug in, and lends the
//! one that they open. Nothing here writes.

mod folder;
#[cfg(test)]
mod tests;
mod volume;

use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    BLOCK, MAX_ENDING, MAX_ENDINGS, MAX_FILE_NAME, MAX_FOLDER_NAME, MAX_OWN_FILES, OpenFileEvent,
    OpenFileRequest, OwnFile, OwnFilesEvent, OwnFilesRequest,
};

use crate::{Attempt, Disks, fat::Disk};
use folder::{Folder, Item, Step};
use volume::{Part, Place, Reading, Volume};

/// Folders on one volume, and how deep they lie in each other.
const MAX_FOLDERS: usize = 5000;
const MAX_DEPTH: usize = 8;
/// More than anybody plugs in.
const MAX_VOLUMES: usize = 32;
/// In the top folder. EvolOS keeps its own files there.
const NOT_LOOKED_AT: [&str; 2] = ["EVOLOS", "EFI"];

#[derive(Clone, Copy)]
struct OnDisk {
    disk: u32,
    blocks: u64,
    volume: Volume,
}

/// A file that the program knows.
struct Found {
    number: u32,
    ending: String,
    home: OnDisk,
    place: Place,
}

/// A folder that was not looked at yet.
struct Waiting {
    path: String,
    depth: usize,
    folder: Folder,
}

struct Search {
    /// Volumes that come later.
    rest: VecDeque<OnDisk>,
    home: Option<OnDisk>,
    folders: Vec<Waiting>,
    /// So many of this volume were found.
    seen: usize,
    attempt: Attempt,
}

struct Open {
    number: u32,
    home: OnDisk,
    reading: Reading,
}

#[derive(Default)]
pub struct OwnFiles {
    volumes: Vec<OnDisk>,
    /// Empty if nobody asks.
    endings: Vec<String>,
    search: Option<Search>,
    is_all: bool,
    files: Vec<Found>,
    /// The highest number that was ever used.
    last: u32,
    events: VecDeque<OwnFilesEvent>,
    open: Option<Open>,
    asked: Option<(u64, Attempt)>,
    answers: VecDeque<Answer>,
}

/// For the player.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Event(OpenFileEvent),
    /// The data goes into the shared memory before the player hears of it.
    Part {
        file: u32,
        at: u64,
        data: Vec<u8>,
    },
}

impl OwnFiles {
    /// Looks at the start of each volume of a disk that a person plugged in.
    pub fn found(&mut self, disk: u32, blocks: u64, mut device: impl Disk, starts: Vec<u64>) {
        let before = self.volumes.len();
        for start in starts {
            if let Some(volume) = Volume::read(&mut device, start)
                && self.volumes.len() < MAX_VOLUMES
            {
                self.volumes.push(OnDisk {
                    disk,
                    blocks,
                    volume,
                });
            }
        }
        if self.volumes.len() > before {
            self.search_again();
        }
    }

    pub fn remove(&mut self, disk: u32) {
        let before = self.volumes.len();
        self.volumes.retain(|volume| volume.disk != disk);
        if self.volumes.len() < before {
            self.search_again();
        }
        if let Some(open) = self.open.take_if(|open| open.home.disk == disk) {
            self.fail(open.number);
        }
    }

    fn fail(&mut self, file: u32) {
        self.open = None;
        self.asked = None;
        self.answer(OpenFileEvent::Failed { file });
    }

    fn answer(&mut self, event: OpenFileEvent) {
        self.answers.push_back(Answer::Event(event));
    }

    /// What was told before means nothing to a new program.
    pub fn user_connected(&mut self) {
        self.request(OwnFilesRequest::Find(Vec::new()));
        self.events.clear();
        self.request(OwnFilesRequest::Close);
    }

    pub fn player_connected(&mut self) {
        self.answers.clear();
        self.asked = None;
        self.open = None;
    }

    pub fn request(&mut self, request: OwnFilesRequest) {
        match request {
            OwnFilesRequest::Find(mut endings) => {
                endings.truncate(MAX_ENDINGS);
                endings.retain(|ending| !ending.is_empty() && ending.len() <= MAX_ENDING);
                self.endings = endings;
                self.search_again();
            }
            OwnFilesRequest::Open(number) => {
                self.asked = None;
                self.open = None;
                self.answers.clear();
                let Some(file) = self.files.iter().find(|file| file.number == number) else {
                    self.answer(OpenFileEvent::Failed { file: number });
                    return;
                };
                let reading = Reading::new(file.home.volume, file.place);
                let event = OpenFileEvent::Opened {
                    file: number,
                    ending: file.ending.clone(),
                    bytes: reading.bytes(),
                };
                self.open = Some(Open {
                    number,
                    home: file.home,
                    reading,
                });
                self.answer(event);
            }
            OwnFilesRequest::Close => {
                self.asked = None;
                self.answers.clear();
                if self.open.take().is_some() {
                    self.answer(OpenFileEvent::Closed);
                }
            }
        }
    }

    pub fn player_request(&mut self, OpenFileRequest::Read { file, at }: OpenFileRequest) {
        let is_open = self.open.as_ref().is_some_and(|open| open.number == file);
        if is_open && at.is_multiple_of(BLOCK as u64) {
            self.asked = Some((at, Attempt::default()));
        }
    }

    fn search_again(&mut self) {
        self.files.clear();
        self.events.clear();
        self.events.push_back(OwnFilesEvent::Begin);
        self.is_all = true;
        self.search = (!self.endings.is_empty()).then(|| Search {
            rest: self.volumes.iter().copied().collect(),
            home: None,
            folders: Vec::new(),
            seen: 0,
            attempt: Attempt::default(),
        });
    }

    pub fn next_event(&mut self) -> Option<OwnFilesEvent> {
        self.events.pop_front()
    }

    pub fn next_answer(&mut self) -> Option<Answer> {
        self.answers.pop_front()
    }

    pub fn due(&self) -> Option<Duration> {
        let asked = self.asked.map(|(_, attempt)| attempt.due);
        // The program first takes what was found.
        let search = self.search.as_ref().filter(|_| self.events.is_empty());
        let search = search.map(|search| search.attempt.due);
        asked.into_iter().chain(search).min()
    }

    /// Reads the part that the player waits for.
    pub fn read(&mut self, disks: &mut impl Disks, now: Duration) {
        let asked = self.asked.take_if(|(_, attempt)| attempt.due <= now);
        let (Some((at, attempt)), Some(open)) = (asked, &mut self.open) else {
            return;
        };
        let file = open.number;
        let mut disk = disks.disk(open.home.disk, open.home.blocks);
        let part = open.reading.read(&mut disk, at);
        drop(disk);
        match part {
            Some(Part::Data(data)) => self.answers.push_back(Answer::Part { file, at, data }),
            Some(Part::End) if at >= open.reading.bytes() => {
                let data = Vec::new();
                self.answers.push_back(Answer::Part { file, at, data });
            }
            Some(Part::NotYet) => self.asked = Some((at, attempt)),
            // The table ends too early, which no other try changes.
            Some(Part::End) => self.fail(file),
            None => match attempt.next(now) {
                Some(attempt) => self.asked = Some((at, attempt)),
                None => self.fail(file),
            },
        }
    }

    /// Looks at a small part of one folder.
    pub fn search(&mut self, disks: &mut impl Disks, now: Duration) {
        let is_due = |search: &Search| search.attempt.due <= now;
        if !self.events.is_empty() || !self.search.as_ref().is_some_and(is_due) {
            return;
        }
        let Some(mut search) = self.search.take() else {
            return;
        };
        let Some(home) = search.home.or_else(|| search.begin()) else {
            let is_all = self.is_all;
            self.events.push_back(OwnFilesEvent::End { is_all });
            return;
        };
        let Some(mut waiting) = search.folders.pop() else {
            search.home = None;
            self.search = Some(search);
            return;
        };
        let mut disk = disks.disk(home.disk, home.blocks);
        let step = waiting.folder.next(&mut disk);
        drop(disk);
        match step {
            Some(Step::End) => search.attempt = Attempt::default(),
            Some(Step::Items(items)) => {
                search.attempt = Attempt::default();
                let mut inside = Vec::new();
                for item in items {
                    inside.extend(self.take(item, home, &waiting, &mut search.seen));
                }
                search.folders.push(waiting);
                search.folders.extend(inside);
            }
            None => match search.attempt.next(now) {
                Some(attempt) => {
                    search.attempt = attempt;
                    search.folders.push(waiting);
                }
                None => {
                    // The other volumes may be better.
                    self.is_all = false;
                    search.attempt = Attempt::default();
                    search.home = None;
                }
            },
        }
        self.search = Some(search);
    }

    /// Returns a folder to look at.
    fn take(
        &mut self,
        item: Item,
        home: OnDisk,
        within: &Waiting,
        seen: &mut usize,
    ) -> Option<Waiting> {
        // Files that a person did not make begin so.
        if item.name.starts_with(['.', '$']) {
            return None;
        }
        if item.is_folder {
            let is_own = NOT_LOOKED_AT
                .iter()
                .any(|name| item.name.eq_ignore_ascii_case(name));
            if within.depth == 0 && is_own {
                return None;
            }
            if within.depth == MAX_DEPTH || *seen == MAX_FOLDERS {
                self.is_all = false;
                return None;
            }
            *seen += 1;
            let path = match within.path.as_str() {
                "" => item.name,
                path => format!("{path}/{}", item.name),
            };
            return Some(Waiting {
                path,
                depth: within.depth + 1,
                folder: Folder::new(home.volume, item.place),
            });
        }
        let (_, ending) = item.name.rsplit_once('.')?;
        let ending = ending.to_ascii_lowercase();
        if item.place.bytes == 0 || !self.endings.contains(&ending) {
            return None;
        }
        if self.files.len() == MAX_OWN_FILES {
            self.is_all = false;
            return None;
        }
        self.last += 1;
        self.events.push_back(OwnFilesEvent::File(OwnFile {
            number: self.last,
            folder: shortened(&within.path, MAX_FOLDER_NAME),
            name: shortened(&item.name, MAX_FILE_NAME),
            bytes: item.place.bytes,
        }));
        self.files.push(Found {
            number: self.last,
            ending,
            home,
            place: item.place,
        });
        None
    }
}

impl Search {
    fn begin(&mut self) -> Option<OnDisk> {
        let home = self.rest.pop_front()?;
        self.home = Some(home);
        self.seen = 0;
        self.folders = Vec::from([Waiting {
            path: String::new(),
            depth: 0,
            folder: Folder::top(home.volume),
        }]);
        Some(home)
    }
}

/// Both ends say most about a file. Letters that no font can show are left out.
fn shortened(text: &str, most: usize) -> String {
    let letters: Vec<char> = text.chars().filter(|it| !it.is_control()).collect();
    if letters.len() <= most {
        return letters.into_iter().collect();
    }
    let half = most / 2;
    let start: String = letters[..half].iter().collect();
    let end: String = letters[letters.len() - (most - half - 1)..]
        .iter()
        .collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}
