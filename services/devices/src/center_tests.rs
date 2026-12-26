//! The whole way to devices: several of them with the code of a real one, the
//! real encryption, and a network in memory that can fail.

use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use evolos_device::{Function, Functions, Kind, Owner, PublicKey, Request, Rights};
use evolos_fake_device::{FakeDevice, Place, random};
use evolos_protocol::{
    ConnectionEvent, DeviceConnectionRequest, DeviceInfo, DeviceProblem, DevicesEvent,
    DevicesRequest, Harm, MAX_TEXT, Said,
};

use crate::{
    Center, Effect,
    lines::MOST_LINES,
    tests::{address, output},
};

const PIN: u8 = 8;
/// As in the firmware: how many connections one device has.
const PLACES: usize = 2;

struct Thing {
    device: FakeDevice,
    address: SocketAddr,
    is_on: bool,
}

impl Thing {
    fn new(number: usize) -> Thing {
        Thing {
            device: FakeDevice::new(&[output("light", PIN)]),
            address: address(&format!("192.168.1.{}:48630", 10 + number)),
            is_on: true,
        }
    }
}

/// One end of a connection, on the side of the device.
struct Socket {
    thing: usize,
    place: Place,
}

struct Home {
    center: Center,
    things: Vec<Thing>,
    sockets: BTreeMap<u32, Socket>,
    now: Duration,
    events: Vec<DevicesEvent>,
    /// Everything that EvolOS gave to the network.
    sent: Vec<Vec<u8>>,
    most_sockets: usize,
}

impl Home {
    fn new(count: usize) -> Home {
        let mut center = Center::new(random);
        assert_eq!(center.loaded(&[], true), Ok(true));
        assert!(center.has_key());
        let mut home = Home {
            center,
            things: (0..count).map(Thing::new).collect(),
            sockets: BTreeMap::new(),
            now: Duration::from_secs(100),
            events: Vec::new(),
            sent: Vec::new(),
            most_sockets: 0,
        };
        for number in 0..count {
            home.own(number);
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

    fn follow(&mut self, effects: Vec<Effect>) {
        let mut effects = std::collections::VecDeque::from(effects);
        while let Some(effect) = effects.pop_front() {
            match effect {
                Effect::Chat(event) => self.events.push(event),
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
                let there = |thing: &Thing| thing.is_on && thing.address == to;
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
        let device = &mut self.things[socket.thing].device;
        let Some(answer) = device.arrived(&mut socket.place, data) else {
            self.sockets.remove(&id);
            return vec![ConnectionEvent::Closed { id }];
        };
        // It can arrive in pieces.
        let parts = answer.chunks(7);
        let data = parts.map(|part| ConnectionEvent::Data {
            id,
            data: part.into(),
        });
        data.collect()
    }

    fn chat(&mut self, request: DevicesRequest) {
        let effects = self.center.chat(request, self.now);
        self.follow(effects);
    }

    fn seconds(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        let mut steps = 0;
        loop {
            let effects = self.center.go_on(self.now);
            self.follow(effects);
            let next = self.center.deadline(self.now).unwrap_or(end);
            if next >= end {
                break;
            }
            steps += 1;
            assert!(steps < 50 * (seconds + 1), "it never rests");
            self.now = self.now.max(next);
        }
        self.now = end;
        let effects = self.center.go_on(self.now);
        self.follow(effects);
    }

    fn pull_out(&mut self, number: usize) {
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

    fn switch(&mut self, number: usize, on: bool) {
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

    fn is_on(&self, number: usize) -> bool {
        self.things[number].device.board.pin(PIN) == Some(true)
    }

    fn outcome(&self) -> Option<&DevicesEvent> {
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

    fn infos(&mut self) -> Vec<DeviceInfo> {
        let effects = self.center.chat_connected(self.now);
        let infos = effects.into_iter().filter_map(|effect| match effect {
            Effect::Chat(DevicesEvent::Device(info)) => Some(info),
            _ => None,
        });
        infos.collect()
    }

    fn accept_all(&mut self) {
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
