//! Starts drivers that a model wrote. The cell of each gets the program and one
//! USB device on loan, the one on trial also a way to the workshop.

use alloc::vec::Vec;
use evolos_cell::{Handle, Spawn, api::Error, api::Rights, log, now};
use evolos_manager::manifest::{CELLS, Grant, KEPT, TRIAL};
use evolos_protocol::{CellState, DRIVER_CELLS, FromManager, Link, MAX_SOURCE, Service, VERSION};

use crate::{ENDPOINT, Manager};

/// The device on loan: the cell of its controller and its place there.
pub type Loan = (usize, Vec<u8>);

/// Such a cell starts only with a program that a person approved.
pub fn is_own_driver(index: usize) -> bool {
    CELLS[index].grants.contains(&Grant::Loan)
}

/// The cell that the chat means by this number.
pub fn kept(number: u8) -> Option<usize> {
    let number = usize::from(number);
    (number < DRIVER_CELLS.len()).then_some(KEPT + number)
}

impl Manager {
    /// A person read this program and agreed. The last one in this cell and the
    /// last one with this device end in any case.
    pub fn run_driver(&mut self, index: usize, place: Vec<u8>, program: Option<Handle>) {
        self.end_driver(index);
        let mut loans = self.loans.iter();
        if let Some((&other, _)) = loans.find(|(_, (_, lent))| *lent == place) {
            self.end_driver(other);
        }
        if self.switching_off.is_some() {
            return;
        }
        if self.report.owner(&place).is_none() {
            // Told in any case, because the chat waits for an answer.
            return self.set_state(index, CellState::NotNeeded);
        }
        if let Err(error) = self.start_driver(index, place, program) {
            log!("cannot start {}: {error:?}", CELLS[index].name);
            self.end_driver(index);
            if index != TRIAL {
                self.set_state(index, CellState::Failed);
            }
        }
    }

    fn start_driver(
        &mut self,
        index: usize,
        place: Vec<u8>,
        program: Option<Handle>,
    ) -> Result<(), Error> {
        let program = program.ok_or(Error::BadArgument)?;
        let owner = self.report.owner(&place).ok_or(Error::BadArgument)?;
        let is_too_long = program.size()? > MAX_SOURCE as u64;
        let interpreter = self.modules.get(CELLS[index].file);
        let image = interpreter.filter(|_| !is_too_long);
        let image = image.ok_or(Error::BadArgument)?;
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: CELLS[index].name,
            image,
            priority: CELLS[index].priority,
            memory_limit: CELLS[index].memory_limit,
            handles: [other].into(),
        })?;
        self.cells[index].handle = Some(cell);
        self.cells[index].link = Some(Link::new(own));
        self.connect(index)?;
        let (device, driver) = Handle::channel()?;
        let lend = FromManager::Lend {
            place: place.clone(),
        };
        self.give(owner, lend, device, ENDPOINT)?;
        let connect = FromManager::Connect {
            service: Service::Usb,
            version: VERSION,
        };
        self.give(index, connect, driver, ENDPOINT)?;
        // It may offer nothing. A keyboard could press the keys that agree.
        let provides = Vec::new();
        self.give(
            index,
            FromManager::Program { provides },
            program,
            Rights::READ,
        )?;
        self.loans.insert(index, (owner, place));
        self.set_state(index, CellState::Running);
        Ok(())
    }

    pub fn end_driver(&mut self, index: usize) {
        self.cells[index].link = None;
        if let Some(cell) = self.cells[index].handle.take() {
            let _ = cell.kill();
        }
        self.driver_ended(index, CellState::NotNeeded);
    }

    pub fn driver_ended(&mut self, index: usize, state: CellState) {
        self.loans.remove(&index);
        self.cells[index].due = None;
        self.cells[index].ended_by_request = false;
        if self.cells[index].state != state {
            self.set_state(index, state);
        }
    }

    /// The driver has to go with its device.
    pub fn device_gone(&mut self, owner: usize, place: Vec<u8>) {
        self.report.detached(owner, &place, now());
        let loan = (owner, place);
        let mut loans = self.loans.iter();
        if let Some((&index, _)) = loans.find(|(_, other)| **other == loan) {
            self.end_driver(index);
        }
    }
}
