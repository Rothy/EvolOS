use evolos_cell::{Handle, api::Error};

use crate::{FromManager, InputEvent, Link, MANAGER, Service, ToManager, VERSION, WindowEvent};

/// The part every driver of an input device has in common: its connections to
/// the manager and to the display.
pub struct InputDriver {
    manager: Link<ToManager, FromManager>,
    display: Option<Link<InputEvent, WindowEvent>>,
    devices: InputEvent,
    /// The display was too slow and missed events.
    lost: bool,
}

const NOTHING: InputEvent = InputEvent::Devices {
    keyboard: false,
    mouse: false,
};

impl Default for InputDriver {
    fn default() -> Self {
        InputDriver {
            manager: Link::new(Handle::given(MANAGER)),
            display: None,
            devices: NOTHING,
            lost: false,
        }
    }
}

impl InputDriver {
    /// To wait for the next message of the manager.
    pub fn handle(&self) -> &Handle {
        self.manager.handle()
    }

    /// Connects to the display when the manager says so, and returns every
    /// other message.
    pub fn next_grant(&mut self) -> Option<(FromManager, Option<Handle>)> {
        loop {
            match self.manager.receive().expect("the manager is gone")? {
                (
                    FromManager::Connect {
                        service: Service::Input,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    self.display = Some(Link::new(channel));
                    self.lost = false;
                    self.send(self.devices);
                }
                other => return Some(other),
            }
        }
    }

    pub fn set_devices(&mut self, keyboard: bool, mouse: bool) {
        let devices = InputEvent::Devices { keyboard, mouse };
        if devices != self.devices {
            self.devices = devices;
            self.send(devices);
        }
    }

    /// Events are lost while there is no display or while it is far behind.
    pub fn send(&mut self, event: InputEvent) {
        let Some(display) = self.display.as_mut().filter(|_| !self.lost) else {
            return;
        };
        match display.send(&event) {
            Ok(()) => {}
            Err(Error::Full) => self.lost = true,
            Err(_) => self.display = None,
        }
    }

    pub fn flush(&mut self) {
        let Some(display) = &mut self.display else {
            return;
        };
        if display.flush().is_err() {
            self.display = None;
        } else if self.lost && !display.is_behind() {
            // A key may have gone up unnoticed, so all of them go up.
            self.lost = false;
            self.send(NOTHING);
            self.send(self.devices);
        }
    }
}
