//! A manager of the unit sees this screen, or a person here sees another one. The cell
//! `remote` sends a copy of this screen, and a view shows the other one. Both get their
//! channels only for one session: docs/adr/0073-operate-another-evolos.md

use evolos_cell::{Handle, Spawn, api::Error, log};
use evolos_manager::{
    manifest::{AROUND_REMOTE, CELLS, REMOTE},
    session::{self, Cells, Part},
};
use evolos_protocol::{CellState, FromManager, Link, Service, VERSION, What};

use crate::{ENDPOINT, Manager};

impl Manager {
    /// `ToManager::OpenRemote`. Starts the cell `remote` anew and gives it
    /// `Service::Session` with `devices`, `Service::PassedLine` with `network`, both with
    /// `RemoteSide::Shown`, and `Service::Show` with `display`, or `Service::Operate` to
    /// operate this computer as well, each with its other end.
    /// `devices` gets its end in any case. If something of it does not work, that one
    /// closes at once, and `devices` notices it.
    pub fn open_remote(&mut self, what: What) {
        if let Err(error) = session::open(self, what) {
            log!("cannot start {}: {error:?}", CELLS[REMOTE].name);
        }
    }

    /// `ToManager::CloseRemote`. The channels of the cell `remote` close with it, and
    /// `display` ends the copy because of that.
    pub fn close_remote(&mut self) {
        self.end_remote();
    }

    /// `ToManager::StopRemote`: a person at this computer stopped it. Tells `devices`
    /// with `FromManager::RemoteStopped`, and only then ends the cell. The other way
    /// round, `devices` could take the end of the cell for a fault. Without the cell, it
    /// tells nothing.
    pub fn stop_remote(&mut self) {
        session::stop(self);
    }

    /// The cell with this number has just ended. Without `display`, `network` or
    /// `devices`, the cell `remote` ends too. A view of `ViewKind::Remote` stays: it
    /// notices by itself and shows the last picture.
    pub fn end_remote_of(&mut self, index: usize) {
        if AROUND_REMOTE.contains(&CELLS[index].name) {
            self.end_remote();
        }
    }

    /// A view of `ViewKind::Remote` has just started in the cell with this number. It
    /// gets `Service::Session` with `devices` and `Service::PassedLine` with `network`,
    /// both with `RemoteSide::Looker`. The cell `remote` can run at the same time.
    /// After an error, the view ends.
    pub fn connect_afar(&mut self, index: usize) -> Result<(), Error> {
        session::look(self, index)
    }
}

fn number(part: Part) -> usize {
    let name = match part {
        Part::Display => "display",
        Part::Network => "network",
        Part::Devices => "devices",
        Part::Remote => return REMOTE,
        Part::View(index) => return index,
    };
    let mut cells = CELLS.iter();
    let found = cells.position(|cell| cell.name == name);
    found.expect("checked by a test")
}

impl Cells for Manager {
    type Channel = Handle;

    fn channel(&mut self) -> Result<(Handle, Handle), Error> {
        Handle::channel()
    }

    fn connect(&mut self, cell: Part, service: Service, channel: Handle) -> Result<(), Error> {
        let version = VERSION;
        let message = FromManager::Connect { service, version };
        self.give(number(cell), message, channel, ENDPOINT)
    }

    fn start_remote(&mut self) -> Result<(), Error> {
        // Before the power goes, nothing new begins.
        if self.switching_off.is_some() {
            return Err(Error::Closed);
        }
        let manifest = &CELLS[REMOTE];
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: manifest.name,
            image: self.modules.get(manifest.file).ok_or(Error::BadArgument)?,
            priority: manifest.priority,
            memory_limit: manifest.memory_limit,
            handles: [other].into(),
        })?;
        self.cells[REMOTE].handle = Some(cell);
        self.cells[REMOTE].link = Some(Link::new(own));
        self.set_state(REMOTE, CellState::Running);
        Ok(())
    }

    fn end_remote(&mut self) {
        if self.cells[REMOTE].handle.is_some() {
            self.end_driver(REMOTE);
        }
    }

    /// One that has just ended by itself said so to `devices`.
    fn is_remote_running(&self) -> bool {
        let cell = self.cells[REMOTE].handle.as_ref();
        cell.is_some_and(|cell| cell.ending() == Ok(None))
    }

    fn tell_stopped(&mut self) {
        let _ = self.tell(number(Part::Devices), FromManager::RemoteStopped);
    }
}
