//! Opens disks inside the PC for writing: the one that EvolOS started from for
//! the storage service, and the one that a person chose for the installer.

use evolos_cell::{Handle, api::Error, log};
use evolos_manager::manifest::{CELLS, INNER_DISKS, INSTALLER, STORAGE};
use evolos_protocol::{CellState, ChosenDisk, FromManager, Service, VERSION};

use crate::{ENDPOINT, Manager};

impl Manager {
    /// EvolOS does not move, so only the first disk or the same one again.
    pub fn open_start(&mut self, chosen: ChosenDisk) {
        let files = self.info.saved_files.as_ref();
        if files.is_none_or(|files| files.partition.is_none()) {
            return;
        }
        let place = (chosen.name.clone(), chosen.bytes);
        if *self.start_disk.get_or_insert_with(|| place.clone()) != place {
            return log!("EvolOS did not start from this disk");
        }
        log!("{} is open for what you save", chosen.name);
        let _ = self.open_disk(chosen, STORAGE);
    }

    /// A person agreed to erase this disk.
    pub fn install(&mut self, chosen: ChosenDisk) {
        if self.switching_off.is_some() || self.is_installing() {
            return;
        }
        log!("a person chose {} for EvolOS", chosen.name);
        self.chosen_disk = Some(chosen);
    }

    /// The installer copies all versions, so none of them may change meanwhile.
    pub fn is_installing(&self) -> bool {
        self.chosen_disk.is_some() || self.cells[INSTALLER].handle.is_some()
    }

    /// Starts the installer once the last version is on its place and works.
    pub fn install_if_ready(&mut self) {
        let is_on_trial = self.versions.trial.is_some();
        if self.versions.is_busy() || is_on_trial || self.switching_off.is_some() {
            return;
        }
        let Some(chosen) = self.chosen_disk.take() else {
            return;
        };
        let started = self.start(INSTALLER);
        match started.and_then(|()| self.open_disk(chosen, INSTALLER)) {
            Ok(()) => self.set_state(INSTALLER, CellState::Running),
            Err(error) => {
                log!("cannot start {}: {error:?}", CELLS[INSTALLER].name);
                self.end_driver(INSTALLER);
                self.set_state(INSTALLER, CellState::Failed);
                self.go_on_after_installation();
            }
        }
    }

    pub fn go_on_after_installation(&mut self) {
        self.resume_update();
        self.ask_the_chat();
    }

    /// The driver closes the channel if it does not have exactly this disk.
    fn open_disk(&mut self, chosen: ChosenDisk, user: usize) -> Result<(), Error> {
        let (disk, theirs) = Handle::channel()?;
        self.give(INNER_DISKS, FromManager::OpenDisk(chosen), disk, ENDPOINT)?;
        let connect = FromManager::Connect {
            service: Service::Blocks,
            version: VERSION,
        };
        self.give(user, connect, theirs, ENDPOINT)
    }
}
