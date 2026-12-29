//! A camera that a person opened has two cells: one drives it, one shows its
//! picture. The first ends as soon as the second is gone, so nothing keeps the
//! camera on that nobody sees. A driver of the person drives its camera in its own
//! cell. It stays, but switches the camera off.

use alloc::vec::Vec;
use evolos_cell::{Handle, Spawn, api::Error, log};
use evolos_manager::manifest::{CAMERA, CELLS, VIEWS};
use evolos_protocol::{CellState, FromManager, Link, Service, VERSION, ViewKind};

use crate::{ENDPOINT, Manager, views::is_view};

impl Manager {
    /// The camera takes the place of a view, with the USB device there. The
    /// last camera goes off in any case. If the new one cannot start, the view
    /// notices because its channel closes.
    pub fn open_camera(&mut self, place: u8, device: Vec<u8>, channel: Option<Handle>) {
        self.end_driver(CAMERA);
        self.open_view(place, ViewKind::Camera, channel);
        let view = VIEWS + usize::from(place);
        if !is_view(view) || self.cells[view].handle.is_none() {
            return;
        }
        let mut loans = self.loans.iter();
        let own = loans.find(|(_, (_, lent))| *lent == device);
        let own = own.map(|(&index, _)| index);
        if let Err(error) = self.start_camera(view, device, own) {
            log!("cannot start {}: {error:?}", CELLS[CAMERA].name);
            self.end_driver(CAMERA);
        }
    }

    /// `own` is the cell of the driver that the person has for it.
    fn start_camera(
        &mut self,
        view: usize,
        device: Vec<u8>,
        own: Option<usize>,
    ) -> Result<(), Error> {
        let connect = |service| FromManager::Connect {
            service,
            version: VERSION,
        };
        let (camera, viewer) = Handle::channel()?;
        self.give(view, connect(Service::Camera), viewer, ENDPOINT)?;
        if let Some(own) = own {
            return self.give(own, connect(Service::Camera), camera, ENDPOINT);
        }
        let owner = self.report.owner(&device).ok_or(Error::BadArgument)?;
        let manifest = &CELLS[CAMERA];
        let (own, other) = Handle::channel()?;
        let cell = self.spawner.spawn(Spawn {
            name: manifest.name,
            image: self.modules.get(manifest.file).ok_or(Error::BadArgument)?,
            priority: manifest.priority,
            memory_limit: manifest.memory_limit,
            handles: [other].into(),
        })?;
        self.cells[CAMERA].handle = Some(cell);
        self.cells[CAMERA].link = Some(Link::new(own));
        let (port, driver) = Handle::channel()?;
        let lend = FromManager::Lend {
            place: device.clone(),
        };
        self.give(owner, lend, port, ENDPOINT)?;
        self.give(CAMERA, connect(Service::Usb), driver, ENDPOINT)?;
        self.give(CAMERA, connect(Service::Camera), camera, ENDPOINT)?;
        self.loans.insert(CAMERA, (owner, device));
        self.set_state(CAMERA, CellState::Running);
        Ok(())
    }
}
