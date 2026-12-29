//! Holds the list of paired devices and the key of this EvolOS, talks to them
//! and finds out what is plugged in. It only gets random numbers: the network carries its
//! encrypted messages, and the driver opens the ports.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_device::PublicKey;
use evolos_devices::{Center, Effect, Pairing, Ports, Progress, Queue, Told, Wanted, retry_after};
use evolos_protocol::{
    ConnectionEvent, Contact, ControlEvent, ControlRequest, DeviceConnectionRequest,
    DeviceListEvent, DeviceListRequest, DevicesEvent, DevicesRequest, FromManager, Joining, Link,
    MANAGER, PairingProblem, PluggedState, ROUND, SerialEvent, SerialRequest, Service, ToManager,
    UnitConnectionEvent, UnitConnectionRequest, VERSION,
};

evolos_cell::main!(main, heap: 24 << 20);

const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    center: Center,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<DevicesEvent, DevicesRequest>>,
    /// For the chat. A list of hundreds of devices is longer than a channel.
    events: Queue,
    storage: Option<Link<DeviceListRequest, DeviceListEvent>>,
    ports: Ports,
    /// One at a time, because a person is there for it.
    pairing: Option<Pairing>,
    driver: Option<Link<SerialRequest, SerialEvent>>,
    network: Option<Link<DeviceConnectionRequest, ConnectionEvent>>,
    /// To the network as well, for the other managers of the unit.
    units: Option<Link<UnitConnectionRequest, UnitConnectionEvent>>,
    /// To Automation. It gets nothing from the queue of the chat.
    control: Option<Link<ControlEvent, ControlRequest>>,
    /// Since when it does not read.
    control_behind: Option<Duration>,
}

fn main() {
    let mut cell = Cell {
        center: Center::new(evolos_random::fill),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        events: Queue::default(),
        storage: None,
        ports: Ports::default(),
        pairing: None,
        driver: None,
        network: None,
        units: None,
        control: None,
        control_behind: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_storage();
        cell.serve_ports();
        cell.serve_chat();
        cell.serve_network();
        cell.serve_units();
        cell.serve_control();
        let effects = cell.center.go_on(now());
        cell.follow(effects);
        cell.save();
        // Automation can turn out to be gone, and then its question has to go too.
        cell.tell_control();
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
            if let FromManager::Random(seed) = message {
                evolos_random::use_seed(seed);
                continue;
            }
            if let FromManager::Computer(computer) = message {
                self.center.set_version(computer.version);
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
                Service::Devices => {
                    self.chat = Some(Link::new(channel));
                    let effects = self.center.chat_connected(now());
                    self.show_all(effects);
                }
                Service::DeviceList => {
                    self.storage = Some(Link::new(channel));
                    self.center.storage_connected();
                }
                Service::DeviceConnections => {
                    self.network = Some(Link::new(channel));
                    let effects = self.center.network_connected(now());
                    self.follow(effects);
                }
                Service::UnitConnections => {
                    self.units = Some(Link::new(channel));
                    let effects = self.center.units_connected(now());
                    self.follow(effects);
                }
                Service::Control => {
                    log!("automation: connected");
                    self.control = Some(Link::new(channel));
                    self.control_behind = None;
                    let effects = self.center.control_connected();
                    self.follow(effects);
                }
                Service::Serial => {
                    self.lose_driver();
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
                    match self.center.loaded(&data, last) {
                        Ok(true) => {
                            log!("found {} devices", self.center.devices.count());
                            if !self.center.has_key() {
                                log!("this PC offers no secure random numbers");
                            }
                            let effects = self.center.show_all(now());
                            self.show_all(effects);
                        }
                        Ok(false) => {}
                        Err(_) => log!("the list on the stick cannot be read and stays as it is"),
                    }
                }
                Some(Ok(Some((DeviceListEvent::Saving(saving), _)))) => {
                    log!("saving: {saving:?}");
                    self.center.saved(saving);
                }
                Some(Ok(Some((
                    DeviceListEvent::Firmware {
                        chip,
                        start,
                        length,
                        data,
                    },
                    _,
                )))) => self.center.firmware(&chip, start, length, &data),
                Some(Ok(Some((DeviceListEvent::Automation { data, last }, _)))) => {
                    if self.center.automation_loaded(&data, last).is_err() {
                        log!("the state of automation cannot be read and stays as it is");
                    }
                }
                Some(Ok(Some((DeviceListEvent::SavingAutomation(saving), _)))) => {
                    self.center.automation_saved(saving);
                }
                Some(Ok(Some((DeviceListEvent::Unit { data, last }, _)))) => {
                    if self.center.unit_loaded(&data, last).is_err() {
                        log!("what this PC keeps about its unit cannot be read and stays as it is");
                    }
                }
                Some(Ok(Some((DeviceListEvent::SavingUnit(saving), _)))) => {
                    self.center.unit_saved(saving);
                }
                Some(Err(_)) => self.storage = None,
                _ => break,
            }
        }
    }

    fn serve_ports(&mut self) {
        for _ in 0..ROUND {
            match self.driver.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let port = port_of(&event);
                    let is_gone = matches!(event, SerialEvent::Gone { .. });
                    let pairing = self.pairing.as_mut();
                    let pairing = pairing.filter(|pairing| pairing.wanted.port == port);
                    let is_pairing = pairing.is_some();
                    let progress = pairing.map(|pairing| pairing.event(event.clone(), now()));
                    self.pair_on(progress);
                    if !is_pairing || is_gone {
                        let told = self.ports.event(event, now());
                        self.tell(told);
                    }
                }
                Some(Err(_)) => self.lose_driver(),
                _ => break,
            }
        }
        let progress = self.pairing.as_mut().map(|pairing| pairing.time(now()));
        self.pair_on(progress);
        let told = self.ports.time(now());
        self.tell(told);
    }

    fn pair(&mut self, wanted: Wanted) {
        let id = wanted.id;
        let is_free = self.pairing.is_none() && self.ports.can_pair(wanted.port);
        let devices = &self.center.devices;
        let publisher = devices.publisher();
        let publisher = publisher.map(|publisher| PublicKey(publisher.public()));
        let problem = match devices.lead_for_new().zip(publisher) {
            _ if self.center.devices.is_fixed() => PairingProblem::Passive,
            Some((lead, publisher)) if is_free => {
                let (pairing, open) = Pairing::new(wanted, lead, publisher, now());
                self.pairing = Some(pairing);
                self.tell(Told {
                    driver: Vec::from([open]),
                    ..Told::default()
                });
                return;
            }
            Some(_) => PairingProblem::Busy,
            None => PairingProblem::NoKey,
        };
        self.events.push(DevicesEvent::NotPaired { id, problem });
    }

    fn pair_on(&mut self, progress: Option<Progress>) {
        let (Some(progress), Some(pairing)) = (progress, &self.pairing) else {
            return;
        };
        let id = pairing.wanted.id;
        let step = progress.step.map(|step| DevicesEvent::Pairing { id, step });
        self.events.extend(step);
        if let Some(result) = progress.result {
            let name = pairing.wanted.name.clone();
            let result = result.and_then(|paired| {
                let effects = self.center.paired(&name, &paired)?;
                Ok((effects, paired.key))
            });
            self.pairing = None;
            match result {
                Ok((effects, device)) => {
                    log!("paired a device");
                    self.follow(effects);
                    self.events.push(DevicesEvent::Paired { id, device });
                }
                Err(problem) => {
                    log!("not paired: {problem:?}");
                    self.events.push(DevicesEvent::NotPaired { id, problem });
                }
            }
        }
        self.tell(Told {
            driver: progress.driver,
            ..Told::default()
        });
    }

    fn stop_pairing(&mut self) {
        if let Some(mut pairing) = self.pairing.take() {
            let driver = Vec::from([pairing.stop()]);
            self.tell(Told {
                driver,
                ..Told::default()
            });
        }
    }

    fn lose_driver(&mut self) {
        self.driver = None;
        if let Some(pairing) = self.pairing.take() {
            self.events.push(DevicesEvent::NotPaired {
                id: pairing.wanted.id,
                problem: PairingProblem::Unplugged,
            });
        }
        let told = self.ports.disconnected();
        self.events.extend(told.chat);
    }

    fn tell(&mut self, told: Told) {
        for event in told.chat {
            if let DevicesEvent::Plugged(plugged) = &event {
                log_state(plugged.port, &plugged.state);
            }
            self.events.push(event);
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
                    self.asked(request);
                    self.tell_chat();
                }
                Some(Err(_)) => self.lose_chat(),
                _ => break,
            }
        }
    }

    fn asked(&mut self, request: DevicesRequest) {
        match request {
            // While pairing has the port, nobody else may use it.
            DevicesRequest::Look { port }
                if self
                    .pairing
                    .as_ref()
                    .is_some_and(|one| one.wanted.port == port) => {}
            DevicesRequest::Look { port } => {
                let told = self.ports.look(port);
                self.tell(told);
            }
            DevicesRequest::Pair {
                id,
                port,
                name,
                access,
            } => self.pair(Wanted {
                id,
                port,
                name,
                access,
            }),
            DevicesRequest::StopPairing => self.stop_pairing(),
            request => {
                let effects = self.center.chat(request, now());
                self.follow(effects);
            }
        }
    }

    fn lose_chat(&mut self) {
        self.chat = None;
        self.center.chat_lost(now());
    }

    fn show_all(&mut self, effects: Vec<Effect>) {
        self.events.clear();
        self.follow(effects);
        self.events.extend(self.ports.show_all());
    }

    /// The next message waits until the chat has heard of the last one.
    fn serve_network(&mut self) {
        for _ in 0..ROUND {
            if self.events.is_long() {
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

    /// Also if the chat hangs. Then a manager may want to restart this computer.
    fn serve_units(&mut self) {
        for _ in 0..ROUND {
            if self.events.is_full() {
                break;
            }
            match self.units.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let effects = self.center.units(event, now());
                    self.follow(effects);
                }
                Some(Err(_)) => self.lose_units(),
                _ => break,
            }
        }
        if self
            .units
            .as_mut()
            .is_some_and(|units| units.flush().is_err())
        {
            self.lose_units();
        }
    }

    fn lose_units(&mut self) {
        self.units = None;
        let effects = self.center.units_lost(now());
        self.follow(effects);
    }

    fn serve_control(&mut self) {
        for _ in 0..ROUND {
            if !self.center.hears_control() {
                break;
            }
            match self.control.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => {
                    let effects = self.center.control(request, now());
                    self.follow(effects);
                    self.tell_control();
                }
                Some(Err(_)) => self.lose_control(),
                _ => break,
            }
        }
    }

    fn lose_control(&mut self) {
        log!("automation: gone");
        self.control = None;
        self.control_behind = None;
        let effects = self.center.control_lost();
        self.follow(effects);
    }

    /// The rest waits in the list of devices, so it takes no memory twice.
    fn tell_control(&mut self) {
        let Some(control) = &mut self.control else {
            return;
        };
        let mut result = control.flush();
        if !control.is_behind() {
            self.control_behind = None;
        }
        while result.is_ok()
            && !control.is_behind()
            && let Some(event) = self.center.next_control()
        {
            note_control(&event, self.center.is_through());
            result = control.send(&event);
        }
        if control.is_behind() {
            self.control_behind.get_or_insert_with(now);
        }
        if result.is_err() {
            self.lose_control();
        }
    }

    fn follow(&mut self, effects: Vec<Effect>) {
        let mut is_lost = false;
        let mut are_units_lost = false;
        for effect in effects {
            match effect {
                Effect::Chat(event) => {
                    note(&event);
                    self.events.push(event);
                }
                Effect::Network(request) => {
                    let sent = self.network.as_mut().map(|network| network.send(&request));
                    is_lost |= matches!(sent, Some(Err(_)));
                }
                Effect::Units(request) => {
                    let sent = self.units.as_mut().map(|units| units.send(&request));
                    are_units_lost |= matches!(sent, Some(Err(_)));
                }
                Effect::Note(note) => log!("{note}"),
                Effect::Log(line) => log!("{line}"),
                Effect::Restart => {
                    let sent = self.manager.send(&ToManager::Restart);
                    sent.expect("the manager is gone");
                }
            }
        }
        if is_lost && self.network.is_some() {
            self.lose_network();
        }
        if are_units_lost && self.units.is_some() {
            self.lose_units();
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
            && let Some(event) = self.events.pop()
        {
            result = chat.send(&event);
        }
        if result.is_err() {
            self.lose_chat();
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
        let is_sending = self.network.as_ref().is_some_and(Link::is_behind)
            || self.units.as_ref().is_some_and(Link::is_behind);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.network.as_ref().map(Link::handle));
        handles.extend(self.units.as_ref().map(Link::handle));
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.driver.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        let hears = self.center.hears_control();
        handles.extend(self.control.as_ref().filter(|_| hears).map(Link::handle));
        let limit = if is_telling || is_saving || is_sending {
            Some(RETRY)
        } else {
            let ports = self.ports.deadline(now());
            let pairing = self.pairing.as_ref().map(Pairing::deadline);
            let all = [self.center.deadline(now()), ports, pairing];
            let deadline = all.into_iter().flatten().min();
            let limit = deadline.map(|deadline| deadline.saturating_sub(now()));
            let behind = self.control_behind;
            let retry = behind.map(|since| retry_after(now().saturating_sub(since)));
            limit.into_iter().chain(retry).min()
        };
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

fn port_of(event: &SerialEvent) -> u32 {
    match *event {
        SerialEvent::Found { port, .. }
        | SerialEvent::Gone { port }
        | SerialEvent::Opened { port }
        | SerialEvent::Refused { port }
        | SerialEvent::Data { port, .. }
        | SerialEvent::Written { port } => port,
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

/// The log says nothing about what a person calls them.
fn note(event: &DevicesEvent) {
    match event {
        DevicesEvent::State { on, .. } => log!("measured {}", if *on { "on" } else { "off" }),
        DevicesEvent::Failed { problem, .. } => log!("failed: {problem:?}"),
        DevicesEvent::Unit(Some(unit)) => {
            let others = unit.managers.iter().filter(|one| !one.is_me);
            let connected = others
                .clone()
                .filter(|one| one.contact == Contact::Connected);
            let ready = connected.clone().filter(|one| one.has_all);
            log!(
                "other managers: {}, connected: {}, up to date: {}",
                others.count(),
                connected.count(),
                ready.count()
            );
        }
        DevicesEvent::UnitFound { .. } => log!("found a unit"),
        DevicesEvent::UnitsSearched => log!("searched for units"),
        // The digits are for people only.
        DevicesEvent::Joining(Joining::Digits(_)) => log!("joining: two people compare digits"),
        DevicesEvent::Joining(joining) => log!("joining: {joining:?}"),
        DevicesEvent::Changing(changing) => log!("changing the active manager: {changing:?}"),
        DevicesEvent::Overruled { .. } => log!("another manager has taken over"),
        DevicesEvent::Introduced(info) => log!("introduction: {:?}", info.state),
        DevicesEvent::IntroductionEnded(_) => log!("an introduction ended"),
        DevicesEvent::NotIntroduced { problem, .. } => log!("not introduced: {problem:?}"),
        // The chat can say no by itself, without showing it to anybody.
        DevicesEvent::Question(Some(_)) => log!("automation: the chat gets a question"),
        DevicesEvent::Question(None) => log!("automation: the question is over"),
        DevicesEvent::RemoteQuestion(Some(_)) => log!("remote: the chat gets a question"),
        _ => {}
    }
}

/// `is_through`: the devices belong to another EvolOS.
fn note_control(event: &ControlEvent, is_through: bool) {
    match event {
        ControlEvent::Active(true) if is_through => log!("automation: the devices answer"),
        ControlEvent::Away if is_through => log!("automation: the devices are not reached"),
        ControlEvent::Active(true) => log!("automation: the devices are here"),
        ControlEvent::Active(false) => log!("automation: another manager has the devices"),
        ControlEvent::Complete => log!("automation: knows all things"),
        ControlEvent::Waiting { .. } => log!("automation: waits for an answer"),
        ControlEvent::Switched { on, .. } => {
            log!("automation: measured {}", if *on { "on" } else { "off" });
        }
        ControlEvent::Failed { problem, .. } => log!("automation: failed: {problem:?}"),
        ControlEvent::Thing(_)
        | ControlEvent::Gone(_)
        | ControlEvent::State { .. }
        | ControlEvent::Away => {}
    }
}
