//! Holds the keys for models on the internet and the passwords of Wi-Fi
//! networks. It only gets random numbers and the date, to write a new file: the
//! fetcher reaches the providers for it, `wifi` joins the networks and the
//! storage writes. `devices` gets the password of a Wi-Fi that a person let devices
//! have. Nobody else ever gets a key.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use argon2::Block;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_keys::{
    Input, Keys, Output,
    kdbx::{Memory, room},
};
use evolos_protocol::{
    CloudEvent, CloudPlace, CloudRequest, DeviceWifiEvent, DeviceWifiRequest, FromManager, Keeping,
    KeyFileEvent, KeyFileRequest, KeysEvent, KeysRequest, Link, MANAGER, ModelList, PostEvent,
    PostRequest, ROUND, Service, ToManager, VERSION, WifiKeysEvent, WifiKeysRequest,
};

evolos_cell::main!(main, heap: 16 << 20);

const RETRY: Duration = Duration::from_millis(1);

/// A cell cannot give memory back, so it keeps what it once got.
#[derive(Default)]
struct Kept(Vec<&'static mut [Block]>);

impl Memory for Kept {
    fn blocks(&mut self, count: usize) -> Option<&mut [Block]> {
        if self.0.iter().all(|blocks| blocks.len() < count) {
            let room = room(count);
            let memory = Handle::memory((room * size_of::<Block>()) as u64).ok()?;
            let start = memory.map(true).ok()?.cast::<Block>();
            // SAFETY: New memory that nobody else knows, mapped until the cell
            // ends. It begins with a page and is all zero.
            self.0
                .push(unsafe { core::slice::from_raw_parts_mut(start, room) });
        }
        let kept = self.0.iter_mut().find(|blocks| blocks.len() >= count)?;
        Some(&mut kept[..count])
    }
}

struct Cell {
    keys: Keys<Kept>,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<KeysEvent, KeysRequest>>,
    /// When the PC started, in seconds since 1970.
    started: Option<u64>,
    storage: Option<Link<KeyFileRequest, KeyFileEvent>>,
    picker: Option<Link<CloudEvent, CloudRequest>>,
    fetcher: Option<Link<PostRequest<CloudPlace>, PostEvent>>,
    wifi: Option<Link<WifiKeysEvent, WifiKeysRequest>>,
    devices: Option<Link<DeviceWifiEvent, DeviceWifiRequest>>,
}

fn main() {
    let mut cell = Cell {
        keys: Keys::new(Kept::default(), evolos_random::fill),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        started: None,
        storage: None,
        picker: None,
        fetcher: None,
        wifi: None,
        devices: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_chat();
        cell.serve_picker();
        cell.serve_fetcher();
        cell.serve_wifi();
        cell.serve_devices();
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
            match message {
                FromManager::Random(seed) => {
                    evolos_random::use_seed(seed);
                    continue;
                }
                FromManager::Date { seconds } => {
                    self.started = Some(seconds);
                    continue;
                }
                _ => {}
            }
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
                Service::Keys => {
                    self.chat = Some(Link::new(channel));
                    self.handle(Input::ChatConnected);
                }
                Service::KeyFile => {
                    self.storage = Some(Link::new(channel));
                    self.handle(Input::StorageConnected);
                }
                Service::CloudModels => {
                    self.picker = Some(Link::new(channel));
                    self.handle(Input::PickerConnected);
                }
                Service::CloudPosts => {
                    self.lose_fetcher();
                    self.fetcher = Some(Link::new(channel));
                    self.handle(Input::FetcherConnected);
                }
                Service::WifiKeys => {
                    self.wifi = Some(Link::new(channel));
                    self.handle(Input::WifiConnected);
                }
                Service::DeviceWifi => {
                    self.devices = Some(Link::new(channel));
                    self.handle(Input::DevicesConnected);
                }
                _ => {}
            }
        }
    }

    fn serve_storage(&mut self) {
        self.storage.take_if(|storage| storage.flush().is_err());
        // Its parts are smaller than the messages here are many.
        while let Some(result) = self.storage.as_mut().map(Link::receive) {
            match result {
                Ok(Some((event, _))) => self.handle(Input::File(event)),
                Ok(None) => break,
                Err(_) => self.storage = None,
            }
        }
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        if is_behind(&self.chat) {
            return;
        }
        match self.chat.as_mut().map(Link::receive) {
            Some(Ok(Some((request, _)))) => self.handle(Input::Chat(request)),
            Some(Err(_)) => self.chat = None,
            _ => {}
        }
    }

    fn serve_wifi(&mut self) {
        self.wifi.take_if(|wifi| wifi.flush().is_err());
        for _ in 0..ROUND {
            match self.wifi.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Wifi(request)),
                Some(Err(_)) => self.wifi = None,
                _ => break,
            }
        }
    }

    fn serve_devices(&mut self) {
        self.devices.take_if(|devices| devices.flush().is_err());
        for _ in 0..ROUND {
            match self.devices.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Devices(request)),
                Some(Err(_)) => self.devices = None,
                _ => break,
            }
        }
    }

    fn serve_picker(&mut self) {
        if self.picker.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_picker();
        }
        for _ in 0..ROUND {
            // The fetcher gets every part of a question.
            if is_behind(&self.fetcher) {
                break;
            }
            match self.picker.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.handle(Input::Picker(request)),
                Some(Err(_)) => self.lose_picker(),
                _ => break,
            }
        }
    }

    fn serve_fetcher(&mut self) {
        if self.fetcher.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_fetcher();
        }
        for _ in 0..ROUND {
            if is_behind(&self.picker) {
                break;
            }
            match self.fetcher.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.handle(Input::Fetcher(event)),
                Some(Err(_)) => self.lose_fetcher(),
                _ => break,
            }
        }
    }

    fn lose_picker(&mut self) {
        if self.picker.take().is_some() {
            self.handle(Input::PickerLost);
        }
    }

    fn lose_fetcher(&mut self) {
        if self.fetcher.take().is_some() {
            self.handle(Input::FetcherLost);
        }
    }

    fn handle(&mut self, input: Input) {
        self.keys.date = self.started.map(|started| started + now().as_secs());
        for output in self.keys.handle(input) {
            let is_heard = match output {
                Output::Chat(event) => {
                    note(&event);
                    self.chat.as_mut().map(|chat| chat.send(&event))
                }
                Output::Picker(event) => self.picker.as_mut().map(|it| it.send(&event)),
                Output::Fetcher(request) => self.fetcher.as_mut().map(|it| it.send(&request)),
                Output::Wifi(event) => self.wifi.as_mut().map(|it| it.send(&event)),
                Output::Storage(request) => self.storage.as_mut().map(|it| it.send(&request)),
                Output::Devices(event) => {
                    match event {
                        DeviceWifiEvent::Given { .. } => log!("device management gets a Wi-Fi"),
                        DeviceWifiEvent::NotGiven { .. } => {
                            log!("device management gets no Wi-Fi");
                        }
                    }
                    self.devices.as_mut().map(|it| it.send(&event))
                }
            };
            if is_heard.is_some_and(|result| result.is_err()) {
                log!("a message was lost");
            }
        }
    }

    fn sleep(&self) {
        let is_behind = [
            is_behind(&self.chat),
            is_behind(&self.picker),
            is_behind(&self.fetcher),
        ];
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.wifi.as_ref().map(Link::handle));
        handles.extend(self.devices.as_ref().map(Link::handle));
        let [chat, picker, fetcher] = is_behind;
        handles.extend(self.chat.as_ref().filter(|_| !chat).map(Link::handle));
        handles.extend(self.picker.as_ref().filter(|_| !fetcher).map(Link::handle));
        handles.extend(self.fetcher.as_ref().filter(|_| !picker).map(Link::handle));
        let is_late = is_behind.contains(&true)
            || self::is_behind(&self.wifi)
            || self::is_behind(&self.devices)
            || self::is_behind(&self.storage);
        let limit = is_late.then_some(RETRY);
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// The log says nothing about what is in the file.
fn note(event: &KeysEvent) {
    match event {
        KeysEvent::State(state) => log!("the keys are {state:?}"),
        KeysEvent::WrongPassphrase => log!("the passphrase is wrong"),
        KeysEvent::Proven => log!("the passphrase is right"),
        KeysEvent::Answered { cloud, status } => log!("{cloud:?} answers with {status}"),
        KeysEvent::List(ModelList::None)
        | KeysEvent::Keeping(Keeping::Nothing)
        | KeysEvent::Models(_)
        | KeysEvent::Networks { .. }
        | KeysEvent::Let { .. } => {}
        KeysEvent::Keeping(keeping) => log!("passwords of Wi-Fi networks: {keeping:?}"),
        KeysEvent::List(list) => log!("the models of the projects are {list:?}"),
    }
}

fn is_behind<Out, In>(link: &Option<Link<Out, In>>) -> bool
where
    Out: serde::Serialize,
    In: serde::de::DeserializeOwned,
{
    link.as_ref().is_some_and(Link::is_behind)
}
