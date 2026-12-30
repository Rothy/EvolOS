//! Other versions of EvolOS on the stick. The storage writes what this file
//! tells it, one request after the other.

use core::time::Duration;
use evolos_cell::{
    Handle, Registers,
    api::{Error, PowerAction, Rights},
    log, now,
};
use evolos_manager::{
    boot_info::BootInfo,
    manifest::{CELLS, Grant},
    trial::{Trial, Verdict},
};
use evolos_protocol::{FromManager, PIECE, StoreRequest, UpdateOrder};
use evolos_release::{Choice, Place};

use crate::Manager;

/// What the storage works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The version on trial works.
    Works,
    /// A part of a new version.
    Part,
    /// The new version starts the next time.
    Next,
    /// The new version did not work, and the old one runs again.
    Back,
}

pub struct Versions {
    pub trial: Option<Trial>,
    asked: Option<Asked>,
    /// For the storage, which can only read it.
    window: Option<(Handle, Registers<'static>)>,
}

impl Versions {
    pub fn new(info: &BootInfo, list: &str) -> Versions {
        let is_trial = info.version.is_some_and(|version| version.is_trial);
        if is_trial {
            log!("this version is on trial");
        }
        if let Some((_, name)) = &info.failed {
            log!("version {name} did not work");
        }
        Versions {
            trial: is_trial.then(|| Trial::new(list, now())),
            asked: None,
            window: None,
        }
    }

    /// Another request has to wait.
    pub fn is_busy(&self) -> bool {
        self.asked.is_some()
    }

    /// Whether the new version may already be the next one.
    pub fn is_choosing(&self) -> bool {
        self.asked == Some(Asked::Next)
    }

    pub fn due(&self) -> Option<Duration> {
        let trial = self.trial.as_ref().filter(|_| self.asked.is_none());
        trial.map(Trial::due)
    }

    fn window(&mut self) -> Result<&(Handle, Registers<'static>), Error> {
        if self.window.is_none() {
            let memory = Handle::memory(PIECE as u64)?;
            let place = Registers::map(&memory)?;
            self.window = Some((memory, place));
        }
        self.window.as_ref().ok_or(Error::BadArgument)
    }
}

impl Manager {
    /// The storage is new and knows nothing about earlier requests.
    pub fn give_window(&mut self, index: usize) -> Result<(), Error> {
        if self.info.version.is_none() {
            return Ok(());
        }
        let (memory, _) = self.versions.window()?;
        let memory = memory.duplicate(Rights::ALL)?;
        let message = FromManager::Store(StoreRequest::Window);
        self.give(index, message, memory, Rights::READ)?;
        self.stored(false);
        Ok(())
    }

    pub fn work_on_versions(&mut self) {
        if self.versions.is_busy() || self.is_ending() {
            return;
        }
        let Some(trial) = &mut self.versions.trial else {
            return;
        };
        let cells = CELLS.iter().zip(&self.cells);
        let cells = cells
            .filter(|(manifest, _)| manifest.speaks_for_the_version())
            .map(|(manifest, cell)| (manifest.name, cell.health.for_trial(cell.state)));
        match trial.look(cells, now()) {
            Some(Verdict::Works) => self.choose(Asked::Works, Choice::works),
            Some(Verdict::Fails) if self.go_back() => {}
            Some(Verdict::Fails) => {
                log!("this version does not work, so the one before it starts again");
                self.versions.trial = None;
                self.switch_off(PowerAction::Reboot);
            }
            None => {}
        }
    }

    pub fn choose(&mut self, asked: Asked, choice: impl Fn(Place) -> Choice) {
        let Some(version) = self.info.version else {
            return;
        };
        let request = StoreRequest::Choose {
            base: version.base,
            choice: choice(version.place).write(),
        };
        self.store(asked, request);
    }

    /// The new version starts once, and the running one stays the good one.
    pub fn choose_new(&mut self, place: Place) {
        self.choose(Asked::Next, |running| {
            Choice::works(running).with_trial(place)
        });
    }

    /// At most as much as fits into the memory for it.
    pub fn store_part(&mut self, place: Place, start: usize, data: &[u8]) {
        let (Some(place), Ok((_, window))) = (place.file(), self.versions.window()) else {
            return self.part_stored(false);
        };
        for (place, byte) in data.iter().enumerate() {
            window.write(place, *byte);
        }
        let request = StoreRequest::Part {
            place: place as u8,
            start: start as u32,
            bytes: data.len() as u32,
        };
        self.store(Asked::Part, request);
    }

    fn store(&mut self, asked: Asked, request: StoreRequest) {
        self.versions.asked = Some(asked);
        if !self.tell_storage(FromManager::Store(request)) {
            self.stored(false);
        }
    }

    /// Whether it took the message.
    fn tell_storage(&mut self, message: FromManager) -> bool {
        let mut cells = CELLS.iter();
        let storage = cells.position(|cell| cell.grants.contains(&Grant::SavedFiles));
        storage.is_some_and(|index| self.tell(index, message).is_ok())
    }

    pub fn stored(&mut self, is_done: bool) {
        match self.versions.asked.take() {
            Some(Asked::Works) if is_done => {
                log!("this version works and stays");
                self.versions.trial = None;
                // If it misses that, it hears it at its next start.
                self.tell_storage(FromManager::Trial(false));
                if let Some(version) = &mut self.info.version {
                    version.is_trial = false;
                }
                self.takeover_works();
                self.tell_updates(UpdateOrder::Works);
            }
            Some(Asked::Works) => {
                if let Some(trial) = &mut self.versions.trial {
                    trial.try_again(now());
                }
            }
            Some(Asked::Part) => self.part_stored(is_done),
            Some(Asked::Next) => self.choice_stored(is_done),
            Some(Asked::Back) | None => {}
        }
    }
}
