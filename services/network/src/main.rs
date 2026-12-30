//! The network: talks to the drivers of all cards, tells the chat how far the ways
//! into the internet work, connects the picker with models the user chose, the
//! devices cell with devices and other managers at home, the fetcher and the
//! clock with a few servers in the internet, and the cell for web pages with the
//! sites a person agreed to.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, random, wait};
use evolos_network::{Allowed, LineId, Network, Passed, Side, Sites, is_known};
use evolos_protocol::{
    CardState, ConnectionEvent, ConnectionRequest, DeviceConnectionRequest, FrameEvent, FrameJoin,
    FrameRequest, FromManager, InternetRequest, Link, MANAGER, MAX_LINES, NetworkRequest,
    NetworkState, PassedEvent, PassedRequest, ROUND, Service, TimeServerEvent, TimeServerRequest,
    ToManager, UnitConnectionEvent, UnitConnectionRequest, VERSION, split_frame,
};

use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 12 << 20);

/// Frames are more urgent and more numerous than other messages.
const FRAMES_PER_ROUND: usize = 4 * ROUND;
const RETRY: Duration = Duration::from_millis(1);

struct Driver {
    /// No other driver had it before.
    number: u32,
    link: Link<FrameRequest, FrameEvent>,
    /// One for each of its cards.
    joins: [FrameJoin; MAX_LINES],
}

struct View {
    link: Link<Vec<NetworkState>, NetworkRequest>,
    /// What it knows already.
    told: Vec<NetworkState>,
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    drivers: Vec<Driver>,
    /// How many drivers there were.
    count: u32,
    network: Network,
    view: Option<View>,
    picker: Option<Link<ConnectionEvent, ConnectionRequest>>,
    devices: Option<Link<ConnectionEvent, DeviceConnectionRequest>>,
    units: Option<Link<UnitConnectionEvent, UnitConnectionRequest>>,
    /// Connections of units that small cells have now.
    passed: Passed<Link<PassedEvent, PassedRequest>>,
    fetcher: Option<Link<ConnectionEvent, InternetRequest>>,
    web: Option<Link<ConnectionEvent, InternetRequest>>,
    clock: Option<Link<TimeServerEvent, TimeServerRequest>>,
    /// What the clock knows already.
    told_online: bool,
    allowed: Allowed,
    sites: Sites,
}

fn main() {
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        drivers: Vec::new(),
        count: 0,
        network: Network::new(now()),
        view: None,
        picker: None,
        devices: None,
        units: None,
        passed: Passed::default(),
        fetcher: None,
        web: None,
        clock: None,
        told_online: false,
        allowed: Allowed::default(),
        sites: Sites::default(),
    };
    loop {
        cell.serve_manager();
        cell.read_drivers();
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
            cell.forget(Side::Units);
        }
        cell.passed.serve(&mut cell.network, now());
        let for_fetcher = match cell.network.is_internet_busy() {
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
            cell.network.forget_time();
        }
        cell.serve_drivers();
        cell.sleep();
    }
}

impl Driver {
    fn read(&mut self, network: &mut Network) -> Result<(), Error> {
        let driver = self.number;
        for _ in 0..FRAMES_PER_ROUND {
            let Some((event, _)) = self.link.receive()? else {
                break;
            };
            match event {
                FrameEvent::State(state) => {
                    let CardState { card, .. } = state;
                    if usize::from(card) < MAX_LINES {
                        network.set_card(LineId { driver, card }, &state, random(), now());
                    }
                }
                FrameEvent::Frame { card, part } => {
                    let join = self.joins.get_mut(usize::from(card));
                    if let Some(frame) = join.and_then(|join| join.add(part)) {
                        network.receive(LineId { driver, card }, frame);
                    }
                }
                FrameEvent::Fault {
                    card,
                    vendor,
                    device,
                    reason,
                } => network.fail(LineId { driver, card }, Some((vendor, device)), &reason),
            }
        }
        Ok(())
    }

    fn write(&mut self, frames: &[(LineId, Vec<u8>)]) -> Result<(), Error> {
        self.link.flush()?;
        let own = frames.iter().filter(|(id, _)| id.driver == self.number);
        for (LineId { card, .. }, frame) in own {
            for part in split_frame(frame) {
                match self.link.send(&FrameRequest::Frame { card: *card, part }) {
                    // Lost frames are normal in networks. They are sent again.
                    Err(Error::Full) => break,
                    result => result?,
                }
            }
        }
        Ok(())
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        while let Some((message, handle)) = self.manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::NetworkCards(cards), _) => self.network.set_cards(cards),
                (FromManager::Connect { service, version }, Some(channel))
                    if version == VERSION =>
                {
                    match service {
                        Service::Frames => {
                            self.drivers.push(Driver {
                                number: self.count,
                                link: Link::new(channel),
                                joins: Default::default(),
                            });
                            self.count += 1;
                        }
                        Service::Network => {
                            // Whoever asked the user is gone, and so is the answer.
                            self.allowed = Allowed::default();
                            self.sites = Sites::default();
                            self.view = Some(View {
                                link: Link::new(channel),
                                told: Vec::new(),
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
                            self.forget(Side::Units);
                            self.units = Some(Link::new(channel));
                        }
                        Service::PassedLine(side) => {
                            self.passed.connected(side, Link::new(channel));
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
                            self.network.forget_time();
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

    fn read_drivers(&mut self) {
        let network = &mut self.network;
        self.drivers.retain_mut(|driver| {
            let is_there = driver.read(network).is_ok();
            if !is_there {
                network.remove_driver(driver.number, now());
            }
            is_there
        });
    }

    /// Does what is due and sends the frames for it.
    fn serve_drivers(&mut self) {
        let network = &mut self.network;
        network.poll(now());
        let frames = network.take_frames();
        self.drivers.retain_mut(|driver| {
            let is_there = driver.write(&frames).is_ok();
            if !is_there {
                network.remove_driver(driver.number, now());
            }
            is_there
        });
    }

    /// Ends the connections of a cell that is gone. Without a cell that knows the
    /// unit, no port is open.
    fn forget(&mut self, side: Side) {
        self.network.disconnect(side);
        self.network.take_events(side, usize::MAX);
    }

    fn serve_picker(&mut self, requests: Vec<ConnectionRequest>) -> Result<(), Error> {
        let Some(link) = &mut self.picker else {
            return Ok(());
        };
        let network = &mut self.network;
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
        let network = &mut self.network;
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
        let network = &mut self.network;
        for request in requests {
            match request {
                UnitConnectionRequest::Announce(unit) => {
                    log!("others can connect: {}", unit.is_some());
                    network.announce(unit, now());
                }
                UnitConnectionRequest::Find => network.find_units(now()),
                UnitConnectionRequest::Open { id, to } => network.open_unit(id, to, now()),
                UnitConnectionRequest::Send { id, data } => network.send(Side::Units, id, data),
                UnitConnectionRequest::Close { id } => network.close(Side::Units, id),
                UnitConnectionRequest::Listen(is_wanted) => {
                    log!("members can call: {is_wanted}");
                    network.listen(is_wanted);
                }
                UnitConnectionRequest::Pass { id } => self.passed.pass(id, network, now()),
            }
        }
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
        let network = &mut self.network;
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
        let is_online = self.network.is_online();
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
        let network = &mut self.network;
        for TimeServerRequest::Ask { server, packet } in requests {
            network.ask_time(server, packet, now());
        }
        network.poll(now());
        for event in network.take_times() {
            link.send(&event)?;
        }
        Ok(())
    }

    fn serve_view(&mut self) -> Result<(), Error> {
        let states = self.network.states(now());
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        for _ in 0..ROUND {
            let Some((request, _)) = view.link.receive()? else {
                break;
            };
            match request {
                NetworkRequest::Check => self.network.check(now()),
                NetworkRequest::Set { addressing, card } if addressing.is_usable() => {
                    self.network.set(addressing, card, now());
                }
                NetworkRequest::Set { .. } => log!("ignored settings that cannot work"),
                NetworkRequest::Allow(server) => self.allowed.add(server),
                NetworkRequest::AllowSite(site) => self.sites.add(site),
                NetworkRequest::ForgetSites => self.sites = Sites::default(),
                NetworkRequest::Search => self.network.search(now()),
            }
        }
        view.link.flush()?;
        if view.told != states {
            match view.link.send(&states) {
                Ok(()) => {
                    report(&view.told, &states);
                    view.told = states;
                }
                Err(Error::Full) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn sleep(&mut self) {
        let mut limit = self.network.time_to_wait(now());
        let mut handles = alloc::vec![self.manager.handle()];
        for driver in &self.drivers {
            handles.push(driver.link.handle());
            if driver.link.is_behind() {
                limit = limit.min(RETRY);
            }
        }
        if let Some(view) = &self.view {
            handles.push(view.link.handle());
            if view.link.is_behind() || view.told != self.network.states(now()) {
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
        handles.extend(
            self.passed
                .speakers(&mut self.network)
                .into_iter()
                .map(Link::handle),
        );
        if self.passed.is_behind() {
            limit = limit.min(RETRY);
        }
        if let Some(until) = self.passed.deadline() {
            limit = limit.min(until.saturating_sub(now()));
        }
        if let Some(fetcher) = &self.fetcher {
            // Its messages wait until the servers took the last ones.
            if !self.network.is_internet_busy() {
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
            if clock.is_behind() || self.told_online != self.network.is_online() {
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

/// Writes down what changed. With a single line, its stage says everything.
fn report(before: &[NetworkState], after: &[NetworkState]) {
    let stage = |states: &[NetworkState]| states.first().map(|state| state.stage);
    if let Some(first) = after.first()
        && stage(before) != Some(first.stage)
    {
        log!("{:?}", first.stage);
    }
    if after.len() < 2 {
        return;
    }
    // The first line had no name as long as it was alone.
    let was_alone = before.len() < 2;
    for state in after {
        let is_same = |one: &&NetworkState| one.hardware_address == state.hardware_address;
        let is_new =
            was_alone || before.iter().find(is_same).map(|one| one.stage) != Some(state.stage);
        if let Some([.., a, b]) = state.hardware_address
            && is_new
        {
            log!("line {a:02x}:{b:02x}: {:?}", state.stage);
        }
    }
    let first = |states: &[NetworkState]| states.first().and_then(|one| one.hardware_address);
    if let Some([.., a, b]) = first(after)
        && first(before) != first(after)
    {
        log!("new connections prefer line {a:02x}:{b:02x}");
    }
}
