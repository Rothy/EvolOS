//! Holds the list of paired devices and the key of this EvolOS, talks to them
//! and finds out what is plugged in. It only gets random numbers: the network carries its
//! encrypted messages, and the driver opens the ports.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_device::{PublicKey, package::file_name};
use evolos_devices::{
    Added, Arrivals, Center, Done, Effect, ForRemote, Found, Installing, Pairing, Ports, Probing,
    Progress, Queue, Told, Wanted, retry_after,
};
use evolos_protocol::{
    BoardProblem, BoardStep, ConnectionEvent, Contact, ControlEvent, ControlRequest, DeskState,
    DeviceConnectionRequest, DeviceListEvent, DeviceListRequest, DeviceWifiEvent,
    DeviceWifiRequest, DevicesEvent, DevicesRequest, FromManager, Joining, Link, MANAGER, MoveEnd,
    MoveStep, PairingProblem, PluggedState, Probe, ProbeProblem, Probed, ROUND, RemoteSide,
    SerialEvent, SerialRequest, Service, SessionEvent, SessionRequest, TimeEvent, TimeRequest,
    ToManager, UnitConnectionEvent, UnitConnectionRequest, VERSION,
};

evolos_cell::main!(main, heap: 24 << 20);

const RETRY: Duration = Duration::from_millis(1);
/// So long the USB driver has to be quiet before a password goes to a device. If much
/// waits in the driver, the news of a keyboard comes only after the rest.
const QUIET: Duration = Duration::from_millis(100);
/// One click can be hundreds of requests, more than a channel holds. So long after each of
/// them, the chat gets nothing new from another computer: a request must not look as if the
/// person had seen something that came after the click.
const SAME_CLICK: Duration = Duration::from_millis(50);

struct Cell {
    center: Center,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<DevicesEvent, DevicesRequest>>,
    /// Until then, it may still say more because of the same click.
    chat_speaks_until: Option<Duration>,
    /// For the chat. A list of hundreds of devices is longer than a channel.
    events: Queue,
    storage: Option<Link<DeviceListRequest, DeviceListEvent>>,
    ports: Ports,
    /// When the driver said something last.
    port_news: Duration,
    /// What the devices at the ports say about themselves.
    arrivals: Arrivals,
    /// One at a time, because a person is there for it.
    pairing: Option<Pairing>,
    /// A device that measures or listens, while a person looks at it.
    probing: Option<Probing>,
    /// A board that gets EvolOS Embedded. It goes on without the chat.
    installing: Option<Installing>,
    /// The firmware for new boards that this version of EvolOS brings.
    files: BTreeMap<String, &'static [u8]>,
    driver: Option<Link<SerialRequest, SerialEvent>>,
    network: Option<Link<DeviceConnectionRequest, ConnectionEvent>>,
    /// To the network as well, for the other managers of the unit.
    units: Option<Link<UnitConnectionRequest, UnitConnectionEvent>>,
    /// To Automation. It gets nothing from the queue of the chat.
    control: Option<Link<ControlEvent, ControlRequest>>,
    /// Since when it does not read.
    control_behind: Option<Duration>,
    /// The clock on the wall, for who was here when.
    clock: Option<Link<TimeRequest, TimeEvent>>,
    /// Where the passwords of Wi-Fi networks are.
    keys: Option<Link<DeviceWifiRequest, DeviceWifiEvent>>,
    /// To the cell `remote`, while a manager sees this screen.
    shown: ToSmall,
    /// To a view that shows another computer.
    looker: ToSmall,
}

/// The channels to the small cells on one side of a session.
#[derive(Default)]
struct ToSmall {
    /// For the next session. Of two that wait, the newer one counts.
    waits: Option<Link<SessionRequest, SessionEvent>>,
    /// Of the session that goes on. No other one touches it.
    runs: Option<Link<SessionRequest, SessionEvent>>,
}

impl ToSmall {
    fn all(&self) -> impl Iterator<Item = &Link<SessionRequest, SessionEvent>> {
        self.waits.iter().chain(&self.runs)
    }
}

fn main() {
    let mut cell = Cell {
        center: Center::new(evolos_random::fill),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        chat_speaks_until: None,
        events: Queue::default(),
        storage: None,
        ports: Ports::default(),
        port_news: Duration::ZERO,
        arrivals: Arrivals::default(),
        pairing: None,
        probing: None,
        installing: None,
        files: BTreeMap::new(),
        driver: None,
        network: None,
        units: None,
        control: None,
        control_behind: None,
        clock: None,
        keys: None,
        shown: ToSmall::default(),
        looker: ToSmall::default(),
    };
    loop {
        cell.serve_manager();
        cell.serve_clock();
        cell.serve_keys();
        cell.serve_storage();
        cell.serve_ports();
        cell.serve_chat();
        cell.meet();
        cell.serve_network();
        cell.serve_units();
        cell.serve_control();
        cell.serve_small(RemoteSide::Shown);
        cell.serve_small(RemoteSide::Looker);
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
        let _ = self.manager.flush();
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            if let FromManager::Random(seed) = message {
                evolos_random::use_seed(seed);
                continue;
            }
            if let (FromManager::DeviceFile { name }, Some(memory)) = (&message, &handle) {
                // SAFETY: The manager gives no right to write to it, and has none.
                if let Ok(file) = unsafe { memory.map_constant() } {
                    self.files.insert(name.clone(), file);
                }
                continue;
            }
            if let FromManager::Computer(computer) = message {
                self.center.set_version(computer.version);
                continue;
            }
            if let FromManager::RemoteStopped = message {
                let effects = self.center.remote_stopped(now());
                self.follow(effects);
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
                    // The new one does not know of it.
                    self.stop_probing();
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
                Service::Time => self.clock = Some(Link::new(channel)),
                Service::DeviceWifi => {
                    // The new one does not know what was asked before.
                    self.lose_keys();
                    self.keys = Some(Link::new(channel));
                }
                Service::Session(side) => {
                    self.small(side).waits = Some(Link::new(channel));
                    let effects = self.center.session_connected(side, now());
                    self.follow(effects);
                }
                _ => {}
            }
        }
    }

    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            match self.clock.as_mut().map(Link::receive) {
                Some(Ok(Some((TimeEvent::Time { started, .. }, _)))) => {
                    self.center.set_time(started);
                }
                // What it said last stays true.
                Some(Err(_)) => self.clock = None,
                _ => break,
            }
        }
    }

    /// An answer without a question means nothing.
    fn serve_keys(&mut self) {
        for _ in 0..ROUND {
            match self.keys.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let (DeviceWifiEvent::Given { number, .. }
                    | DeviceWifiEvent::NotGiven { number }) = event;
                    let pairing = self.pairing.as_mut();
                    match pairing.filter(|pairing| pairing.has_number(number)) {
                        Some(pairing) => {
                            let progress = pairing.keys(event, now());
                            self.pair_on(Some(progress));
                        }
                        None => {
                            let effects = self.center.keys(event, now());
                            self.follow(effects);
                        }
                    }
                }
                Some(Err(_)) => self.lose_keys(),
                _ => break,
            }
        }
        if self.keys.as_mut().is_some_and(|keys| keys.flush().is_err()) {
            self.lose_keys();
        }
    }

    fn lose_keys(&mut self) {
        self.keys = None;
        let progress = self.pairing.as_mut().map(Pairing::keys_lost);
        self.pair_on(progress);
        self.center.keys_lost();
    }

    fn small(&mut self, side: RemoteSide) -> &mut ToSmall {
        match side {
            RemoteSide::Shown => &mut self.shown,
            RemoteSide::Looker => &mut self.looker,
        }
    }

    fn serve_small(&mut self, side: RemoteSide) {
        let waits = &mut self.small(side).waits;
        // It says nothing before it is asked.
        if let Some(Err(_)) = waits.as_mut().map(Link::receive) {
            *waits = None;
            self.center.session_left(side);
        }
        for _ in 0..ROUND {
            match self.small(side).runs.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    let effects = self.center.session(side, event, now());
                    self.follow(effects);
                }
                Some(Err(_)) => self.lose_small(side),
                _ => break,
            }
        }
        let runs = self.small(side).runs.as_mut();
        if runs.is_some_and(|small| small.flush().is_err()) {
            self.lose_small(side);
        }
    }

    fn lose_small(&mut self, side: RemoteSide) {
        self.small(side).runs = None;
        // If a person stopped it, that is there already.
        self.serve_manager();
        let effects = self.center.session_lost(side, now());
        self.follow(effects);
    }

    /// What sessions need, right after everything that led to it.
    fn tell_small(&mut self) {
        while let Some(what) = self.center.next_remote() {
            match what {
                ForRemote::Open(what) => self.tell_manager(&ToManager::OpenRemote(what)),
                ForRemote::Close => self.tell_manager(&ToManager::CloseRemote),
                ForRemote::Say(side, request) => {
                    let small = self.small(side);
                    if let SessionRequest::Start(_) = request {
                        small.runs = small.waits.take();
                    }
                    let sent = small.runs.as_mut().map(|small| small.send(&request));
                    if !matches!(sent, Some(Ok(()))) {
                        self.lose_small(side);
                    }
                }
                ForRemote::Drop(side) => self.small(side).runs = None,
            }
        }
    }

    fn tell_manager(&mut self, message: &ToManager) {
        let sent = self.manager.send(message);
        sent.expect("the manager is gone");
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
                Some(Ok(Some((DeviceListEvent::AutomationConfirmed(number), _)))) => {
                    self.center.automation_confirmed(number);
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
        if let Some(pairing) = &mut self.pairing {
            let lead = self.center.devices.lead_at_cable();
            let progress = pairing.follow(lead, now());
            self.pair_on(Some(progress));
        }
        for _ in 0..ROUND {
            match self.driver.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => {
                    self.port_news = now();
                    let port = port_of(&event);
                    let is_gone = matches!(event, SerialEvent::Gone { .. });
                    if let SerialEvent::BesideInput { .. } = event {
                        log!("port {port}: beside a keyboard or a mouse");
                        let met = self.arrivals.beside_input(port, &self.center.devices);
                        self.events.extend(met);
                    }
                    let heard = self.arrivals.event(&event, port, now());
                    let is_met = heard.is_some();
                    if let Some(heard) = heard {
                        let told = self.arrivals.heard(port, heard, &self.center.devices);
                        self.tell(told);
                    }
                    let pairing = self.pairing.as_mut();
                    let pairing = pairing.filter(|pairing| pairing.port == port);
                    let is_pairing = pairing.is_some();
                    let progress = pairing.map(|pairing| pairing.event(event.clone(), now()));
                    self.pair_on(progress);
                    let probing = self.probing.as_mut().filter(|one| one.port == port);
                    let is_probing = probing.is_some();
                    let found = probing.map(|probing| probing.event(event.clone(), now()));
                    self.probe_on(found);
                    let installing = self.installing.as_mut();
                    let installing = installing.filter(|one| one.place.port == port);
                    let is_installing = installing.is_some();
                    let done = installing.map(|one| one.event(event.clone(), now()));
                    self.install_on(done);
                    if !(is_met || is_pairing || is_probing || is_installing) || is_gone {
                        let told = self.ports.event(event, now());
                        self.tell(told);
                    }
                }
                Some(Err(_)) => self.lose_driver(),
                _ => break,
            }
        }
        let is_quiet = now() >= self.port_news + QUIET;
        let pairing = self.pairing.as_mut();
        let progress = pairing.map(|pairing| pairing.time(now(), is_quiet));
        self.pair_on(progress);
        let found = self.probing.as_mut().map(|probing| probing.time(now()));
        self.probe_on(found);
        let done = self.installing.as_mut().map(|one| one.time(now()));
        self.install_on(done);
        let told = self.ports.time(now());
        self.tell(told);
    }

    /// Talks to the devices that are new, as soon as it is known which ones are not.
    fn meet(&mut self) {
        if !self.center.has_key() {
            return;
        }
        let mut arrivals = core::mem::take(&mut self.arrivals);
        let is_free = |port| !self.is_taken(port) && self.ports.can_pair(port);
        let told = arrivals.go_on(is_free, &self.center.devices, now());
        self.arrivals = arrivals;
        self.tell(told);
    }

    /// A talk begins again when the port is free.
    fn end_talk(&mut self, port: u32) {
        let close = self.arrivals.give_way(port);
        self.tell(Told {
            driver: close.into_iter().collect(),
            ..Told::default()
        });
    }

    /// Whether a new device can get into the list now. It is the own one, or the one of
    /// another computer that answers.
    fn can_add(&self) -> bool {
        match self.center.desk_state() {
            DeskState::Here => !self.center.devices.is_fixed(),
            state => state == DeskState::Open,
        }
    }

    fn pair(&mut self, wanted: Wanted) {
        let (id, port) = (wanted.id, wanted.port);
        // Only its Wi-Fi is something between the device and this computer.
        if !wanted.is_rejoin && !self.can_add() {
            let problem = PairingProblem::Away;
            self.events.push(DevicesEvent::NotPaired { id, problem });
            return;
        }
        self.stop_probing();
        let is_free = self.pairing.is_none() && !self.is_taken(port) && self.ports.can_pair(port);
        let devices = &self.center.devices;
        let publisher = devices.publisher();
        let publisher = publisher.map(|publisher| PublicKey(publisher.public()));
        let lead = devices.lead_at_cable().zip(publisher);
        let agreed = match self.arrivals.agree(&wanted, devices) {
            Err((problem, met)) => {
                self.events.extend(met.map(DevicesEvent::Met));
                Err(problem)
            }
            Ok(_) if lead.is_some() && !is_free => Err(PairingProblem::Busy),
            Ok(agreed) => lead.map(|lead| (agreed, lead)).ok_or(PairingProblem::NoKey),
        };
        match agreed {
            Ok((agreed, (lead, publisher))) => {
                self.end_talk(port);
                if let Some(key) = agreed.key {
                    self.center.at_cable(key);
                }
                let number = self.center.next_question();
                let (pairing, open) = Pairing::new(wanted, agreed, lead, publisher, number, now());
                self.pairing = Some(pairing);
                self.tell(Told {
                    driver: Vec::from([open]),
                    ..Told::default()
                });
            }
            Err(problem) => self.events.push(DevicesEvent::NotPaired { id, problem }),
        }
    }

    fn pair_on(&mut self, progress: Option<Progress>) {
        let (Some(progress), Some(pairing)) = (progress, &self.pairing) else {
            return;
        };
        let (id, port) = (pairing.id, pairing.port);
        let step = progress.step.map(|step| DevicesEvent::Pairing { id, step });
        self.events.extend(step);
        if let Some(result) = progress.result {
            let agreed = pairing.agreed.clone();
            self.pairing = None;
            let added = result.and_then(|paired| {
                let added = self.center.agreed(id, &agreed, &paired, now())?;
                Ok((added, paired.key))
            });
            match added {
                Ok((Added::Here(effects, device), _)) => {
                    log!("paired a device");
                    self.arrivals.forget(port);
                    self.follow(effects);
                    self.events.push(DevicesEvent::Paired { id, device });
                }
                Ok((Added::Later, key)) => {
                    log!("paired a device for another computer");
                    self.arrivals.hand_on(id, port, key, now());
                }
                Err(problem) => {
                    log!("not paired: {problem:?}");
                    if problem == PairingProblem::Changed {
                        self.arrivals.forget(port);
                    }
                    self.events.push(DevicesEvent::NotPaired { id, problem });
                }
            }
        }
        self.tell(Told {
            driver: progress.driver,
            ..Told::default()
        });
        if let Some(request) = progress.keys {
            let sent = self.keys.as_mut().map(|keys| keys.send(&request));
            if !matches!(sent, Some(Ok(()))) {
                self.lose_keys();
            }
        }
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

    fn probe(&mut self, id: u32, port: u32, probe: Probe) {
        self.stop_probing();
        if self.is_taken(port) || !self.ports.can_pair(port) {
            let probed = Probed::Failed(ProbeProblem::Busy);
            self.events.push(DevicesEvent::Probed { id, probed });
            return;
        }
        self.end_talk(port);
        let (probing, open) = Probing::new(id, port, probe, now());
        log!("helper: {probe:?}");
        self.probing = Some(probing);
        self.tell(Told {
            driver: Vec::from([open]),
            ..Told::default()
        });
    }

    fn probe_on(&mut self, found: Option<Found>) {
        let (Some(found), Some(id)) = (found, self.probing.as_ref().map(|it| it.id)) else {
            return;
        };
        if found.is_over {
            self.probing = None;
        }
        let chat = found.chat.into_iter();
        self.tell(Told {
            chat: chat
                .map(|probed| DevicesEvent::Probed { id, probed })
                .collect(),
            driver: found.driver,
        });
    }

    fn stop_probing(&mut self) {
        if let Some(mut probing) = self.probing.take() {
            log!("helper: stopped");
            self.tell(Told {
                driver: probing.stop(),
                ..Told::default()
            });
        }
    }

    /// Whether something is going on at this port that nobody may disturb.
    fn is_taken(&self, port: u32) -> bool {
        let pairing = self.pairing.as_ref().map(|one| one.port);
        let probing = self.probing.as_ref().map(|one| one.port);
        let installing = self.installing.as_ref().map(|one| one.place.port);
        [pairing, probing, installing].contains(&Some(port))
    }

    fn install(&mut self, id: u32, port: u32) {
        self.stop_probing();
        let begun = match self.ports.place(port) {
            _ if self.installing.is_some() || self.is_taken(port) => Err(BoardProblem::Busy),
            None => Err(BoardProblem::Unfit),
            Some(place) => {
                let name = file_name(&place.chip);
                let file = name.and_then(|name| self.files.get(name.as_str()));
                Installing::new(id, place, file.copied(), now())
            }
        };
        match begun {
            Ok((installing, open)) => {
                self.end_talk(port);
                self.installing = Some(installing);
                self.tell_install(id, BoardStep::Writing { percent: 0 });
                self.tell(Told {
                    driver: Vec::from([open]),
                    ..Told::default()
                });
            }
            Err(problem) => self.tell_install(id, BoardStep::Failed(problem)),
        }
    }

    fn install_on(&mut self, done: Option<Done>) {
        let Some((done, installing)) = done.zip(self.installing.as_ref()) else {
            return;
        };
        let (id, port) = (installing.id, installing.place.port);
        self.tell(Told {
            driver: done.driver,
            ..Told::default()
        });
        for step in done.chat {
            self.tell_install(id, step);
        }
        if done.is_over {
            self.installing = None;
            let told = self.ports.look(port);
            self.tell(told);
        }
    }

    fn tell_install(&mut self, id: u32, step: BoardStep) {
        log!("board: {step:?}");
        self.events.push(DevicesEvent::Installing { id, step });
    }

    fn lose_driver(&mut self) {
        self.driver = None;
        if let Some(installing) = self.installing.take() {
            let step = BoardStep::Failed(BoardProblem::Unplugged);
            self.tell_install(installing.id, step);
        }
        if let Some(probing) = self.probing.take() {
            let probed = Probed::Failed(ProbeProblem::Unplugged);
            let id = probing.id;
            self.events.push(DevicesEvent::Probed { id, probed });
        }
        if let Some(pairing) = self.pairing.take() {
            self.events.push(DevicesEvent::NotPaired {
                id: pairing.id,
                problem: PairingProblem::Unplugged,
            });
        }
        self.arrivals.all_unplugged();
        let told = self.ports.disconnected();
        self.events.extend(told.chat);
    }

    fn tell(&mut self, told: Told) {
        for event in told.chat {
            match &event {
                DevicesEvent::Plugged(plugged) => {
                    log_state(plugged.port, &plugged.state);
                    self.arrivals.plugged(plugged);
                }
                DevicesEvent::Unplugged(port) => self.arrivals.unplugged(*port),
                DevicesEvent::Met(met) => log!("port {}: said what it can do", met.port),
                _ => {}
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
                    self.chat_speaks_until = Some(now() + SAME_CLICK);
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
            // While something has the port, nobody else may use it.
            DevicesRequest::Look { port } if self.is_taken(port) => {}
            DevicesRequest::Look { port } => {
                self.end_talk(port);
                let told = self.ports.look(port);
                self.tell(told);
            }
            DevicesRequest::Pair {
                id,
                port,
                name,
                wifi,
                met,
            } => self.pair(Wanted {
                id,
                port,
                name,
                wifi,
                met,
                is_rejoin: false,
            }),
            DevicesRequest::Rejoin {
                id,
                port,
                wifi,
                met,
            } => self.pair(Wanted {
                id,
                port,
                name: None,
                wifi,
                met: Some(met),
                is_rejoin: true,
            }),
            DevicesRequest::StopPairing => self.stop_pairing(),
            DevicesRequest::Probe { id, port, probe } => self.probe(id, port, probe),
            DevicesRequest::StopProbe => self.stop_probing(),
            DevicesRequest::Install { id, port } => self.install(id, port),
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
        let met = self.arrivals.show_all(&self.center.devices);
        self.events.extend(met);
    }

    /// Also if the chat hangs. The other managers change devices through this computer.
    fn serve_network(&mut self) {
        for _ in 0..ROUND {
            if self.events.is_full() {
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
        let mut are_keys_lost = false;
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
                Effect::Keys(request) => {
                    let sent = self.keys.as_mut().map(|keys| keys.send(&request));
                    are_keys_lost |= !matches!(sent, Some(Ok(())));
                }
                Effect::Note(note) => log!("{note}"),
                Effect::Log(line) => log!("{line}"),
                Effect::Restart => self.tell_manager(&ToManager::RestartFromAfar),
            }
        }
        self.tell_small();
        if is_lost && self.network.is_some() {
            self.lose_network();
        }
        if are_units_lost && self.units.is_some() {
            self.lose_units();
        }
        if are_keys_lost {
            self.lose_keys();
        }
    }

    fn tell_chat(&mut self) {
        let Some(chat) = &mut self.chat else {
            self.events.clear();
            self.chat_speaks_until = None;
            return;
        };
        // While it is there, `sleep` wakes up for what waits here.
        self.chat_speaks_until = self.chat_speaks_until.filter(|until| *until > now());
        let is_silent = self.chat_speaks_until.is_none();
        let mut result = chat.flush();
        while result.is_ok()
            && !chat.is_behind()
            && let Some(event) = self.events.pop().or_else(|| {
                // It counts as seen from now on.
                is_silent.then(|| self.center.next_shown()).flatten()
            })
        {
            self.arrivals.told(&event, now());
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
            || self.units.as_ref().is_some_and(Link::is_behind)
            || self.manager.is_behind()
            || self
                .shown
                .all()
                .chain(self.looker.all())
                .any(Link::is_behind);
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.network.as_ref().map(Link::handle));
        handles.extend(self.units.as_ref().map(Link::handle));
        handles.extend(self.storage.as_ref().map(Link::handle));
        handles.extend(self.driver.as_ref().map(Link::handle));
        handles.extend(self.clock.as_ref().map(Link::handle));
        handles.extend(self.keys.as_ref().map(Link::handle));
        handles.extend(self.shown.all().chain(self.looker.all()).map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        let hears = self.center.hears_control();
        handles.extend(self.control.as_ref().filter(|_| hears).map(Link::handle));
        let limit = if is_telling || is_saving || is_sending {
            Some(RETRY)
        } else {
            let ports = self.ports.deadline(now());
            let arrivals = self.arrivals.deadline();
            let pairing = self.pairing.as_ref();
            let quiet = self.port_news + QUIET;
            let pairing = pairing.map(|pairing| pairing.deadline().max(quiet));
            let probing = self.probing.as_ref().map(Probing::deadline);
            let installing = self.installing.as_ref();
            let installing = installing.map(|one| one.deadline(now()));
            let devices = self.center.deadline(now());
            let chat = self.chat_speaks_until;
            let all = [devices, ports, arrivals, pairing, probing, installing, chat];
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
        | SerialEvent::Written { port }
        | SerialEvent::BesideInput { port } => port,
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
        // Without the name of the network.
        DevicesEvent::Moving(moving) => {
            log!("moving devices: {} of {}", moving.done, moving.all);
            if let MoveStep::Over(end) = &moving.step {
                log!("moving devices: {}", end_of_move(end));
            }
        }
        // What a board says can be private.
        DevicesEvent::Probed { probed, .. } => match probed {
            Probed::Listening => log!("helper: listens"),
            Probed::Failed(problem) => log!("helper: {problem:?}"),
            Probed::Voltage(_) | Probed::Heard { .. } => {}
        },
        _ => {}
    }
}

fn end_of_move(end: &MoveEnd) -> &'static str {
    match end {
        MoveEnd::Done => "each one had its turn",
        MoveEnd::Stopped => "a person stopped it",
        MoveEnd::NoPassword => "the keys gave no password",
        MoveEnd::Unreachable => "none of them is reached",
        MoveEnd::First(_) => "the first one did not get there, so no other one was told",
        MoveEnd::Password(_) => "a device says that the password is wrong",
        MoveEnd::Lost(_) => "a second one is not reached any more",
        MoveEnd::Replaced => "another manager has the devices",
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
        | ControlEvent::Sensor(_)
        | ControlEvent::SensorGone(_)
        | ControlEvent::Bus { .. }
        | ControlEvent::Device(_)
        | ControlEvent::DeviceGone(_)
        | ControlEvent::Rule { .. }
        | ControlEvent::Ruled { .. }
        | ControlEvent::State { .. }
        | ControlEvent::Kept(_)
        | ControlEvent::Away => {}
    }
}
