//! Puts a new version together beside the running one, piece after piece. Files
//! that are the same come from the memory of the running version.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_protocol::{NewVersion, PIECE};
use evolos_release::{Growing, List, Place, Shape, head};

/// Files of cells that keep nothing that anybody would miss. The chat is asked
/// first. See `docs/adr/0049-updates.md`.
const REPLACED: [&str; 19] = [
    "AFAR.ELF",
    "CAMERA.ELF",
    "CHAT.ELF",
    "CLOCK.ELF",
    "E1000E.ELF",
    "FETCHER.ELF",
    "IGC.ELF",
    "INSTALL.ELF",
    "IWM.ELF",
    "IWX.ELF",
    "LIBRARY.ELF",
    "MADE.ELF",
    "NETWORK.ELF",
    "PAGE.ELF",
    "PICKER.ELF",
    "REMOTE.ELF",
    "UPDATES.ELF",
    "VIEWER.ELF",
    "VIRTNET.ELF",
];

/// Whether the chat has to be unused: a page, a view, a camera or the screen of
/// another computer is open in it,
/// or a page loads its files through the cell `web`.
pub fn needs_a_quiet_chat(file: &str) -> bool {
    let programs = [
        "AFAR.ELF",
        "CAMERA.ELF",
        "CHAT.ELF",
        "FETCHER.ELF",
        "MADE.ELF",
        "PAGE.ELF",
        "VIEWER.ELF",
    ];
    programs.contains(&file)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Give this part of the running version to [`Update::add`].
    Copy {
        name: String,
        start: usize,
        bytes: usize,
    },
    /// Ask for a file that is new.
    Load { name: String, bytes: u32 },
    /// Ask for the next piece of it.
    Next,
    /// Write this to the start of the place.
    Head(Vec<u8>),
    /// Everything is on the stick, so the new version may be chosen.
    Choose,
}

/// What to do with a piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// Write it to this position of the place.
    Write(usize),
    /// The copied file is not what the list says, so it is loaded instead.
    Reload,
    /// Somebody changed the file on its way.
    Wrong,
}

pub struct Update {
    pub list: List,
    /// With the lines about cells that failed before.
    pub text: String,
    pub place: Place,
    /// Whether it can take over without a restart.
    pub is_live: bool,
    shape: Shape,
    /// Of each file, whether the running version has the same.
    same: Vec<bool>,
    index: usize,
    done: usize,
    sum: Growing,
    has_asked: bool,
    has_head: bool,
}

/// What a person wants to know before they decide.
pub fn about(list: &List, running: Option<&List>) -> NewVersion {
    let is_new = |file| !running.is_some_and(|running| running.files.contains(file));
    let new = list.files.iter().filter(|file| is_new(file));
    NewVersion {
        number: list.number,
        version: list.version.clone(),
        bytes: new.map(|file| u64::from(file.bytes)).sum(),
    }
}

impl Update {
    pub fn new(list: List, text: String, place: Place, running: Option<&List>) -> Option<Update> {
        let is_same = |file| running.is_some_and(|running| running.files.contains(file));
        let can_be_replaced = |name: &str| REPLACED.contains(&name);
        Some(Update {
            shape: Shape::new(&list)?,
            same: list.files.iter().map(is_same).collect(),
            is_live: running.is_some_and(|running| list.differs_only_in(running, can_be_replaced)),
            list,
            text,
            place,
            index: 0,
            done: 0,
            sum: Growing::default(),
            has_asked: false,
            has_head: false,
        })
    }

    /// `None` if the list does not fit into its place.
    pub fn step(&mut self) -> Option<Step> {
        let Some(file) = self.list.files.get(self.index) else {
            if take(&mut self.has_head) {
                return Some(Step::Choose);
            }
            self.has_head = true;
            return head(&self.text).map(Step::Head);
        };
        let name = file.name.clone();
        Some(if self.same[self.index] {
            Step::Copy {
                name,
                start: self.done,
                bytes: PIECE.min(file.bytes as usize - self.done),
            }
        } else if self.has_asked {
            Step::Next
        } else {
            self.has_asked = true;
            Step::Load {
                name,
                bytes: file.bytes,
            }
        })
    }

    /// The new file that the next piece belongs to, and where in it.
    pub fn loading(&self) -> Option<(&str, usize)> {
        let file = self.list.files.get(self.index)?;
        (!self.same[self.index] && self.has_asked).then_some((&file.name, self.done))
    }

    /// The running version does not have this file after all.
    pub fn reload(&mut self) {
        if let Some(same) = self.same.get_mut(self.index) {
            *same = false;
            self.done = 0;
            self.sum = Growing::default();
            self.is_live = false;
        }
    }

    pub fn add(&mut self, data: &[u8]) -> Added {
        let (Some(file), Some(start)) = (
            self.list.files.get(self.index),
            self.shape.starts.get(self.index),
        ) else {
            return Added::Wrong;
        };
        let left = file.bytes as usize - self.done;
        let start = start + self.done;
        if data.len() == PIECE.min(left) {
            self.sum.add(data);
            self.done += data.len();
            if data.len() < left {
                return Added::Write(start);
            }
            if take(&mut self.sum).end() == file.sum {
                self.index += 1;
                self.done = 0;
                self.has_asked = false;
                return Added::Write(start);
            }
        }
        if self.same[self.index] {
            self.reload();
            return Added::Reload;
        }
        Added::Wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{CELLS, INTERPRETER, program_of_view};
    use evolos_protocol::{Service, ViewKind};
    use evolos_release::{File, KERNEL, MANAGER, read_head, sum};

    const LARGE: usize = PIECE + 5000;
    const VIEWS: [ViewKind; 4] = [
        ViewKind::Page,
        ViewKind::Made,
        ViewKind::Camera,
        ViewKind::Remote,
    ];

    fn content(name: &str, version: u8) -> Vec<u8> {
        match name {
            "CLOCK.ELF" => vec![version; LARGE],
            _ => vec![7; 300],
        }
    }

    fn list(version: u8) -> List {
        let file = |name: &str| {
            let data = content(name, version);
            File {
                name: name.into(),
                bytes: data.len() as u32,
                sum: sum(&data),
            }
        };
        List {
            number: version.into(),
            version: format!("0.{version}.0"),
            messages: "4".into(),
            files: [KERNEL, "CLOCK.ELF", MANAGER].map(file).into(),
        }
    }

    fn update(running: &List) -> Update {
        Update::new(list(2), "the list".into(), Place::A, Some(running)).unwrap()
    }

    #[test]
    fn only_what_changed_is_loaded() {
        let mut update = update(&list(1));
        assert_eq!(about(&list(2), Some(&list(1))).bytes, LARGE as u64);
        assert!(update.is_live);
        let mut place = vec![0; update.shape.bytes];
        let clock = content("CLOCK.ELF", 2);
        let mut steps = Vec::new();
        loop {
            let data = match update.step().unwrap() {
                Step::Copy { name, start, bytes } => {
                    steps.push(name.clone());
                    content(&name, 1)[start..start + bytes].to_vec()
                }
                Step::Load { name, bytes } => {
                    assert_eq!(bytes as usize, LARGE);
                    assert_eq!(update.loading(), Some((&*name, 0)));
                    steps.push(format!("load {name}"));
                    clock[..PIECE].to_vec()
                }
                Step::Next => {
                    assert_eq!(update.loading(), Some(("CLOCK.ELF", PIECE)));
                    clock[PIECE..].to_vec()
                }
                Step::Head(head) => {
                    // Before it, the place holds no version.
                    assert!(place[..Shape::HEAD_BYTES].iter().all(|byte| *byte == 0));
                    place[..head.len()].copy_from_slice(&head);
                    continue;
                }
                Step::Choose => break,
            };
            let Added::Write(start) = update.add(&data) else {
                panic!("a good piece is refused");
            };
            place[start..start + data.len()].copy_from_slice(&data);
        }
        assert_eq!(steps, [KERNEL, "load CLOCK.ELF", MANAGER]);
        assert_eq!(read_head(&place), Some("the list"));
        for (start, file) in update.shape.files(&update.list) {
            assert!(file.fits(&place[start..start + file.bytes as usize]));
        }
    }

    #[test]
    fn a_changed_file_ends_it() {
        let mut update = update(&list(1));
        update.step();
        update.add(&content(KERNEL, 1));
        update.step();
        let mut clock = content("CLOCK.ELF", 2);
        *clock.last_mut().unwrap() ^= 1;
        assert!(matches!(update.add(&clock[..PIECE]), Added::Write(_)));
        assert_eq!(update.add(&clock[PIECE..]), Added::Wrong);
    }

    #[test]
    fn pieces_of_a_wrong_size_are_refused() {
        for bytes in [0, 1, PIECE - 1] {
            let mut update = update(&list(1));
            update.step();
            update.add(&content(KERNEL, 1));
            update.step();
            assert_eq!(update.add(&vec![2; bytes]), Added::Wrong);
        }
    }

    #[test]
    fn a_running_file_that_is_different_is_loaded() {
        let mut update = update(&list(1));
        update.step();
        assert_eq!(update.add(&[8; 300]), Added::Reload);
        let load = Step::Load {
            name: KERNEL.into(),
            bytes: 300,
        };
        assert_eq!(update.step(), Some(load));
        assert!(!update.is_live);
        assert!(matches!(update.add(&content(KERNEL, 1)), Added::Write(_)));
    }

    #[test]
    fn the_kernel_and_new_messages_wait_for_the_next_start() {
        let mut kernel = list(1);
        kernel.files[0].sum = sum(b"another kernel");
        assert!(!update(&kernel).is_live);
        let mut messages = list(1);
        messages.messages = "5".into();
        assert!(!update(&messages).is_live);
        let update = Update::new(list(2), String::new(), Place::A, None);
        assert!(!update.unwrap().is_live);
    }

    #[test]
    fn only_cells_without_anything_to_lose_are_replaced() {
        let views = VIEWS.map(|kind| program_of_view(kind).0);
        for file in REPLACED {
            let is_cell = CELLS.iter().any(|cell| cell.file == file);
            assert!(is_cell || views.contains(&file), "{file}");
        }
        let waiting = [
            "DISPLAY.ELF",
            "STORAGE.ELF",
            "MODEL.ELF",
            "KEYS.ELF",
            "SHARING.ELF",
            "DEVICES.ELF",
            "WORKSHOP.ELF",
            "ANALYSIS.ELF",
            "WIFI.ELF",
            "USB.ELF",
            "NVME.ELF",
            "PS2.ELF",
            INTERPRETER,
            KERNEL,
            MANAGER,
        ];
        for file in waiting {
            assert!(!REPLACED.contains(&file), "{file}");
        }
        let connections = crate::manifest::CONNECTIONS.iter();
        for card in connections.filter(|it| it.service == Service::Frames) {
            let cell = CELLS.iter().find(|cell| cell.name == card.cells[0]);
            assert!(REPLACED.contains(&cell.unwrap().file));
        }
    }

    #[test]
    fn an_open_view_keeps_the_programs_it_needs() {
        let views = VIEWS.map(|kind| program_of_view(kind).0);
        let web = CELLS.iter().find(|cell| cell.name == "web").unwrap();
        for file in views.iter().chain(&[web.file, "CAMERA.ELF", "CHAT.ELF"]) {
            assert!(needs_a_quiet_chat(file), "{file}");
        }
        assert!(!needs_a_quiet_chat("CLOCK.ELF"));
    }
}
