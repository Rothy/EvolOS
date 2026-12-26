//! Holds the list of paired devices and the key of this EvolOS, and talks to
//! them. It has no rights: the network carries its encrypted messages.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_devices::{Center, Effect};
use evolos_protocol::{
    ConnectionEvent, DeviceConnectionRequest, DeviceListEvent, DeviceListRequest, DevicesEvent,
    DevicesRequest, FromManager, Link, MANAGER, ROUND, Service, ToManager, VERSION,
};

evolos_cell::main!(main, heap: 24 << 20);

/// More would wait here for a chat that does not listen.
const MOST_EVENTS: usize = 64;
const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    center: Center,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<DevicesEvent, DevicesRequest>>,
    /// For the chat. A list of hundreds of devices is longer than a channel.
    events: VecDeque<DevicesEvent>,
    storage: Option<Link<DeviceListRequest, DeviceListEvent>>,
    network: Option<Link<DeviceConnectionRequest, ConnectionEvent>>,
}

fn main() {
    let mut cell = Cell {
        center: Center::new(|bytes| getrandom::fill(bytes).is_ok()),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        events: VecDeque::new(),
        storage: None,
        network: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_chat();
        cell.serve_network();
        let effects = cell.center.go_on(now());
        cell.follow(effects);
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
                    self.center.on_stick.storage_connected();
                }
                Service::DeviceConnections => {
                    self.network = Some(Link::new(channel));
                    let effects = self.center.network_connected(now());
                    self.follow(effects);
                }
                _ => {}
            }
        }
    }

    fn serve_storage(&mut self) {
        for _ in 0..ROUND {
            match self.storage.as_mut().map(Link::receive) {
                Some(Ok(Some((DeviceListEvent::Content { data, last }, _)))) => {
                    match self.center.loaded(&data, last) {
                        Ok(true) => {
                            log!("found {} devices", self.center.devices.count());
                            if !self.center.has_key() {
                                log!("this processor offers no secure random numbers");
                            }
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
                    let effects = self.center.chat(request, now());
                    self.follow(effects);
                    self.tell_chat();
                }
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn show_all(&mut self) {
        self.events.clear();
        let effects = self.center.chat_connected(now());
        self.follow(effects);
    }

    /// The next message waits until the chat has heard of the last one.
    fn serve_network(&mut self) {
        for _ in 0..ROUND {
            if self.events.len() >= MOST_EVENTS {
                break;
            }
            match self.network.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let effects = self.center.network(event, now());
                    self.follow(effects);
                }
                Some(Err(_)) => self.lose_network(),
                _ => break,
            }
        }
    }

    fn lose_network(&mut self) {
        self.network = None;
        let effects = self.center.network_lost(now());
        self.follow(effects);
    }

    fn follow(&mut self, effects: Vec<Effect>) {
        let mut is_lost = false;
        for effect in effects {
            match effect {
                Effect::Chat(event) => {
                    note(&event);
                    self.events.push_back(event);
                }
                Effect::Network(request) => {
                    let sent = self.network.as_mut().map(|network| network.send(&request));
                    is_lost |= matches!(sent, Some(Err(_)));
                }
            }
        }
        if is_lost && self.network.is_some() {
            self.lose_network();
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
            && let Some(request) = self.center.next_save()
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
        let is_sending = self.network.as_ref().is_some_and(Link::is_behind);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.network.as_ref().map(Link::handle));
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        let limit = if is_telling || is_saving || is_sending {
            Some(RETRY)
        } else {
            let deadline = self.center.deadline(now());
            deadline.map(|deadline| deadline.saturating_sub(now()))
        };
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// The log says nothing about what a person calls them.
fn note(event: &DevicesEvent) {
    match event {
        DevicesEvent::State { on, .. } => log!("measured {}", if *on { "on" } else { "off" }),
        DevicesEvent::Failed { problem, .. } => log!("failed: {problem:?}"),
        _ => {}
    }
}
