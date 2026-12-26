//! The list of all paired devices, and who gets which message.

use alloc::{boxed::Box, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Functions, PublicKey, Reply, Request};
use evolos_protocol::{DeviceProblem, DevicesEvent, DevicesRequest, MAX_DEVICES};

use crate::device::{Device, Outcome, Wish, is_name};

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
}

impl Devices {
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
                let events = self.all.iter().flat_map(Device::show);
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
            Input::Nothing => {
                let keys: Vec<PublicKey> = self.all.iter().map(|device| device.key).collect();
                let step = |key| self.with(key, |device| device.check_time(now));
                keys.into_iter().flat_map(step).collect()
            }
        }
    }

    fn request(&mut self, request: DevicesRequest, now: Duration) -> Vec<Output> {
        match request {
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
            DevicesRequest::Remove { device } => {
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
