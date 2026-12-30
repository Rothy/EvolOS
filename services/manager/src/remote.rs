//! A manager of the unit sees this screen, or a person here sees another one. The cell
//! `remote` sends a copy of this screen, and a view shows the other one. Both get their
//! channels only for one session: docs/adr/0073-operate-another-evolos.md
//!
//! Nothing of it works yet: every function in here is called at its place and does
//! nothing.

use evolos_cell::{api::Error, log};

use crate::Manager;

impl Manager {
    /// `ToManager::OpenRemote`. Starts the cell `remote` anew and gives it
    /// `Service::Session` with `devices`, `Service::PassedLine` with `network`, both with
    /// `RemoteSide::Shown`, and `Service::Show` with `display`, each with its other end.
    /// `devices` gets its end in any case. If something of it does not work, that one
    /// closes at once, and `devices` notices it.
    pub fn open_remote(&mut self) {
        log!("this screen cannot be shown to others yet");
    }

    /// `ToManager::CloseRemote`. The channels of the cell `remote` close with it, and
    /// `display` ends the copy because of that.
    pub fn close_remote(&mut self) {}

    /// `ToManager::StopRemote`: a person at this computer stopped it. Tells `devices`
    /// with `FromManager::RemoteStopped`, and only then ends the cell. The other way
    /// round, `devices` could take the end of the cell for a fault. Without the cell, it
    /// tells nothing.
    pub fn stop_remote(&mut self) {}

    /// The cell with this number has just ended. Without `display`, `network` or
    /// `devices`, the cell `remote` ends too. A view of `ViewKind::Remote` stays: it
    /// notices by itself and shows the last picture.
    pub fn end_remote_of(&mut self, _index: usize) {}

    /// A view of `ViewKind::Remote` has just started in the cell with this number. It
    /// gets `Service::Session` with `devices` and `Service::PassedLine` with `network`,
    /// both with `RemoteSide::Looker`. The cell `remote` can run at the same time.
    /// After an error, the view ends.
    pub fn connect_afar(&mut self, _index: usize) -> Result<(), Error> {
        Err(Error::BadArgument)
    }
}
