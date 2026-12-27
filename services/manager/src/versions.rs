//! Other versions of EvolOS on the stick. The storage writes what this file
//! tells it, one request after the other.

use core::time::Duration;
use evolos_cell::{
    Handle, Registers,
    api::{Error, PowerAction, Rights},
    log, now, text,
};
use evolos_manager::{
    boot_info::BootInfo,
    manifest::{CELLS, Grant},
    trial::{Trial, Verdict},
};
use evolos_protocol::{FromManager, PIECE, StoreRequest};
use evolos_release::{Choice, Place};

use crate::{Manager, own_drivers::is_own_driver};

/// What the storage works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// The version on trial works.
    Works,
}

pub struct Versions {
    trial: Option<Trial>,
    asked: Option<Asked>,
    /// For the storage, which can only read it.
    window: Option<(Handle, Registers<'static>)>,
}

impl Versions {
    pub fn new(info: &BootInfo, list: Option<&Handle>) -> Versions {
        let list = list.and_then(|list| text(list).ok()).unwrap_or_default();
        let is_trial = info.version.is_some_and(|version| version.is_trial);
        if is_trial {
            log!("this version is on trial");
        }
        if let Some((_, name)) = &info.failed {
            log!("version {name} did not work");
        }
        Versions {
            trial: is_trial.then(|| Trial::new(&list, now())),
            asked: None,
            window: None,
        }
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
        if self.versions.asked.is_some() || self.switching_off.is_some() {
            return;
        }
        let Some(trial) = &mut self.versions.trial else {
            return;
        };
        let cells = CELLS.iter().zip(&self.cells).enumerate();
        let cells = cells
            .filter(|(index, _)| !is_own_driver(*index))
            .map(|(_, (manifest, cell))| (manifest.name, cell.state));
        match trial.look(cells, now()) {
            Some(Verdict::Works) => self.choose(Asked::Works, Choice::works),
            Some(Verdict::Fails) => {
                log!("this version does not work, so the one before it starts again");
                self.versions.trial = None;
                self.switch_off(PowerAction::Reboot);
            }
            None => {}
        }
    }

    fn choose(&mut self, asked: Asked, choice: impl Fn(Place) -> Choice) {
        let Some(version) = self.info.version else {
            return;
        };
        let request = StoreRequest::Choose {
            base: version.base,
            choice: choice(version.place).write(),
        };
        self.store(asked, request);
    }

    fn store(&mut self, asked: Asked, request: StoreRequest) {
        self.versions.asked = Some(asked);
        let mut cells = CELLS.iter();
        let storage = cells.position(|cell| cell.grants.contains(&Grant::SavedFiles));
        let message = FromManager::Store(request);
        if storage.is_none_or(|index| self.tell(index, message).is_err()) {
            self.stored(false);
        }
    }

    pub fn stored(&mut self, is_done: bool) {
        match self.versions.asked.take() {
            Some(Asked::Works) if is_done => {
                log!("this version works and stays");
                self.versions.trial = None;
                if let Some(version) = &mut self.info.version {
                    version.is_trial = false;
                }
            }
            Some(Asked::Works) => {
                if let Some(trial) = &mut self.versions.trial {
                    trial.try_again(now());
                }
            }
            None => {}
        }
    }
}
