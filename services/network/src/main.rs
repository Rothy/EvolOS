//! The network: talks to the driver of the card, tells the chat how far the way
//! into the internet works, connects the picker with models the user chose, the
//! devices cell with devices and other managers at home, the fetcher and the
//! clock with a few servers in the internet, and the cell for web pages with the
//! sites a person agreed to.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, random, wait};
use evolos_network::{Allowed, Network, Side, Sites, card_in_use, is_known, without_driver};
use evolos_protocol::{
    Addressing, Announcement, ConnectionEvent, ConnectionRequest, DeviceConnectionRequest,
    FrameEvent, FrameJoin, FrameRequest, FromManager, InternetRequest, Link, MANAGER, NetworkCard,
    NetworkRequest, NetworkState, ROUND, Service, TimeServerEvent, TimeServerRequest, ToManager,
    UnitConnectionEvent, UnitConnectionRequest, VERSION, split_frame,
};

use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 8 << 20);

/// Frames are more urgent and more numerous than other messages.
const FRAMES_PER_ROUND: usize = 4 * ROUND;
const RETRY: Duration = Duration::from_millis(1);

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
    picker: Option<Link<ConnectionEvent, ConnectionRequest>>,
    devices: Option<Link<ConnectionEvent, DeviceConnectionRequest>>,
    units: Option<Link<UnitConnectionEvent, UnitConnectionRequest>>,
    /// Outlives a driver that has to start again.
    announced: Option<Announcement>,
    fetcher: Option<Link<ConnectionEvent, InternetRequest>>,
    web: Option<Link<ConnectionEvent, InternetRequest>>,
    clock: Option<Link<TimeServerEvent, TimeServerRequest>>,
    /// What the clock knows already.
    told_online: bool,
    allowed: Allowed,
    sites: Sites,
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
        picker: None,
        devices: None,
        units: None,
        announced: None,
        fetcher: None,
        web: None,
        clock: None,
        told_online: false,
        allowed: Allowed::default(),
        sites: Sites::default(),
        network: None,
        addressing: Addressing::Automatic,
        without_driver_since: now(),
        problem: None,
    };
    loop {
        cell.serve_manager();
        if cell.read_driver().is_err() {
            cell.lose_driver();
        }
        // The user allows a server before another cell hears of it, so whatever
        // that cell asked for until now has been allowed by the next step.
        let requests = read(&mut cell.picker);
        let for_web = read(&mut cell.web);
        if cell.serve_view().is_err() {
            cell.view = None;
        }
        if requests
            .and_then(|requests| cell.serve_picker(requests))
            .is_err()
        {
            cell.picker = None;
            cell.forget(Side::Home);
        }
        if cell.serve_devices().is_err() {
            cell.devices = None;
            cell.forget(Side::Devices);
        }
        if cell.serve_units().is_err() {
            cell.units = None;
            cell.forget_units();
        }
        let for_fetcher = match cell.is_internet_busy() {
            true => Ok(Vec::new()),
            false => read(&mut cell.fetcher),
        };
        if for_fetcher
            .and_then(|requests| cell.serve_internet(Side::Internet, requests))
            .is_err()
        {
            cell.fetcher = None;
            cell.forget(Side::Internet);
        }
        if for_web
            .and_then(|requests| cell.serve_internet(Side::Sites, requests))
            .is_err()
        {
            cell.web = None;
            cell.forget(Side::Sites);
        }
        if cell.serve_clock().is_err() {
            cell.clock = None;
            cell.forget_time();
        }
        if cell.serve_driver().is_err() {
            cell.lose_driver();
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
                            self.lose_network();
                            self.without_driver_since = now();
                            self.driver = Some(Driver {
                                link: Link::new(channel),
                                join: FrameJoin::default(),
                            });
                        }
                        Service::Network => {
                            // Whoever asked the user is gone, and so is the answer.
                            self.allowed = Allowed::default();
                            self.sites = Sites::default();
                            self.view = Some(View {
                                link: Link::new(channel),
                                told: None,
                            });
                        }
                        Service::Connections => {
                            self.forget(Side::Home);
                            self.picker = Some(Link::new(channel));
                        }
                        Service::DeviceConnections => {
                            self.forget(Side::Devices);
                            self.devices = Some(Link::new(channel));
                        }
                        Service::UnitConnections => {
                            self.forget_units();
                            self.units = Some(Link::new(channel));
                        }
                        Service::Internet => {
                            self.forget(Side::Internet);
                            self.fetcher = Some(Link::new(channel));
                        }
                        Service::Sites => {
                            self.forget(Side::Sites);
                            self.web = Some(Link::new(channel));
                        }
                        Service::TimeServers => {
                            self.forget_time();
                            self.told_online = false;
                            self.clock = Some(Link::new(channel));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn read_driver(&mut self) -> Result<(), Error> {
        let Some(Driver { link, join }) = &mut self.driver else {
            return Ok(());
        };
        for _ in 0..FRAMES_PER_ROUND {
            let time = now();
            match link.receive()? {
                None => break,
                Some((FrameEvent::State { address, cable }, _)) => {
                    let (addressing, announced) = (self.addressing, &self.announced);
                    self.problem = None;
                    let start = || {
                        let mut network = Network::new(address, addressing, random(), time);
                        network.announce(announced.clone(), time);
                        network
                    };
                    let network = self.network.get_or_insert_with(start);
                    network.set_cable(cable, time);
                }
                Some((FrameEvent::Frame(part), _)) => {
                    if let (Some(frame), Some(network)) = (join.add(part), &mut self.network) {
                        network.receive(frame);
                    }
                }
                Some((FrameEvent::Fault(reason), _)) => {
                    self.problem = Some(reason);
                    self.lose_network();
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Does what is due and sends the frames for it.
    fn serve_driver(&mut self) -> Result<(), Error> {
        let Some(Driver { link, .. }) = &mut self.driver else {
            return Ok(());
        };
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

    fn lose_driver(&mut self) {
        self.driver = None;
        self.lose_network();
        self.without_driver_since = now();
    }

    /// Ends the connections of a cell that is gone.
    fn forget(&mut self, side: Side) {
        if let Some(network) = &mut self.network {
            network.disconnect(side);
            network.take_events(side, usize::MAX);
        }
    }

    /// Without a cell that knows the unit, no port is open.
    fn forget_units(&mut self) {
        self.announced = None;
        if let Some(network) = &mut self.network {
            network.disconnect(Side::Units);
            network.take_unit_events(usize::MAX);
        }
    }

    fn forget_time(&mut self) {
        if let Some(network) = &mut self.network {
            network.forget_time();
        }
    }

    /// Tells the other cells that their connections are over.
    fn lose_network(&mut self) {
        let Some(mut network) = self.network.take() else {
            return;
        };
        for side in Side::ALL {
            network.disconnect(side);
        }
        tell(
            &mut self.picker,
            network.take_events(Side::Home, usize::MAX),
        );
        tell(
            &mut self.devices,
            network.take_events(Side::Devices, usize::MAX),
        );
        tell(
            &mut self.fetcher,
            network.take_events(Side::Internet, usize::MAX),
        );
        tell(&mut self.units, network.take_unit_events(usize::MAX));
        tell(&mut self.web, network.take_events(Side::Sites, usize::MAX));
    }

    fn serve_picker(&mut self, requests: Vec<ConnectionRequest>) -> Result<(), Error> {
        let Some(link) = &mut self.picker else {
            return Ok(());
        };
        let Some(network) = &mut self.network else {
            for request in requests {
                if let ConnectionRequest::Open { id, .. } = request {
                    link.send(&ConnectionEvent::Closed { id })?;
                }
            }
            return Ok(());
        };
        for request in requests {
            match request {
                ConnectionRequest::Open { id, to } => network.open(id, to, &self.allowed, now()),
                ConnectionRequest::Send { id, data } => network.send(Side::Home, id, data),
                ConnectionRequest::Close { id } => network.close(Side::Home, id),
            }
        }
        network.poll(now());
        while !link.is_behind() {
            let events = network.take_events(Side::Home, ROUND);
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    ConnectionEvent::Found(server) => {
                        log!("found a server at {server}");
                        self.allowed.add(server);
                    }
                    ConnectionEvent::Searched => log!("searched the network"),
                    _ => {}
                }
                link.send(&event)?;
            }
        }
        Ok(())
    }

    fn serve_devices(&mut self) -> Result<(), Error> {
        let requests = read(&mut self.devices)?;
        let Some(link) = &mut self.devices else {
            return Ok(());
        };
        let Some(network) = &mut self.network else {
            for request in requests {
                if let DeviceConnectionRequest::Open { id, .. } = request {
                    link.send(&ConnectionEvent::Offline { id })?;
                }
            }
            return Ok(());
        };
        for request in requests {
            match request {
                DeviceConnectionRequest::Open { id, to } => network.open_device(id, to, now()),
                DeviceConnectionRequest::Send { id, data } => {
                    network.send(Side::Devices, id, data);
                }
                DeviceConnectionRequest::Close { id } => network.close(Side::Devices, id),
            }
        }
        network.poll(now());
        while !link.is_behind() {
            let events = network.take_events(Side::Devices, ROUND);
            if events.is_empty() {
                break;
            }
            for event in events {
                link.send(&event)?;
            }
        }
        Ok(())
    }

    fn serve_units(&mut self) -> Result<(), Error> {
        let requests = read(&mut self.units)?;
        let Some(link) = &mut self.units else {
            return Ok(());
        };
        for request in requests {
            if let UnitConnectionRequest::Announce(unit) = &request {
                self.announced = unit.clone();
            }
            let Some(network) = &mut self.network else {
                match request {
                    UnitConnectionRequest::Open { id, .. } => {
                        let offline = ConnectionEvent::Offline { id };
                        link.send(&UnitConnectionEvent::Connection(offline))?;
                    }
                    UnitConnectionRequest::Find => link.send(&UnitConnectionEvent::Searched)?,
                    _ => {}
                }
                continue;
            };
            match request {
                UnitConnectionRequest::Announce(unit) => {
                    log!("others can connect: {}", unit.is_some());
                    network.announce(unit, now());
                }
                UnitConnectionRequest::Find => network.find_units(now()),
                UnitConnectionRequest::Open { id, to } => network.open_unit(id, to, now()),
                UnitConnectionRequest::Send { id, data } => network.send(Side::Units, id, data),
                UnitConnectionRequest::Close { id } => network.close(Side::Units, id),
            }
        }
        let Some(network) = &mut self.network else {
            return Ok(());
        };
        network.poll(now());
        while !link.is_behind() {
            let events = network.take_unit_events(ROUND);
            if events.is_empty() {
                break;
            }
            for event in events {
                link.send(&event)?;
            }
        }
        Ok(())
    }

    fn serve_internet(&mut self, side: Side, requests: Vec<InternetRequest>) -> Result<(), Error> {
        let link = match side {
            Side::Sites => &mut self.web,
            _ => &mut self.fetcher,
        };
        let Some(link) = link else {
            return Ok(());
        };
        let Some(network) = &mut self.network else {
            for request in requests {
                if let InternetRequest::Open { id, .. } = request {
                    link.send(&ConnectionEvent::Offline { id })?;
                }
            }
            return Ok(());
        };
        for request in requests {
            match request {
                InternetRequest::Open { id, server } if side == Side::Sites => {
                    if !self.sites.contains(&server) {
                        log!("refused a page from {server}");
                    }
                    network.open_site(id, &server, &self.sites, now());
                }
                InternetRequest::Open { id, server } => {
                    if !is_known(&server) {
                        log!("refused a connection to {server}");
                    }
                    network.open_internet(id, &server, now());
                }
                InternetRequest::Send { id, data } => network.send(side, id, data),
                InternetRequest::Close { id } => network.close(side, id),
            }
        }
        network.poll(now());
        while !link.is_behind() {
            let events = network.take_events(side, ROUND);
            if events.is_empty() {
                break;
            }
            for event in events {
                link.send(&event)?;
            }
        }
        Ok(())
    }

    fn serve_clock(&mut self) -> Result<(), Error> {
        let is_online = self.is_online();
        let requests = read(&mut self.clock)?;
        let Some(link) = &mut self.clock else {
            return Ok(());
        };
        if link.is_behind() {
            return Ok(());
        }
        if self.told_online != is_online {
            link.send(&TimeServerEvent::Online(is_online))?;
            self.told_online = is_online;
        }
        let Some(network) = &mut self.network else {
            return Ok(());
        };
        for TimeServerRequest::Ask { server, packet } in requests {
            network.ask_time(server, packet, now());
        }
        network.poll(now());
        for event in network.take_times() {
            link.send(&event)?;
        }
        Ok(())
    }

    fn is_internet_busy(&self) -> bool {
        let network = self.network.as_ref();
        network.is_some_and(Network::is_internet_busy)
    }

    fn is_online(&self) -> bool {
        self.network.as_ref().is_some_and(Network::is_online)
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
                NetworkRequest::Allow(server) => self.allowed.add(server),
                NetworkRequest::AllowSite(site) => self.sites.add(site),
                NetworkRequest::ForgetSites => self.sites = Sites::default(),
                NetworkRequest::Search => match (&mut self.network, &mut self.picker) {
                    (Some(network), _) => network.search(now()),
                    (None, Some(picker)) => {
                        let _ = picker.send(&ConnectionEvent::Searched);
                    }
                    _ => {}
                },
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
        if let Some(picker) = &self.picker {
            handles.push(picker.handle());
            if picker.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(devices) = &self.devices {
            handles.push(devices.handle());
            if devices.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(units) = &self.units {
            handles.push(units.handle());
            if units.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(fetcher) = &self.fetcher {
            // Its messages wait until the servers took the last ones.
            if !self.is_internet_busy() {
                handles.push(fetcher.handle());
            }
            if fetcher.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(web) = &self.web {
            handles.push(web.handle());
            if web.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(clock) = &self.clock {
            handles.push(clock.handle());
            if clock.is_behind() || self.told_online != self.is_online() {
                limit = limit.min(RETRY);
            }
        }
        match wait(&handles, Some(limit)) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// Requests of a cell. Whoever does not listen is not served.
fn read<S: Serialize, R: DeserializeOwned>(link: &mut Option<Link<S, R>>) -> Result<Vec<R>, Error> {
    let mut requests = Vec::new();
    if let Some(link) = link {
        link.flush()?;
        while requests.len() < ROUND && !link.is_behind() {
            let Some((request, _)) = link.receive()? else {
                break;
            };
            requests.push(request);
        }
    }
    Ok(requests)
}

fn tell<S: Serialize, R: DeserializeOwned>(link: &mut Option<Link<S, R>>, events: Vec<S>) {
    let is_lost = link
        .as_mut()
        .is_some_and(|link| events.iter().any(|event| link.send(event).is_err()));
    if is_lost {
        *link = None;
    }
}
