//! Starts and ends the cells of a part that a person installs or removes, and tells the
//! chat how large it is.

use evolos_cell::{Handle, api::Error, log, now};
use evolos_manager::{
    installed::{Step, cells_of, step},
    manifest::CELLS,
    policy::Policy,
};
use evolos_protocol::{CellState, FromManager, SystemPart};
use evolos_system_parts::{Ending, about, choices};

use crate::Manager;

impl Manager {
    /// `ToManager::Part`.
    pub fn set_part(&mut self, part: SystemPart, is_here: bool) {
        for index in cells_of(part) {
            let cell = &self.cells[index];
            let Some(step) = step(cell.state, cell.handle.is_some(), is_here) else {
                continue;
            };
            let name = CELLS[index].name;
            match step {
                Step::Start | Step::StartAfterEnd => {
                    log!("{name} is installed");
                    let cell = &mut self.cells[index];
                    // How often it crashed before says nothing any more.
                    cell.crashes = Policy::CRASHES;
                    cell.ended_by_request = step == Step::StartAfterEnd;
                    cell.due = (step == Step::Start).then(now);
                    self.set_state(index, CellState::Restarting);
                }
                Step::End => {
                    log!("{name} is removed");
                    self.end_removed(index, part);
                }
            }
        }
    }

    /// The cell ends, and [`Manager::check_ending`] sees that nobody wants it back.
    fn end_removed(&mut self, index: usize, part: SystemPart) {
        self.cells[index].due = None;
        self.set_state(index, CellState::NotInstalled);
        match about(part).choice.as_ref().map(|choice| choice.ending) {
            Some(Ending::AtOnce) | None => {
                if let Some(cell) = &self.cells[index].handle {
                    let _ = cell.kill();
                }
            }
        }
    }

    pub fn tell_sizes(&mut self, index: usize) -> Result<(), Error> {
        for (about, _) in choices() {
            let part = about.part;
            let bytes = about.files.iter().map(|file| self.bytes_of(file)).sum();
            self.tell(index, FromManager::PartSize { part, bytes })?;
        }
        Ok(())
    }

    /// As the signed list says it. A build that nobody signed has only the file.
    fn bytes_of(&self, file: &str) -> u64 {
        let listed = self.updating.bytes_of(file);
        let loaded = || self.modules.get(file).and_then(|it| Handle::size(it).ok());
        listed.or_else(loaded).unwrap_or(0)
    }
}
