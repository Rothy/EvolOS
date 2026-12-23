//! The network: talks to the driver of the card and tells the chat how far the
//! way into the internet works.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, random, wait};
use evolos_network::{Network, card_in_use, without_driver};
use evolos_protocol::{
    Addressing, FrameEvent, FrameJoin, FrameRequest, FromManager, Link, MANAGER, NetworkCard,
    NetworkRequest, NetworkState, ROUND, Service, ToManager, VERSION, split_frame,
};

evolos_cell::main!(main, heap: 8 << 20);

/// Frames are more urgent and more numerous than other messages.
const FRAMES_PER_ROUND: usize = 4 * ROUND;
const RETRY: Duration = Duration::from_millis(20);

struct Driver {
    link: Link<FrameRequest, FrameEvent>,
    join: FrameJoin,
}

struct View {
    link: Link<NetworkState, NetworkRequest>,
    /// What it knows already.
    told: Option<NetworkState>,
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    cards: Vec<NetworkCard>,
    driver: Option<Driver>,
    view: Option<View>,
    network: Option<Network>,
    addressing: Addressing,
    without_driver_since: Duration,
    /// Why the last driver gave up.
    problem: Option<String>,
}

fn main() {
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        cards: Vec::new(),
        driver: None,
        view: None,
        network: None,
        addressing: Addressing::Automatic,
        without_driver_since: now(),
        problem: None,
    };
    loop {
        cell.serve_manager();
        if cell.serve_driver().is_err() {
            cell.driver = None;
            cell.network = None;
            cell.without_driver_since = now();
        }
        if cell.serve_view().is_err() {
            cell.view = None;
        }
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        while let Some((message, handle)) = self.manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::NetworkCards(cards), _) => self.cards = cards,
                (FromManager::Connect { service, version }, Some(channel))
                    if version == VERSION =>
                {
                    match service {
                        Service::Frames => {
                            self.network = None;
                            self.without_driver_since = now();
                            self.driver = Some(Driver {
                                link: Link::new(channel),
                                join: FrameJoin::default(),
                            });
                        }
                        Service::Network => {
                            self.view = Some(View {
                                link: Link::new(channel),
                                told: None,
                            });
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn serve_driver(&mut self) -> Result<(), Error> {
        let Some(Driver { link, join }) = &mut self.driver else {
            return Ok(());
        };
        for _ in 0..FRAMES_PER_ROUND {
            let time = now();
            match link.receive()? {
                None => break,
                Some((FrameEvent::State { address, cable }, _)) => {
                    let addressing = self.addressing;
                    self.problem = None;
                    self.network
                        .get_or_insert_with(|| Network::new(address, addressing, random(), time))
                        .set_cable(cable, time);
                }
                Some((FrameEvent::Frame(part), _)) => {
                    if let (Some(frame), Some(network)) = (join.add(part), &mut self.network) {
                        network.receive(frame);
                    }
                }
                Some((FrameEvent::Fault(reason), _)) => {
                    self.problem = Some(reason);
                    self.network = None;
                }
            }
        }
        link.flush()?;
        let Some(network) = &mut self.network else {
            return Ok(());
        };
        network.poll(now());
        for frame in network.take_frames() {
            for part in split_frame(&frame) {
                match link.send(&FrameRequest::Frame(part)) {
                    // Lost frames are normal in networks. They are sent again.
                    Err(Error::Full) => break,
                    result => result?,
                }
            }
        }
        Ok(())
    }

    fn state(&self) -> NetworkState {
        let time = now();
        match &self.network {
            Some(network) => network.state(card_in_use(&self.cards), time),
            None => {
                let waited = time.saturating_sub(self.without_driver_since);
                without_driver(&self.cards, waited, self.problem.as_deref())
            }
        }
    }

    fn serve_view(&mut self) -> Result<(), Error> {
        let state = self.state();
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        for _ in 0..ROUND {
            let Some((request, _)) = view.link.receive()? else {
                break;
            };
            match request {
                NetworkRequest::Check => {
                    if let Some(network) = &mut self.network {
                        network.check(now());
                    }
                }
                NetworkRequest::Set(addressing) if addressing.is_usable() => {
                    self.addressing = addressing;
                    if let Some(network) = &mut self.network {
                        network.set(addressing, now());
                    }
                }
                NetworkRequest::Set(_) => log!("ignored settings that cannot work"),
            }
        }
        view.link.flush()?;
        if view.told.as_ref() != Some(&state) {
            match view.link.send(&state) {
                Ok(()) => {
                    if view.told.as_ref().map(|told| told.stage) != Some(state.stage) {
                        log!("{:?}", state.stage);
                    }
                    view.told = Some(state);
                }
                Err(Error::Full) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn sleep(&mut self) {
        let mut limit = match &mut self.network {
            Some(network) => network.time_to_wait(now()),
            None => Duration::from_secs(1),
        };
        let mut handles = alloc::vec![self.manager.handle()];
        if let Some(driver) = &self.driver {
            handles.push(driver.link.handle());
            if driver.link.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(view) = &self.view {
            handles.push(view.link.handle());
            if view.link.is_behind() || view.told != Some(self.state()) {
                limit = limit.min(RETRY);
            }
        }
        match wait(&handles, Some(limit)) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}
