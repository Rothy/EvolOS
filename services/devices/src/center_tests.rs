//! The whole way to devices: several of them with the code of a real one, the
//! real encryption, and a network in memory that can fail.

use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use evolos_device::{
    Access, Function, Functions, Kind, Owner, Password, PublicKey, Request, Right, Rights,
};
use evolos_fake_device::{FakeDevice, LIGHT_SENSOR, Place, SCREEN, random};
use evolos_protocol::{
    ConnectionEvent, DeviceConnectionRequest, DeviceDetails, DeviceInfo, DeviceProblem,
    DeviceSetup, DeviceWifiRequest, DevicesEvent, DevicesRequest, Harm, MAX_TEXT, Said,
};

use crate::{
    Center, Effect,
    lines::MOST_LINES,
    tests::{address, load, output},
};

const PIN: u8 = 8;
/// As in the firmware: how many connections one device has.
const PLACES: usize = 2;

pub(crate) struct Thing {
    pub device: FakeDevice,
    pub address: SocketAddr,
    /// It answers there as well.
    pub inside: Option<SocketAddr>,
    pub is_on: bool,
    /// What EvolOS sends does not arrive, and nobody notices.
    pub is_deaf: bool,
    /// How long each of its answers takes.
    pub delay: Duration,
}

impl Thing {
    fn new(number: usize) -> Thing {
        Thing {
            device: FakeDevice::new(&[output("light", PIN)]),
            address: address(&format!("192.168.1.{}:48630", 10 + number)),
            inside: None,
            is_deaf: false,
            is_on: true,
            delay: Duration::ZERO,
        }
    }

    pub fn place(&self) -> SocketAddr {
        self.address
    }
}

/// One end of a connection, on the side of the device.
pub(crate) struct Socket {
    thing: usize,
    place: Place,
}

pub(crate) struct Home {
    pub center: Center,
    pub things: Vec<Thing>,
    sockets: BTreeMap<u32, Socket>,
    /// Answers of slow devices, and when they arrive.
    late: Vec<(Duration, Vec<ConnectionEvent>)>,
    pub now: Duration,
    pub events: Vec<DevicesEvent>,
    /// What the cell `keys` was asked.
    pub asked: Vec<DeviceWifiRequest>,
    /// Everything that EvolOS gave to the network.
    sent: Vec<Vec<u8>>,
    most_sockets: usize,
}

impl Home {
    pub fn new(count: usize) -> Home {
        Home::prepared(count, |_, _| {})
    }

    /// `prepare` gets each device before EvolOS reaches it.
    pub fn prepared(count: usize, mut prepare: impl FnMut(usize, &mut Thing)) -> Home {
        let mut center = Center::new(random);
        load(&mut center, &[], &[]);
        assert!(center.has_key());
        let mut home = Home {
            center,
            things: (0..count).map(Thing::new).collect(),
            sockets: BTreeMap::new(),
            late: Vec::new(),
            now: Duration::from_secs(100),
            events: Vec::new(),
            asked: Vec::new(),
            sent: Vec::new(),
            most_sockets: 0,
        };
        for number in 0..count {
            home.own(number);
            prepare(number, &mut home.things[number]);
            let thing = &home.things[number];
            let (key, place) = (thing.device.key(), thing.address);
            let name = format!("Device {number}");
            home.center.devices.add(key, &name, &[place]).unwrap();
            let rights = Rights::ALL;
            home.chat(DevicesRequest::Allow {
                device: key,
                rights,
            });
        }
        let effects = home.center.network_connected(home.now);
        home.follow(effects);
        home
    }

    /// The cable tells the device who this EvolOS is.
    fn own(&mut self, number: usize) {
        let private = self.center.devices.private_key().unwrap();
        let me = evolos_secure::Identity::from_private(private);
        self.things[number]
            .device
            .over_cable(Request::AddOwner(Owner {
                key: PublicKey(*me.public()),
                name: "EvolOS".try_into().unwrap(),
                rights: Rights::ALL,
            }));
    }

    pub fn follow(&mut self, effects: Vec<Effect>) {
        let mut effects = std::collections::VecDeque::from(effects);
        while let Some(effect) = effects.pop_front() {
            match effect {
                // Without a unit, there is nothing to say about one.
                Effect::Units(request) => panic!("{request:?}"),
                Effect::Chat(event) => self.events.push(event),
                Effect::Keys(request) => self.asked.push(request),
                Effect::Note(note) => panic!("{note}"),
                Effect::Log(line) => panic!("{line}"),
                Effect::Restart => panic!("nobody wants it"),
                Effect::Network(request) => {
                    for event in self.network(request) {
                        effects.extend(self.center.network(event, self.now));
                    }
                }
            }
        }
    }

    fn network(&mut self, request: DeviceConnectionRequest) -> Vec<ConnectionEvent> {
        match request {
            DeviceConnectionRequest::Open { id, to } => {
                let there = |thing: &Thing| {
                    thing.is_on && (thing.address == to || thing.inside == Some(to))
                };
                let Some(thing) = self.things.iter().position(there) else {
                    return Vec::new();
                };
                let mut taken = self.sockets.values();
                if taken.by_ref().filter(|one| one.thing == thing).count() >= PLACES {
                    return vec![ConnectionEvent::Closed { id }];
                }
                let socket = Socket {
                    thing,
                    place: Place::default(),
                };
                assert!(self.sockets.insert(id, socket).is_none(), "a new number");
                self.most_sockets = self.most_sockets.max(self.sockets.len());
                vec![ConnectionEvent::Opened { id }]
            }
            DeviceConnectionRequest::Send { id, data } => {
                assert!(data.len() <= MAX_TEXT);
                self.sent.push(data.clone());
                self.arrived(id, &data)
            }
            DeviceConnectionRequest::Close { id } => {
                self.sockets.remove(&id);
                Vec::new()
            }
        }
    }

    fn arrived(&mut self, id: u32, data: &[u8]) -> Vec<ConnectionEvent> {
        let Some(socket) = self.sockets.get_mut(&id) else {
            return Vec::new();
        };
        let thing = &mut self.things[socket.thing];
        if thing.is_deaf {
            return Vec::new();
        }
        let Some(answer) = thing.device.arrived(&mut socket.place, data) else {
            self.sockets.remove(&id);
            return vec![ConnectionEvent::Closed { id }];
        };
        // It can arrive in pieces.
        let parts = answer.chunks(7);
        let data = parts.map(|part| ConnectionEvent::Data {
            id,
            data: part.into(),
        });
        let data = data.collect();
        if thing.delay.is_zero() {
            return data;
        }
        self.late.push((self.now + thing.delay, data));
        Vec::new()
    }

    fn arrive_late(&mut self) {
        let is_due = |(at, _): &mut (Duration, _)| *at <= self.now;
        let due: Vec<_> = self.late.extract_if(.., is_due).collect();
        for event in due.into_iter().flat_map(|(_, events)| events) {
            let effects = self.center.network(event, self.now);
            self.follow(effects);
        }
    }

    pub fn chat(&mut self, request: DevicesRequest) {
        let effects = self.center.chat(request, self.now);
        self.follow(effects);
    }

    pub fn seconds(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        let mut steps = 0;
        loop {
            self.arrive_late();
            let effects = self.center.go_on(self.now);
            self.follow(effects);
            let late = self.late.iter().map(|(at, _)| *at);
            let next = late.chain(self.center.deadline(self.now)).min();
            let next = next.unwrap_or(end);
            if next >= end {
                break;
            }
            steps += 1;
            assert!(steps < 50 * (seconds + 1), "it never rests");
            self.now = self.now.max(next);
        }
        self.now = end;
        self.arrive_late();
        let effects = self.center.go_on(self.now);
        self.follow(effects);
    }

    /// EvolOS starts with what is on the stick. Nobody on the network notices.
    pub fn start_again(&mut self) {
        let saved = self.center.devices.save();
        self.sockets.clear();
        self.late.clear();
        self.center = Center::new(random);
        load(&mut self.center, &saved, &[]);
        let mut effects = self.center.chat_connected(self.now);
        effects.extend(self.center.network_connected(self.now));
        self.follow(effects);
    }

    pub fn pull_out(&mut self, number: usize) {
        self.things[number].is_on = false;
        let lost = |(id, socket): (&u32, &Socket)| (socket.thing == number).then_some(*id);
        let ids: Vec<u32> = self.sockets.iter().filter_map(lost).collect();
        for id in ids {
            self.sockets.remove(&id);
            let event = ConnectionEvent::Closed { id };
            let effects = self.center.network(event, self.now);
            self.follow(effects);
        }
    }

    pub fn count_sockets(&self) -> usize {
        self.sockets.len()
    }

    pub fn has_socket(&self, number: usize) -> bool {
        self.sockets.values().any(|socket| socket.thing == number)
    }

    pub fn switch(&mut self, number: usize, on: bool) {
        self.events.clear();
        let device = self.things[number].device.key();
        self.chat(DevicesRequest::Switch {
            id: 7,
            device,
            function: "light".into(),
            on,
            agreed: true,
        });
    }

    pub fn is_on(&self, number: usize) -> bool {
        self.things[number].device.board.pin(PIN) == Some(true)
    }

    pub fn outcome(&self) -> Option<&DevicesEvent> {
        let mut all = self.events.iter();
        all.find(|event| {
            matches!(
                event,
                DevicesEvent::State { .. } | DevicesEvent::Failed { .. }
            )
        })
    }

    fn problem(&self) -> Option<DeviceProblem> {
        match self.outcome() {
            Some(DevicesEvent::Failed { problem, .. }) => Some(problem.clone()),
            _ => None,
        }
    }

    pub fn infos(&mut self) -> Vec<DeviceInfo> {
        let effects = self.center.chat_connected(self.now);
        let infos = effects.into_iter().filter_map(|effect| match effect {
            Effect::Chat(DevicesEvent::Device(info)) => Some(info),
            _ => None,
        });
        infos.collect()
    }

    pub fn accept_all(&mut self) {
        for thing in 0..self.things.len() {
            let device = self.things[thing].device.key();
            self.chat(DevicesRequest::Accept {
                device,
                functions: vec![output("light", PIN)],
            });
            self.chat(DevicesRequest::Say {
                device,
                function: "light".into(),
                said: Said {
                    about: "a lamp".into(),
                    harm: Harm::Harmless,
                },
            });
        }
    }
}

#[test]
fn a_device_is_found_and_switched() {
    let mut home = Home::new(1);
    home.seconds(1);
    assert!(home.infos()[0].is_connected);
    home.accept_all();
    home.switch(0, true);
    assert!(home.is_on(0));
    assert!(matches!(
        home.outcome(),
        Some(DevicesEvent::State { on: true, .. })
    ));
    // The line stays, and nothing readable is on it.
    home.seconds(300);
    assert_eq!(home.sockets.len(), 1);
    assert!(home.sent.iter().all(|data| {
        let mut parts = data.windows(5);
        !parts.any(|part| part == b"light")
    }));
}

#[test]
fn a_device_that_does_not_know_us_says_so() {
    let mut home = Home::new(1);
    home.seconds(1);
    home.accept_all();
    let private = home.center.devices.private_key().unwrap();
    let me = evolos_secure::Identity::from_private(private);
    home.things[0]
        .device
        .over_cable(Request::RemoveOwner(PublicKey(*me.public())));
    home.seconds(60);
    let info = home.infos().remove(0);
    assert!(!info.is_connected && info.is_refused);
    home.switch(0, true);
    home.seconds(10);
    assert_eq!(home.problem(), Some(DeviceProblem::Unreachable));
    assert!(!home.is_on(0));

    home.own(0);
    home.seconds(30);
    let info = home.infos().remove(0);
    assert!(info.is_connected && !info.is_refused);
}

#[test]
fn another_device_at_the_same_address_gets_nothing() {
    let mut home = Home::new(2);
    home.seconds(1);
    home.accept_all();
    home.pull_out(0);
    home.pull_out(1);
    home.things[1].is_on = true;
    home.things[1].address = home.things[0].address;
    home.switch(0, true);
    home.seconds(10);
    assert_eq!(home.problem(), Some(DeviceProblem::Unreachable));
    assert!(!home.is_on(0) && !home.is_on(1));
    assert!(home.infos()[0].is_refused);
}

#[test]
fn a_lost_line_leaves_the_result_open_and_comes_back() {
    let mut home = Home::new(1);
    home.seconds(1);
    home.accept_all();
    home.things[0].device.is_silent = |request| matches!(request, Request::Switch { .. });
    home.switch(0, true);
    assert!(home.is_on(0), "only the answer was lost");
    home.pull_out(0);
    assert_eq!(home.problem(), Some(DeviceProblem::Unconfirmed));
    assert!(!home.infos()[0].is_connected);

    home.things[0].device.is_silent = |_| false;
    home.things[0].is_on = true;
    home.seconds(30);
    assert!(home.infos()[0].is_connected);
}

#[test]
fn a_silent_device_loses_its_line() {
    let mut home = Home::new(1);
    home.seconds(1);
    home.things[0].device.is_silent = |_| true;
    home.events.clear();
    home.seconds(20);
    let mut events = home.events.iter();
    assert!(events.any(|event| matches!(event, DevicesEvent::Device(info) if !info.is_connected)));
    home.things[0].device.is_silent = |_| false;
    home.seconds(40);
    assert!(home.infos()[0].is_connected);
}

#[test]
fn many_devices_take_turns() {
    let mut home = Home::new(40);
    home.seconds(60);
    assert!(home.most_sockets <= MOST_LINES);
    let infos = home.infos();
    assert!(infos.iter().all(|info| info.is_connected), "each was seen");
    // One that has no line now gets one at once.
    home.accept_all();
    let with_line: Vec<usize> = home.sockets.values().map(|one| one.thing).collect();
    let without = (0..40).find(|number| !with_line.contains(number)).unwrap();
    home.switch(without, true);
    home.seconds(8);
    assert!(home.is_on(without));
    assert!(matches!(
        home.outcome(),
        Some(DevicesEvent::State { on: true, .. })
    ));
}

#[test]
fn unreachable_devices_do_not_block_the_others() {
    let mut home = Home::new(20);
    for thing in &mut home.things[..15] {
        thing.is_on = false;
    }
    home.seconds(120);
    let infos = home.infos();
    let connected = infos.iter().filter(|info| info.is_connected).count();
    assert_eq!(connected, 5);
}

#[test]
fn garbage_ends_only_the_line() {
    let mut home = Home::new(1);
    home.seconds(1);
    for length in [1, 2, 48, 3000] {
        let id = *home.sockets.keys().next().unwrap();
        let data = vec![0xFF; length];
        let event = ConnectionEvent::Data { id, data };
        let effects = home.center.network(event, home.now);
        home.follow(effects);
        home.seconds(60);
        assert!(home.infos()[0].is_connected, "{length}");
    }
    // Late events of an old line belong to nothing.
    for id in [0, 1, u32::MAX] {
        if !home.sockets.contains_key(&id) {
            let data = vec![1; 60];
            let effects = home
                .center
                .network(ConnectionEvent::Data { id, data }, home.now);
            assert_eq!(effects, []);
        }
    }
}

#[test]
fn a_new_network_cell_connects_again() {
    let mut home = Home::new(3);
    home.seconds(1);
    home.sockets.clear();
    let effects = home.center.network_lost(home.now);
    home.follow(effects);
    home.seconds(60);
    assert!(home.sockets.is_empty(), "there is no network");
    let effects = home.center.network_connected(home.now);
    home.follow(effects);
    home.seconds(1);
    assert_eq!(home.sockets.len(), 3);
}

#[test]
fn a_restart_keeps_the_key_and_the_devices() {
    let mut home = Home::new(1);
    home.seconds(1);
    let saved = home.center.devices.save();
    let key = home.center.devices.private_key();
    let mut center = Center::new(random);
    assert_eq!(center.loaded(&saved, true), Ok(true));
    assert_eq!(center.devices.private_key(), key);
    home.sockets.clear();
    home.center = center;
    let effects = home.center.network_connected(home.now);
    home.follow(effects);
    home.seconds(1);
    assert!(home.infos()[0].is_connected);
}

#[test]
fn without_secure_random_numbers_nobody_is_called() {
    let mut center = Center::new(|_| false);
    assert_eq!(center.loaded(&[], true), Ok(true));
    assert!(!center.has_key());
    let place = [address("192.168.1.10:48630")];
    center
        .devices
        .add(PublicKey([9; 32]), "Lamp", &place)
        .unwrap();
    let now = Duration::from_secs(1);
    center.network_connected(now);
    assert_eq!(center.go_on(now), []);
}

#[test]
fn a_removed_device_loses_its_line() {
    let mut home = Home::new(1);
    home.seconds(1);
    let device = home.things[0].device.key();
    home.chat(DevicesRequest::Remove { device });
    assert!(home.sockets.is_empty());
    home.seconds(60);
    assert!(home.sockets.is_empty());
}

#[test]
fn a_bus_is_not_asked_whether_it_is_on() {
    let mut home = Home::new(1);
    let sensors = Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    };
    let functions = vec![output("light", PIN), sensors];
    let described = Functions::from_slice(&functions).unwrap();
    home.things[0]
        .device
        .over_cable(Request::Describe(described));
    // Whoever asks for its state gets no answer here.
    home.things[0].device.is_silent =
        |request| matches!(request, Request::Read { name } if name == "sensors");
    home.seconds(1);
    let device = home.things[0].device.key();
    home.chat(DevicesRequest::Accept { device, functions });
    home.events.clear();
    home.seconds(60);
    let mut events = home.events.iter();
    assert!(!events.any(|event| matches!(event, DevicesEvent::Device(info) if !info.is_connected)));
    assert!(home.infos()[0].is_connected);
}

fn sensors() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

/// With a light sensor and a screen on its bus, and its page open.
fn with_open_page() -> (Home, PublicKey) {
    with_firmware("0.9.1")
}

fn with_firmware(version: &'static str) -> (Home, PublicKey) {
    let mut home = Home::new(1);
    let thing = &mut home.things[0].device;
    thing.board.set_firmware(version);
    let functions = Functions::from_slice(&[output("light", PIN), sensors()]).unwrap();
    thing.over_cable(Request::Describe(functions));
    thing.board.plug(LIGHT_SENSOR);
    thing.board.plug(SCREEN);
    for _ in 0..2 {
        thing.node.work();
    }
    let device = thing.key();
    home.seconds(1);
    home.events.clear();
    home.chat(DevicesRequest::Watch(Some(device)));
    home.seconds(1);
    (home, device)
}

impl Home {
    fn details(&self) -> Vec<&DeviceDetails> {
        let details = self.events.iter().filter_map(|event| match event {
            DevicesEvent::Details { details, .. } => Some(&**details),
            _ => None,
        });
        details.collect()
    }

    fn done(&self) -> bool {
        self.events.contains(&DevicesEvent::Done { id: 7 })
    }
}

#[test]
fn an_open_page_gets_fresh_details() {
    let (mut home, _) = with_open_page();
    let details = home.details();
    let last = details.last().unwrap();
    assert_eq!((last.id, last.parts), ([1; 6], 2));
    assert!(last.network.is_some());
    let mut parts = home.events.iter().filter_map(|event| match event {
        DevicesEvent::Part { index, part, .. } => Some((*index, part)),
        _ => None,
    });
    let (_, sensor) = parts
        .rfind(|(_, part)| part.part.address == LIGHT_SENSOR)
        .unwrap();
    assert!(sensor.part.works);
    assert_eq!(sensor.values[0].what, "light");
    assert_eq!(sensor.values[0].thousandths, 100_000);

    let mut dots: Vec<u8> = Vec::new();
    for event in &home.events {
        if let DevicesEvent::Picture {
            width: 128,
            height: 64,
            start,
            dots: more,
            ..
        } = event
        {
            dots.truncate((*start).into());
            dots.extend(more);
        }
    }
    assert_eq!(dots.len(), 128 * 64 / 8);
    assert!(dots.iter().any(|byte| *byte != 0));

    home.events.clear();
    home.seconds(20);
    let rounds = home.details().len();
    assert!((8..=12).contains(&rounds), "{rounds} in 20 seconds");

    home.chat(DevicesRequest::Watch(None));
    home.events.clear();
    home.seconds(20);
    assert_eq!(home.details(), Vec::<&DeviceDetails>::new());
}

#[test]
fn an_open_page_keeps_its_line() {
    let mut home = Home::new(40);
    home.seconds(60);
    let device = home.things[0].device.key();
    home.chat(DevicesRequest::Watch(Some(device)));
    home.seconds(10);
    for _ in 0..60 {
        home.seconds(5);
        assert!(home.sockets.values().any(|socket| socket.thing == 0));
    }
    assert!(home.infos().iter().all(|info| info.is_connected));
}

#[test]
fn the_setup_changes_only_with_the_right_for_it() {
    let (mut home, device) = with_open_page();
    let in_list = |name: &str| DevicesRequest::Rename {
        device,
        name: name.into(),
    };
    let rename = |name: &str| DevicesRequest::Setup {
        id: 7,
        device,
        setup: DeviceSetup::Rename(name.into()),
    };
    home.chat(in_list("Balcony"));
    home.chat(rename("Balcony"));
    home.seconds(3);
    assert!(home.done());
    assert_eq!(home.details().last().unwrap().own_name, "Balcony");

    // The list and the device never differ.
    home.events.clear();
    home.chat(in_list("a\nb"));
    let not_taken = DevicesEvent::NotTaken {
        device: Some(device),
        problem: DeviceProblem::Name,
    };
    assert!(home.events.contains(&not_taken));
    for name in ["a\nb", "Other"] {
        home.events.clear();
        home.chat(rename(name));
        assert_eq!(home.problem(), Some(DeviceProblem::ChangedMeanwhile));
    }

    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    home.chat(DevicesRequest::Allow { device, rights });
    home.chat(in_list("Other"));
    home.events.clear();
    home.chat(rename("Other"));
    home.seconds(3);
    assert_eq!(home.problem(), Some(DeviceProblem::Missing(Right::Develop)));
    assert_eq!(home.details().last().unwrap().own_name, "Balcony");
}

#[test]
fn another_network_reaches_the_device() {
    let (mut home, device) = with_open_page();
    let access = Access {
        name: "home".try_into().unwrap(),
        password: Password("a long password".try_into().unwrap()),
    };
    home.chat(DevicesRequest::Setup {
        id: 7,
        device,
        setup: DeviceSetup::Join(access.clone()),
    });
    assert!(home.done());
    assert_eq!(home.things[0].device.node.network().1, Some(access));
    let shown = format!("{:?}", home.events);
    assert!(!shown.contains("a long password"));
}

#[test]
fn old_firmware_gets_no_other_network() {
    for version in ["0.8.0", "0.9.0", "mine"] {
        let (mut home, device) = with_firmware(version);
        let before = home.things[0].device.node.network();
        let access = Access {
            name: "home".try_into().unwrap(),
            password: Password("a long password".try_into().unwrap()),
        };
        home.chat(DevicesRequest::Setup {
            id: 7,
            device,
            setup: DeviceSetup::Join(access),
        });
        home.seconds(3);
        assert_eq!(
            home.problem(),
            Some(DeviceProblem::OldFirmware),
            "{version}"
        );
        assert_eq!(home.things[0].device.node.network(), before, "{version}");
    }
}
