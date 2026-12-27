//! The list of all paired devices, and who gets which message.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
#[cfg(test)]
use evolos_device::Function;
use evolos_device::{Functions, PublicKey, Reply, Request};
use evolos_protocol::{DeviceProblem, DevicesEvent, DevicesRequest, MAX_DEVICES, MAX_FOLDERS, Tag};
#[cfg(test)]
use evolos_protocol::{Harm, Said};

use crate::{
    device::{Device, Outcome, Wish, is_name},
    saved::{SavedList, Unreadable},
    unit::Unit,
};

/// The connection proves the key before anything arrives here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    ChatConnected,
    Chat(DevicesRequest),
    Connected {
        device: PublicKey,
        address: SocketAddr,
    },
    Reply {
        device: PublicKey,
        number: u16,
        reply: Box<Reply>,
    },
    Lost(PublicKey),
    /// The connection ended, because another device needs its place.
    Left(PublicKey),
    /// No connection came about. With `is_refused`, somebody was there.
    Missed {
        device: PublicKey,
        is_refused: bool,
    },
    /// It is time to ask a connected device for its state.
    Look(PublicKey),
    /// Time has passed.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Chat(DevicesEvent),
    Send {
        device: PublicKey,
        number: u16,
        request: Box<Request>,
    },
    /// The connection to a removed device has to end.
    Disconnect(PublicKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAdded {
    /// There is no room for another one.
    Full,
    /// This device is in the list already.
    Known,
    /// It cannot be a name, or another device has it.
    Name,
}

#[derive(Default)]
pub struct Devices {
    all: Vec<Device>,
    /// The groups of tags that make folders, from the outside to the inside.
    folders: Vec<String>,
    /// With it, this EvolOS proves to devices who it is. Nobody else may see it.
    private_key: Option<[u8; 32]>,
    /// `None` until a person starts one.
    unit: Option<Unit>,
    /// Its page is open.
    watched: Option<PublicKey>,
}

impl Devices {
    /// Takes the list from the stick in place of this one. It stays as it is if
    /// the stick has something that this EvolOS does not understand, and then
    /// nothing may be saved over it.
    pub fn load(&mut self, data: &[u8]) -> Result<(), Unreadable> {
        let (saved, unit) = SavedList::read(data)?;
        let mut new = Devices {
            unit,
            private_key: saved.private_key,
            ..Devices::default()
        };
        for device in saved.devices {
            let is_new = new.all.iter().all(|other| other.key != device.key);
            if is_new && new.all.len() < MAX_DEVICES && new.is_free(&device.name, device.key) {
                new.all.push(Device::from_saved(device));
            }
        }
        new.sort_by(saved.folders);
        *self = new;
        Ok(())
    }

    pub fn private_key(&self) -> Option<[u8; 32]> {
        self.private_key
    }

    pub fn set_private_key(&mut self, key: [u8; 32]) {
        self.private_key = Some(key);
    }

    pub fn keys(&self) -> impl Iterator<Item = PublicKey> {
        self.all.iter().map(|device| device.key)
    }

    pub fn names(&self) -> Vec<(PublicKey, String)> {
        let all = self.all.iter();
        all.map(|device| (device.key, device.name.clone()))
            .collect()
    }

    /// Whether somebody waits for something from this device or looks at it.
    pub fn is_busy(&self, key: PublicKey) -> bool {
        let mut all = self.all.iter();
        self.watched == Some(key) || all.any(|device| device.key == key && device.is_busy())
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// Everything that has to survive a restart.
    pub fn save(&self) -> Vec<u8> {
        let list = SavedList {
            private_key: self.private_key,
            folders: self.folders.clone(),
            devices: self.all.iter().map(Device::to_saved).collect(),
        };
        list.write(self.unit.as_ref())
    }

    /// As if the device had reported these functions and a person had
    /// described each of them.
    #[cfg(test)]
    pub(crate) fn know(&mut self, key: PublicKey, functions: &[Function], about: &str) {
        let device = self.all.iter_mut().find(|device| device.key == key);
        let device = device.expect("a device");
        let mut saved = device.to_saved();
        let said = Said {
            about: about.into(),
            harm: Harm::Possible,
        };
        let functions = functions.iter().cloned();
        saved.functions = functions.map(|one| (one, said.clone())).collect();
        *device = Device::from_saved(saved);
    }

    /// Takes along the devices that are in the list. A unit that is there stays.
    pub fn start_unit(&mut self, name: &str, id: Option<[u8; 16]>) -> DevicesEvent {
        if self.unit.is_none() {
            self.unit = id.and_then(|id| Unit::start(name, id));
        }
        self.show_unit()
    }

    fn show_unit(&self) -> DevicesEvent {
        DevicesEvent::Unit(self.unit.as_ref().map(Unit::info))
    }

    fn sort_by(&mut self, folders: Vec<String>) -> bool {
        let is_group = |group: &String| {
            Tag {
                group: None,
                value: group.clone(),
            }
            .is_valid()
        };
        let is_fine = folders.len() <= MAX_FOLDERS && folders.iter().all(is_group);
        if is_fine {
            self.folders = folders;
        }
        is_fine
    }

    /// Adds a device after pairing. Nothing but its key makes it known.
    pub fn add(
        &mut self,
        key: PublicKey,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Vec<Output>, NotAdded> {
        if self.all.iter().any(|device| device.key == key) {
            return Err(NotAdded::Known);
        }
        if self.all.len() >= MAX_DEVICES {
            return Err(NotAdded::Full);
        }
        if !self.is_free(name, key) {
            return Err(NotAdded::Name);
        }
        let device = Device::new(key, name.into(), addresses);
        let events = device.show();
        self.all.push(device);
        Ok(events.into_iter().map(Output::Chat).collect())
    }

    /// Adds a device after pairing, or finds it again. The new addresses count.
    pub fn paired(
        &mut self,
        key: PublicKey,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Vec<Output>, NotAdded> {
        if !self.keys().any(|one| one == key) {
            return self.add(key, name, addresses);
        }
        if !self.is_free(name, key) {
            return Err(NotAdded::Name);
        }
        Ok(self.with(key, |device| {
            device.name = name.into();
            addresses
                .iter()
                .rev()
                .for_each(|one| device.reached_at(*one));
            shown()
        }))
    }

    /// Where to look for a device, the best address first.
    pub fn addresses(&self, key: PublicKey) -> &[SocketAddr] {
        let device = self.all.iter().find(|device| device.key == key);
        device.map_or(&[], Device::addresses)
    }

    /// When [`Input::Nothing`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        self.all.iter().filter_map(Device::deadline).min()
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        match input {
            Input::ChatConnected => {
                self.watch(None, now);
                let folders = DevicesEvent::Folders(self.folders.clone());
                let devices = self.all.iter().flat_map(Device::show);
                let events = [folders, self.show_unit()].into_iter().chain(devices);
                events.map(Output::Chat).collect()
            }
            Input::Chat(request) => self.request(request, now),
            Input::Connected { device, address } => {
                self.with(device, |device| device.connected(address, now))
            }
            Input::Reply {
                device,
                number,
                reply,
            } => self.with(device, |device| device.reply(number, *reply, now)),
            Input::Lost(device) => self.with(device, |device| device.lost(now)),
            Input::Left(device) => self.with(device, Device::left),
            Input::Missed { device, is_refused } => {
                self.with(device, |device| device.missed(is_refused))
            }
            Input::Look(device) => self.with(device, |device| device.look(now)),
            Input::Nothing => {
                let keys: Vec<PublicKey> = self.all.iter().map(|device| device.key).collect();
                let step = |key| self.with(key, |device| device.check_time(now));
                keys.into_iter().flat_map(step).collect()
            }
        }
    }

    fn request(&mut self, request: DevicesRequest, now: Duration) -> Vec<Output> {
        match request {
            // Belongs to what is plugged in, see `Ports`.
            DevicesRequest::Look { .. }
            | DevicesRequest::Pair { .. }
            | DevicesRequest::StopPairing
            // Needs random numbers, see `Center`.
            | DevicesRequest::StartUnit(_) => Vec::new(),
            DevicesRequest::RenameUnit(name) => {
                if let Some(unit) = &mut self.unit {
                    unit.rename(&name);
                }
                Vec::from([Output::Chat(self.show_unit())])
            }
            DevicesRequest::EndUnit => {
                self.unit = None;
                Vec::from([Output::Chat(self.show_unit())])
            }
            DevicesRequest::Read {
                id,
                device,
                function,
            } => self.wish(id, device, Wish::Read(function), now),
            DevicesRequest::Switch {
                id,
                device,
                function,
                on,
                agreed,
            } => {
                let wish = Wish::Switch {
                    function,
                    on,
                    agreed,
                };
                self.wish(id, device, wish, now)
            }
            DevicesRequest::Describe {
                id,
                device,
                functions,
            } => match Functions::from_slice(&functions) {
                Ok(functions) => self.wish(id, device, Wish::Describe(Box::new(functions)), now),
                Err(_) => failed(id, DeviceProblem::TooMany),
            },
            DevicesRequest::Allow { device, rights } => {
                self.with(device, |device| device.allow(rights, now))
            }
            DevicesRequest::Rename { device, name } => {
                if !self.is_free(&name, device) {
                    return Vec::new();
                }
                self.with(device, |device| {
                    device.name = name;
                    shown()
                })
            }
            DevicesRequest::Tag { device, tags } => self.with(device, |device| device.tag(tags)),
            DevicesRequest::Folders(folders) => {
                if !self.sort_by(folders) {
                    return Vec::new();
                }
                let folders = DevicesEvent::Folders(self.folders.clone());
                Vec::from([Output::Chat(folders)])
            }
            DevicesRequest::Say {
                device,
                function,
                said,
            } => self.with(device, |device| Outcome {
                is_changed: device.say(&function, said),
                ..Outcome::default()
            }),
            DevicesRequest::Accept { device, functions } => {
                self.with(device, |device| device.accept_seen(&functions, now))
            }
            DevicesRequest::Watch(device) => self.watch(device, now),
            DevicesRequest::Setup { id, device, setup } => {
                self.wish(id, device, Wish::Setup(setup), now)
            }
            DevicesRequest::Remove { device } => {
                if self.watched == Some(device) {
                    self.watched = None;
                }
                let Some(index) = self.all.iter().position(|one| one.key == device) else {
                    return Vec::new();
                };
                let events = self.all.remove(index).end().events;
                let mut outputs: Vec<Output> = events.into_iter().map(Output::Chat).collect();
                outputs.push(Output::Chat(DevicesEvent::Removed(device)));
                outputs.push(Output::Disconnect(device));
                outputs
            }
        }
    }

    fn watch(&mut self, key: Option<PublicKey>, now: Duration) -> Vec<Output> {
        if let Some(old) = self.watched.take() {
            self.with(old, |device| device.watch(false, now));
        }
        self.watched = key.filter(|key| self.keys().any(|one| one == *key));
        self.watched.map_or(Vec::new(), |key| {
            self.with(key, |device| device.watch(true, now))
        })
    }

    fn wish(&mut self, id: u32, key: PublicKey, wish: Wish, now: Duration) -> Vec<Output> {
        if self.all.iter().all(|device| device.key != key) {
            return failed(id, DeviceProblem::UnknownDevice);
        }
        self.with(key, |device| device.wish(id, wish, now))
    }

    /// An unknown device changes nothing.
    fn with(&mut self, key: PublicKey, step: impl FnOnce(&mut Device) -> Outcome) -> Vec<Output> {
        let Some(device) = self.all.iter_mut().find(|device| device.key == key) else {
            return Vec::new();
        };
        let outcome = step(device);
        // The new state comes first, so an answer never contradicts the list.
        let mut events = if outcome.is_changed {
            device.show()
        } else {
            Vec::new()
        };
        events.extend(outcome.events);
        let mut outputs: Vec<Output> = events.into_iter().map(Output::Chat).collect();
        outputs.extend(outcome.send.map(|(number, request)| Output::Send {
            device: key,
            number,
            request: Box::new(request),
        }));
        outputs
    }

    fn is_free(&self, name: &str, key: PublicKey) -> bool {
        let mut others = self.all.iter().filter(|device| device.key != key);
        is_name(name) && !others.any(|device| device.name.eq_ignore_ascii_case(name))
    }
}

fn shown() -> Outcome {
    Outcome {
        is_changed: true,
        ..Outcome::default()
    }
}

fn failed(id: u32, problem: DeviceProblem) -> Vec<Output> {
    Vec::from([Output::Chat(DevicesEvent::Failed { id, problem })])
}
