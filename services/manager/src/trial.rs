//! Starts a driver that a model wrote. Its cell gets the program, one USB
//! device on loan and a way to the workshop, and nothing else.

use alloc::vec::Vec;
use evolos_cell::{Handle, Spawn, api::Error, api::Rights, log, now};
use evolos_manager::manifest::{CELLS, INTERPRETER, PROGRAM_MEMORY, TRIAL};
use evolos_protocol::{CellState, FromManager, Link, MAX_SOURCE, Service, VERSION};

use crate::{ENDPOINT, Manager};

/// The device on loan: the cell of its controller and its place there.
pub type Loan = (usize, Vec<u8>);

impl Manager {
    /// A person read this program and agreed. The last one ends in any case.
    pub fn try_driver(&mut self, place: Vec<u8>, program: Option<Handle>) {
        self.end_trial();
        if self.switching_off.is_some() {
            return;
        }
        if let Err(error) = self.start_trial(place, program) {
            log!("cannot try the driver: {error:?}");
            self.end_trial();
        }
    }

    fn start_trial(&mut self, place: Vec<u8>, program: Option<Handle>) -> Result<(), Error> {
        let program = program.ok_or(Error::BadArgument)?;
        let owner = self.report.owner(&place).ok_or(Error::BadArgument)?;
        let is_too_long = program.size()? > MAX_SOURCE as u64;
        let interpreter = self.modules.get(INTERPRETER);
        let image = interpreter.filter(|_| !is_too_long);
        let image = image.ok_or(Error::BadArgument)?;
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: CELLS[TRIAL].name,
            image,
            priority: CELLS[TRIAL].priority,
            memory_limit: PROGRAM_MEMORY,
            handles: [other].into(),
        })?;
        self.cells[TRIAL].handle = Some(cell);
        self.cells[TRIAL].link = Some(Link::new(own));
        self.connect(TRIAL)?;
        let (device, driver) = Handle::channel()?;
        let lend = FromManager::Lend {
            place: place.clone(),
        };
        self.give(owner, lend, device, ENDPOINT)?;
        let connect = FromManager::Connect {
            service: Service::Usb,
            version: VERSION,
        };
        self.give(TRIAL, connect, driver, ENDPOINT)?;
        // It may offer nothing. A keyboard could press the keys that agree.
        let provides = Vec::new();
        self.give(
            TRIAL,
            FromManager::Program { provides },
            program,
            Rights::READ,
        )?;
        self.loan = Some((owner, place));
        self.set_state(TRIAL, CellState::Running);
        Ok(())
    }

    pub fn end_trial(&mut self) {
        self.loan = None;
        self.cells[TRIAL].link = None;
        if let Some(cell) = self.cells[TRIAL].handle.take() {
            let _ = cell.kill();
            self.trial_ended();
        }
    }

    pub fn trial_ended(&mut self) {
        self.loan = None;
        self.cells[TRIAL].due = None;
        self.set_state(TRIAL, CellState::NotNeeded);
    }

    /// The driver has to go with its device.
    pub fn device_gone(&mut self, owner: usize, place: Vec<u8>) {
        self.report.detached(owner, &place, now());
        if self.loan == Some((owner, place)) {
            self.end_trial();
        }
    }
}
