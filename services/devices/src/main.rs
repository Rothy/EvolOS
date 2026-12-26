//! Holds the list of paired devices and finds out what is plugged in. It has no
//! rights, and until it gets a channel to the network, it cannot reach any
//! paired device.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_devices::{Devices, Input, OnStick, Output, Ports, Told};
use evolos_protocol::{
    DeviceListEvent, DeviceListRequest, DevicesEvent, DevicesRequest, FromManager, Link, MANAGER,
    PluggedState, ROUND, SerialEvent, SerialRequest, Service, ToManager, VERSION,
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
    ports: Ports,
    driver: Option<Link<SerialRequest, SerialEvent>>,
}

fn main() {
    let mut cell = Cell {
        devices: Devices::default(),
        on_stick: OnStick::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        events: VecDeque::new(),
        storage: None,
        ports: Ports::default(),
        driver: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_ports();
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
                Service::Serial => {
                    let told = self.ports.disconnected();
                    self.driver = Some(Link::new(channel));
                    self.tell(told);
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

    fn serve_ports(&mut self) {
        for _ in 0..ROUND {
            match self.driver.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let told = self.ports.event(event, now());
                    self.tell(told);
                }
                Some(Err(_)) => self.lose_driver(),
                _ => break,
            }
        }
        let told = self.ports.time(now());
        self.tell(told);
    }

    fn lose_driver(&mut self) {
        self.driver = None;
        let told = self.ports.disconnected();
        self.events.extend(told.chat);
    }

    fn tell(&mut self, told: Told) {
        for event in told.chat {
            if let DevicesEvent::Plugged(plugged) = &event {
                log_state(plugged.port, &plugged.state);
            }
            self.events.push_back(event);
        }
        let Some(driver) = &mut self.driver else {
            return;
        };
        let mut requests = told.driver.iter();
        if driver.flush().is_err() || requests.any(|request| driver.send(request).is_err()) {
            self.lose_driver();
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
                    if let DevicesRequest::Look { port } = request {
                        let told = self.ports.look(port);
                        self.tell(told);
                    } else {
                        self.handle(Input::Chat(request));
                    }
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
        self.events.extend(self.ports.show_all());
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
        handles.extend(self.driver.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        let limit = if is_telling || is_saving {
            Some(RETRY)
        } else {
            let ports = self.ports.deadline(now());
            let deadline = self.devices.deadline().into_iter().chain(ports).min();
            deadline.map(|deadline| deadline.saturating_sub(now()))
        };
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// Without the names, because whatever is plugged in chose them.
fn log_state(port: u32, state: &PluggedState) {
    match state {
        PluggedState::Waiting => log!("port {port}: waits for a person"),
        PluggedState::Unsupported(what) => log!("port {port}: {what}"),
        PluggedState::Looking => log!("port {port}: looking"),
        PluggedState::Embedded { .. } => log!("port {port}: EvolOS Embedded"),
        PluggedState::OtherVersion => log!("port {port}: EvolOS Embedded in another version"),
        PluggedState::Board(board) if board.is_supported => {
            log!("port {port}: a chip for EvolOS Embedded: {}", board.chip);
        }
        PluggedState::Board(board) => log!("port {port}: another chip: {}", board.chip),
        PluggedState::Silent => log!("port {port}: silent"),
        PluggedState::Failed => log!("port {port}: failed"),
    }
}
