//! Holds the list of paired devices. It has no rights, and until it gets a
//! channel to the network, it cannot reach any of them.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_devices::{Devices, Input, OnStick, Output};
use evolos_protocol::{
    DeviceListEvent, DeviceListRequest, DevicesEvent, DevicesRequest, FromManager, Link, MANAGER,
    ROUND, Service, ToManager, VERSION,
};

evolos_cell::main!(main, heap: 24 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    devices: Devices,
    on_stick: OnStick,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<DevicesEvent, DevicesRequest>>,
    /// For the chat. A list of hundreds of devices is longer than a channel.
    events: VecDeque<DevicesEvent>,
    storage: Option<Link<DeviceListRequest, DeviceListEvent>>,
}

fn main() {
    let mut cell = Cell {
        devices: Devices::default(),
        on_stick: OnStick::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        events: VecDeque::new(),
        storage: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_chat();
        cell.handle(Input::Nothing);
        cell.save();
        cell.tell_chat();
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            let (
                FromManager::Connect {
                    service,
                    version: VERSION,
                },
                Some(channel),
            ) = (message, handle)
            else {
                continue;
            };
            match service {
                Service::Devices => {
                    self.chat = Some(Link::new(channel));
                    self.show_all();
                }
                Service::DeviceList => {
                    self.storage = Some(Link::new(channel));
                    self.on_stick.storage_connected();
                }
                _ => {}
            }
        }
    }

    fn serve_storage(&mut self) {
        for _ in 0..ROUND {
            match self.storage.as_mut().map(Link::receive) {
                Some(Ok(Some((DeviceListEvent::Content { data, last }, _)))) => {
                    match self.on_stick.receive(&data, last, &mut self.devices) {
                        Ok(true) => {
                            log!("found {} devices", self.devices.count());
                            self.show_all();
                        }
                        Ok(false) => {}
                        Err(_) => log!("the list on the stick cannot be read and stays as it is"),
                    }
                }
                Some(Ok(Some((DeviceListEvent::Saving(saving), _)))) => log!("saving: {saving:?}"),
                Some(Err(_)) => self.storage = None,
                _ => break,
            }
        }
    }

    /// The next request waits until the chat has all answers.
    fn serve_chat(&mut self) {
        for _ in 0..ROUND {
            if !self.events.is_empty() {
                break;
            }
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => {
                    self.handle(Input::Chat(request));
                    self.on_stick.changed();
                    self.tell_chat();
                }
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn show_all(&mut self) {
        self.events.clear();
        self.handle(Input::ChatConnected);
    }

    fn handle(&mut self, input: Input) {
        for output in self.devices.handle(input, now()) {
            match output {
                Output::Chat(event) => self.events.push_back(event),
                // No device can be connected yet.
                Output::Send { .. } | Output::Disconnect(_) => {}
            }
        }
    }

    fn tell_chat(&mut self) {
        let Some(chat) = &mut self.chat else {
            self.events.clear();
            return;
        };
        let mut result = chat.flush();
        while result.is_ok()
            && !chat.is_behind()
            && let Some(event) = self.events.pop_front()
        {
            result = chat.send(&event);
        }
        if result.is_err() {
            self.chat = None;
        }
    }

    fn save(&mut self) {
        let Some(storage) = &mut self.storage else {
            return;
        };
        let mut result = storage.flush();
        while result.is_ok()
            && !storage.is_behind()
            && let Some(request) = self.on_stick.next_request(&self.devices)
        {
            result = storage.send(&request);
        }
        if result.is_err() {
            self.storage = None;
        }
    }

    fn sleep(&self) {
        let is_telling = self.chat.as_ref().is_some_and(Link::is_behind);
        let is_saving = self.storage.as_ref().is_some_and(Link::is_behind);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        let limit = if is_telling || is_saving {
            Some(RETRY)
        } else {
            let deadline = self.devices.deadline();
            deadline.map(|deadline| deadline.saturating_sub(now()))
        };
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
