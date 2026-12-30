//! Joins Wi-Fi networks. It only gets random numbers: the driver holds the
//! card, and the network service what is sent through it.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, ROUND, RadioEvent, RadioRequest, Service, ToManager, VERSION,
    WifiEvent, WifiKeysEvent, WifiKeysRequest, WifiRequest, WifiState,
};
use evolos_wifi::{Input, Output, Wifi};

evolos_cell::main!(main, heap: 16 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    wifi: Wifi,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<WifiEvent, WifiRequest>>,
    keys: Option<Link<WifiKeysRequest, WifiKeysEvent>>,
    driver: Option<Link<RadioRequest, RadioEvent>>,
}

fn main() {
    let mut cell = Cell {
        wifi: Wifi::new(evolos_random::fill),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        keys: None,
        driver: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_keys();
        cell.serve_chat();
        cell.serve_driver();
        cell.follow();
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
            if let FromManager::Random(seed) = message {
                evolos_random::use_seed(seed);
                continue;
            }
            if message == FromManager::KeepWifi {
                self.wifi.handle(Input::BeforeRestart, now());
                continue;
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
                Service::Wifi => {
                    self.chat = Some(Link::new(channel));
                    self.wifi.handle(Input::PersonConnected, now());
                }
                Service::WifiKeys => {
                    self.keys = Some(Link::new(channel));
                    self.wifi.handle(Input::KeysConnected, now());
                }
                Service::Radio => {
                    self.lose_driver();
                    self.driver = Some(Link::new(channel));
                }
                _ => {}
            }
        }
    }

    fn serve_keys(&mut self) {
        self.keys.take_if(|keys| keys.flush().is_err());
        for _ in 0..ROUND {
            match self.keys.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.wifi.handle(Input::Keys(event), now()),
                Some(Err(_)) => self.keys = None,
                _ => break,
            }
        }
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        for _ in 0..ROUND {
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => self.wifi.handle(Input::Person(request), now()),
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn serve_driver(&mut self) {
        if self.driver.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_driver();
        }
        for _ in 0..ROUND {
            match self.driver.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.wifi.handle(Input::Radio(event), now()),
                Some(Err(_)) => self.lose_driver(),
                _ => break,
            }
        }
    }

    fn lose_driver(&mut self) {
        if self.driver.take().is_some() {
            self.wifi.handle(Input::RadioLost, now());
        }
    }

    fn follow(&mut self) {
        for output in self.wifi.go_on(now()) {
            let is_heard = match output {
                Output::Person(event) => {
                    note(&event);
                    self.chat.as_mut().map(|it| it.send(&event))
                }
                Output::Keys(request) => self.keys.as_mut().map(|it| it.send(&request)),
                Output::Radio(request) => self.driver.as_mut().map(|it| it.send(&request)),
            };
            if is_heard.is_some_and(|result| result.is_err()) {
                log!("a message was lost");
            }
        }
    }

    fn sleep(&self) {
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.keys.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().map(Link::handle));
        handles.extend(self.driver.as_ref().map(Link::handle));
        let is_behind = self.chat.as_ref().is_some_and(Link::is_behind)
            || self.keys.as_ref().is_some_and(Link::is_behind)
            || self.driver.as_ref().is_some_and(Link::is_behind);
        let limit = match is_behind {
            true => Some(RETRY),
            false => self.wifi.until().map(|it| it.saturating_sub(now())),
        };
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// The names of networks say where somebody lives, so the log has none.
fn note(event: &WifiEvent) {
    let WifiEvent::State { state, .. } = event else {
        return;
    };
    match state {
        WifiState::NoCard => log!("no Wi-Fi card"),
        WifiState::Broken(why) => log!("the Wi-Fi card does not work: {why}"),
        WifiState::Idle => log!("Wi-Fi is ready"),
        WifiState::Joining(_) => log!("joining a network"),
        WifiState::Joined { safety, .. } => log!("joined a network with {safety:?}"),
        WifiState::Failed { problem, .. } => log!("cannot join: {problem:?}"),
    }
}
