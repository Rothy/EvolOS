//! What EvolOS learns from a device at the cable before anybody decides, with the code
//! of a real one, and for what a yes of a person counts.

use std::time::Duration;

use evolos_device::{
    Access, Change, Function, Kind, Link, NetworkProblem, Password, PublicKey, Pull, Reply, Request,
};
use evolos_fake_device::{FakeDevice, LIGHT_SENSOR, SCREEN, THERMOMETER};
use evolos_protocol::{
    DevicesEvent, Measured, Met, PairWifi, PairingProblem, Plugged, PluggedState, SerialEvent,
    SerialRequest,
};

use crate::{
    Agreed, Arrivals, Devices, Told, Wanted, arrivals::Refused, pairing_tests::Cable, tests::output,
};

const PORT: u32 = 3;

/// The address and the unit of the chip.
const MOTION_SENSOR: u8 = 0x68;

fn bus() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

fn with_parts(parts: &[u8]) -> FakeDevice {
    let device = FakeDevice::new(&[bus()]);
    parts.iter().for_each(|part| device.board.plug(*part));
    device
}

fn access() -> Access {
    Access {
        name: "Home".try_into().unwrap(),
        password: Password("a long password".try_into().unwrap()),
    }
}

/// One port of a PC, and a chat that hears everything.
struct Desk {
    cable: Cable,
    arrivals: Arrivals,
    devices: Devices,
    now: Duration,
    chat: Vec<DevicesEvent>,
    is_open: bool,
    is_free: bool,
    /// The parts of the device begin to work so long after the start.
    works_after: u64,
}

impl Desk {
    fn new(device: FakeDevice) -> Desk {
        Desk {
            cable: Cable::with(device),
            arrivals: Arrivals::default(),
            devices: Devices::default(),
            now: Duration::ZERO,
            chat: Vec::new(),
            is_open: false,
            is_free: true,
            works_after: 1,
        }
    }

    /// EvolOS has just found out what it is.
    fn plug_in(&mut self) {
        self.arrivals.plugged(&Plugged {
            port: PORT,
            name: "a port".into(),
            state: PluggedState::Embedded {
                name: String::new(),
                chip: "Fake".into(),
                firmware: "0.7.0".into(),
                id: [1; 6],
            },
        });
    }

    /// Until the device has said everything.
    fn met(device: FakeDevice) -> (Desk, Met) {
        let mut desk = Desk::new(device);
        desk.plug_in();
        desk.pass(10);
        let met = desk.last();
        (desk, met)
    }

    fn take(&mut self, told: Told) {
        self.chat.extend(told.chat);
        for request in told.driver {
            match request {
                SerialRequest::Open { .. } => self.is_open = true,
                SerialRequest::Close { .. } => self.is_open = false,
                _ => assert!(self.is_open),
            }
            for event in self.cable.take(&request) {
                self.event(event);
            }
        }
    }

    fn event(&mut self, event: SerialEvent) {
        if let Some(heard) = self.arrivals.event(&event, PORT, self.now) {
            let told = self.arrivals.heard(PORT, heard, &self.devices);
            self.take(told);
        }
    }

    fn go_on(&mut self) {
        let is_free = self.is_free;
        let told = self
            .arrivals
            .go_on(|port| port == PORT && is_free, &self.devices, self.now);
        self.take(told);
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds * 4 {
            self.go_on();
            self.now += Duration::from_millis(250);
            if self.now >= Duration::from_secs(self.works_after) {
                self.cable.device.node.work();
            }
        }
        self.go_on();
    }

    fn mets(&self) -> Vec<&Met> {
        let mets = self.chat.iter().filter_map(|event| match event {
            DevicesEvent::Met(met) => Some(&**met),
            _ => None,
        });
        mets.collect()
    }

    fn last(&self) -> Met {
        (*self.mets().last().expect("it said what it is")).clone()
    }

    fn agree(&mut self, met: Option<u32>, wifi: PairWifi) -> Result<Agreed, Refused> {
        let wanted = wanted(met, wifi, false);
        self.arrivals.agree(&wanted, &self.devices)
    }

    fn rejoin(&mut self, met: u32) -> Result<Agreed, Refused> {
        let wanted = wanted(Some(met), PairWifi::Known("Home".into()), true);
        self.arrivals.agree(&wanted, &self.devices)
    }
}

fn wanted(met: Option<u32>, wifi: PairWifi, is_rejoin: bool) -> Wanted {
    Wanted {
        id: 1,
        port: PORT,
        name: None,
        wifi,
        met,
        is_rejoin,
    }
}

fn names(met: &Met) -> Vec<&str> {
    met.measures.iter().map(|one| one.what.as_str()).collect()
}

#[test]
fn a_new_thermometer_says_what_it_measures_and_changes_nothing() {
    let (desk, met) = Desk::met(with_parts(&[THERMOMETER]));
    let measured = |what: &str, unit: &str| Measured {
        what: what.into(),
        unit: unit.into(),
    };
    assert_eq!(
        met.measures,
        [measured("temperature", "°C"), measured("humidity", "%")]
    );
    assert_eq!((met.port, met.known, met.steers), (PORT, None, false));
    assert_eq!((met.network.link, met.beside_input), (Link::Off, false));
    assert!(met.number > 0);
    assert_eq!(desk.chat.len(), 1, "it says it once");
    assert!(!desk.is_open, "others can use the port");
    assert_eq!(desk.arrivals.deadline(), None);
    let is_question = |request: &Request| {
        matches!(
            request,
            Request::Owners
                | Request::Functions
                | Request::Search
                | Request::Measure(_)
                | Request::Network
        )
    };
    assert!(desk.cable.asked.iter().all(is_question));
}

#[test]
fn a_sensor_has_a_moment_for_its_first_values() {
    let mut desk = Desk::new(with_parts(&[THERMOMETER, SCREEN]));
    desk.works_after = 4;
    desk.plug_in();
    desk.pass(3);
    assert_eq!(desk.chat, []);
    desk.pass(5);
    assert_eq!(names(&desk.last()), ["temperature", "humidity"]);

    // It does not need to have any.
    let (_, met) = Desk::met(with_parts(&[]));
    assert_eq!(names(&met), [""; 0]);
}

#[test]
fn it_says_whether_the_device_steers_something() {
    let light = output("light", 8);
    let button = Function {
        name: "button".try_into().unwrap(),
        pin: 9,
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    };
    let (mut desk, met) = Desk::met(FakeDevice::new(&[light, button.clone()]));
    assert!(met.steers);
    let agreed = desk.agree(Some(met.number), PairWifi::Keep).unwrap();
    assert_eq!(agreed.functions, [], "a person looks at them first");
    assert_eq!(agreed.name.as_deref(), Some("Device"));

    let (mut desk, met) = Desk::met(FakeDevice::new(std::slice::from_ref(&button)));
    assert!(!met.steers);
    let agreed = desk.agree(Some(met.number), PairWifi::Keep).unwrap();
    assert_eq!(agreed.functions, [button]);
    assert_eq!(agreed.key, Some(desk.cable.device.key()));
    // Whoever pairs on the page has not seen any of it.
    let agreed = desk.agree(None, PairWifi::Keep).unwrap();
    assert_eq!((agreed.key, agreed.functions), (None, vec![]));
}

#[test]
fn it_waits_until_the_device_had_time_for_its_wifi() {
    let joining = || {
        let mut device = with_parts(&[THERMOMETER]);
        device.over_cable(Request::Join(access()));
        let own = ["fe80::1".parse().unwrap()];
        let own = evolos_device::Addresses::from_slice(&own).unwrap();
        device
            .node
            .network_connected(device.node.network().0, &own, -50);
        // It has power again.
        device.start();
        let mut desk = Desk::new(device);
        desk.plug_in();
        desk.pass(12);
        assert_eq!(desk.chat, [], "it may still join");
        (desk, own)
    };
    let (mut desk, own) = joining();
    desk.cable
        .device
        .node
        .network_connected(desk.cable.device.node.network().0, &own, -50);
    desk.pass(2);
    assert!(matches!(desk.last().network.link, Link::Connected { .. }));

    // One failure can be bad luck.
    let (mut desk, own) = joining();
    desk.cable
        .device
        .node
        .network_failed(desk.cable.device.node.network().0, NetworkProblem::Silent);
    desk.pass(5);
    assert_eq!(desk.chat, []);
    desk.cable
        .device
        .node
        .network_connected(desk.cable.device.node.network().0, &own, -50);
    desk.pass(2);
    assert!(matches!(desk.last().network.link, Link::Connected { .. }));

    let (mut desk, _) = joining();
    let problem = NetworkProblem::Password;
    desk.cable
        .device
        .node
        .network_failed(desk.cable.device.node.network().0, problem);
    desk.pass(16);
    let network = desk.last().network;
    assert_eq!(network.link, Link::Connecting(Some(problem)));
    assert_eq!(network.kept.as_deref(), Some("Home"));
    assert_eq!(network.change, Change::None);

    // It never says anything.
    let (mut desk, _) = joining();
    desk.pass(20);
    assert_eq!(desk.chat, []);
    desk.pass(6);
    assert_eq!(desk.last().network.link, Link::Connecting(None));
}

#[test]
fn a_device_that_does_not_answer_says_nothing() {
    let mut desk = Desk::new(with_parts(&[]));
    desk.cable.is_mute = true;
    desk.plug_in();
    desk.pass(60);
    assert_eq!(desk.chat, []);
    assert!(!desk.is_open);
    assert_eq!(desk.arrivals.deadline(), None, "nobody asks for ever");

    // It answers now and then.
    let mut desk = Desk::new(with_parts(&[THERMOMETER]));
    desk.cable.is_unanswered = |request| matches!(request, Request::Network);
    desk.plug_in();
    desk.pass(5);
    desk.cable.is_unanswered = |_| false;
    desk.pass(5);
    assert_eq!(names(&desk.last()), ["temperature", "humidity"]);
}

#[test]
fn it_waits_for_the_port_and_gives_way() {
    let mut desk = Desk::new(with_parts(&[LIGHT_SENSOR]));
    // Until then it has no key, so the talk goes on.
    desk.works_after = 8;
    desk.is_free = false;
    desk.plug_in();
    desk.pass(5);
    assert!(!desk.is_open);
    desk.is_free = true;
    desk.pass(1);
    assert!(desk.is_open);
    let close = desk.arrivals.give_way(PORT);
    assert_eq!(close, Some(SerialRequest::Close { port: PORT }));
    assert_eq!(desk.arrivals.give_way(PORT), None, "it is closed already");
    desk.is_free = false;
    desk.pass(10);
    assert_eq!(desk.chat, []);
    desk.is_free = true;
    desk.pass(10);
    assert_eq!(names(&desk.last()), ["light"]);

    // What it said stays when somebody uses the port later.
    assert_eq!(desk.arrivals.give_way(PORT), None);
    assert_eq!(desk.arrivals.show_all(&desk.devices).len(), 1);
    desk.arrivals.unplugged(PORT);
    desk.plug_in();
    desk.pass(10);
    assert_eq!(desk.chat.len(), 2);
}

/// It can need another Wi-Fi right away, because EvolOS does not reach it in this one.
#[test]
fn a_device_that_was_paired_says_where_it_is_now() {
    let (mut desk, first) = Desk::met(with_parts(&[THERMOMETER]));
    let key = desk.cable.device.key();
    desk.devices.add(key, "Attic", &[]).unwrap();
    desk.cable.device.over_cable(Request::Join(access()));
    let own = ["fe80::1".parse().unwrap()];
    let own = evolos_device::Addresses::from_slice(&own).unwrap();
    desk.cable
        .device
        .node
        .network_connected(desk.cable.device.node.network().0, &own, -50);
    desk.arrivals.forget(PORT);
    assert_eq!(desk.arrivals.show_all(&desk.devices), []);
    desk.pass(10);
    let met = desk.last();
    assert_eq!(met.known, Some(key));
    assert!(met.number > first.number);
    assert!(matches!(met.network.link, Link::Connected { .. }));
    assert!(desk.rejoin(met.number).is_ok());
    assert_eq!(desk.chat.len(), 2, "it says it once");
}

#[test]
fn a_yes_counts_only_for_what_the_person_saw() {
    let (mut desk, first) = Desk::met(with_parts(&[THERMOMETER]));
    let known = || PairWifi::Known("Home".into());
    let agreed = desk.agree(Some(first.number), known()).unwrap();
    assert_eq!(agreed.key, Some(desk.cable.device.key()));
    assert_eq!(agreed.functions, [bus()]);
    // A new chat hears the same again.
    let again = desk.arrivals.show_all(&desk.devices);
    assert_eq!(again, [DevicesEvent::Met(first.clone().into())]);

    // Somebody paired it in the meantime, for example on another computer.
    desk.devices
        .add(desk.cable.device.key(), "Attic", &[])
        .unwrap();
    let refused = desk.agree(Some(first.number), known()).unwrap_err();
    let (PairingProblem::Changed, Some(second)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(second.known, Some(desk.cable.device.key()));
    assert_ne!(second.number, first.number);
    let agreed = desk.agree(Some(second.number), known()).unwrap();
    assert_eq!(agreed.name.as_deref(), Some("Attic"), "it keeps its name");

    // Another port, or a device that is gone.
    desk.arrivals.unplugged(PORT);
    let refused = Err((PairingProblem::Changed, None));
    assert_eq!(desk.agree(Some(second.number), known()), refused);
    assert_eq!(desk.rejoin(second.number), refused);
    desk.plug_in();
    assert_eq!(desk.agree(Some(second.number), known()), refused);
    desk.pass(10);
    let third = desk.last();
    assert!(third.number > second.number, "never an old number again");
}

/// The device was paired here, and another computer keeps the list.
fn handed_on() -> (Desk, PublicKey) {
    let (mut desk, met) = Desk::met(with_parts(&[THERMOMETER]));
    let key = desk.cable.device.key();
    assert!(desk.agree(Some(met.number), PairWifi::Keep).is_ok());
    desk.arrivals.hand_on(1, PORT, key, desk.now);
    desk.pass(60);
    assert_eq!(desk.chat.len(), 1, "nobody knows yet whether it is added");
    (desk, key)
}

fn hears(desk: &mut Desk, event: &DevicesEvent) {
    desk.arrivals.told(event, desk.now);
}

#[test]
fn a_device_that_another_computer_added_counts_as_known() {
    let (mut desk, device) = handed_on();
    hears(&mut desk, &DevicesEvent::Paired { id: 2, device });
    desk.pass(5);
    assert_eq!(desk.chat.len(), 1, "that was another one");
    hears(&mut desk, &DevicesEvent::Paired { id: 1, device });
    desk.pass(10);
    let met = desk.last();
    assert_eq!((met.known, desk.chat.len()), (Some(device), 2));
    assert!(desk.rejoin(met.number).is_ok());

    // The copy of the list has it, and then a person removes it.
    desk.devices.add(device, "Attic", &[]).unwrap();
    desk.pass(1);
    assert_eq!(desk.arrivals.deadline(), None);
    desk.devices = Devices::default();
    let news = desk.arrivals.show_all(&desk.devices);
    assert!(matches!(&news[..], [DevicesEvent::Met(met)] if met.known.is_none()));
}

#[test]
fn it_counts_as_known_only_for_a_while() {
    let is_known = |desk: &mut Desk| {
        desk.arrivals.unplugged(PORT);
        desk.plug_in();
        desk.pass(10);
        desk.last().known.is_some()
    };
    // Without the cable, the copy of the list has to know it.
    let (mut desk, device) = handed_on();
    hears(&mut desk, &DevicesEvent::Paired { id: 1, device });
    desk.pass(10);
    assert!(desk.last().known.is_some());
    assert!(!is_known(&mut desk));

    // The copy never comes.
    let (mut desk, device) = handed_on();
    hears(&mut desk, &DevicesEvent::Paired { id: 1, device });
    desk.pass(130);
    let news = desk.arrivals.show_all(&desk.devices);
    assert!(matches!(&news[..], [DevicesEvent::Met(met)] if met.known.is_none()));
    assert_eq!(desk.arrivals.deadline(), None);

    // Nobody added it, or nobody says anything, because the chat is a new one.
    let (mut desk, _) = handed_on();
    let problem = PairingProblem::Away;
    hears(&mut desk, &DevicesEvent::NotPaired { id: 1, problem });
    assert_eq!(desk.arrivals.deadline(), None);
    desk.pass(10);
    assert_eq!(desk.chat.len(), 2, "it says where it is now");
    assert!(!is_known(&mut desk), "one click adds it");
    let (mut desk, device) = handed_on();
    desk.pass(70);
    assert_eq!(desk.arrivals.deadline(), None);
    hears(&mut desk, &DevicesEvent::Paired { id: 1, device });
    assert!(!is_known(&mut desk));
}

/// The person unplugs it while the other computer has not answered yet.
#[test]
fn it_is_known_also_if_it_was_plugged_in_again_meanwhile() {
    let (mut desk, device) = handed_on();
    desk.arrivals.unplugged(PORT);
    desk.plug_in();
    desk.pass(10);
    assert_eq!(desk.last().known, None);
    hears(&mut desk, &DevicesEvent::Paired { id: 1, device });
    desk.pass(10);
    assert_eq!(desk.last().known, Some(device));
}

#[test]
fn only_a_known_device_can_join_again() {
    let (mut desk, met) = Desk::met(with_parts(&[THERMOMETER]));
    let key = desk.cable.device.key();
    let refused = desk.rejoin(met.number).unwrap_err();
    assert_eq!(refused.0, PairingProblem::Changed);

    desk.devices.add(key, "Attic", &[]).unwrap();
    let news = desk.arrivals.show_all(&desk.devices);
    let [DevicesEvent::Met(met)] = &news[..] else {
        panic!("{news:?}");
    };
    let agreed = Agreed {
        key: Some(key),
        functions: vec![],
        name: None,
        is_typed: false,
    };
    assert_eq!(desk.rejoin(met.number), Ok(agreed));
}

#[test]
fn beside_a_keyboard_nobody_gets_a_password_from_the_keys() {
    let known = || PairWifi::Known("Home".into());
    // The keyboard comes while EvolOS talks, or later.
    for before in [1, 10] {
        let mut desk = Desk::new(with_parts(&[THERMOMETER]));
        desk.plug_in();
        desk.pass(before);
        let old = desk.mets().last().map(|met| met.number);
        let news = desk.arrivals.beside_input(PORT, &desk.devices);
        desk.chat.extend(news);
        desk.pass(10);
        let met = desk.last();
        assert!(met.beside_input && Some(met.number) != old);
        let refused = Err((PairingProblem::BesideInput, None));
        assert_eq!(desk.agree(Some(met.number), known()), refused);
        assert_eq!(desk.agree(None, known()), refused, "also on the page");
        assert!(desk.agree(Some(met.number), PairWifi::Keep).is_ok());
        assert!(desk.agree(None, PairWifi::Typed(access())).is_ok());
        if let Some(old) = old {
            let refused = desk.agree(Some(old), known()).unwrap_err();
            assert_eq!(refused.0, PairingProblem::Changed);
        }
        // Only another port helps, also if EvolOS looks at the device again.
        desk.plug_in();
        desk.pass(10);
        assert!(desk.last().beside_input);
        desk.arrivals.unplugged(PORT);
        desk.plug_in();
        desk.pass(10);
        assert!(!desk.last().beside_input);
    }
    let mut desk = Desk::new(with_parts(&[]));
    let news = desk.arrivals.beside_input(PORT, &desk.devices);
    assert_eq!(news, None, "nothing is there");
}

#[test]
fn evolos_finds_a_name_by_what_a_device_measures() {
    for (parts, name) in [
        (&[LIGHT_SENSOR, THERMOMETER][..], "Thermometer"),
        (&[LIGHT_SENSOR], "Light sensor"),
        (&[MOTION_SENSOR], "Motion sensor"),
        (&[SCREEN], "Device"),
    ] {
        let device = with_parts(parts);
        if parts == [MOTION_SENSOR] {
            device.board.shine(MOTION_SENSOR);
        }
        let (mut desk, met) = Desk::met(device);
        for (number, expected) in [name.to_string(), format!("{name} 2"), format!("{name} 3")]
            .into_iter()
            .enumerate()
        {
            let agreed = desk.agree(Some(met.number), PairWifi::Keep).unwrap();
            assert_eq!(agreed.name, Some(expected.clone()));
            let key = PublicKey([number as u8; 32]);
            let expected = expected.to_uppercase();
            desk.devices.add(key, &expected, &[]).unwrap();
        }
    }
}

/// Whatever a device claims, a person can read it, and it is short.
#[test]
fn what_a_hostile_device_says_is_only_text() {
    use crate::{meeting::Meeting, tests::values};
    use evolos_device::{Found, Functions, Owners, Part, frame};

    let mut now = Duration::ZERO;
    let (mut meeting, _) = Meeting::new(PORT, now);
    let mut heard = meeting.event(&SerialEvent::Opened { port: PORT }, now);
    let mut ear = frame::Receiver::new();
    let said = loop {
        if let Some(end) = heard.end {
            let crate::meeting::End::Said(said) = end else {
                panic!("it answered everything");
            };
            break said;
        }
        let mut answers = Vec::new();
        for request in std::mem::take(&mut heard.driver) {
            let SerialRequest::Write { bytes, .. } = request else {
                continue;
            };
            for frame in bytes.iter().filter_map(|byte| ear.push::<Request>(*byte)) {
                let part = |address, name: &str| Part {
                    address,
                    name: name.try_into().unwrap(),
                    certain: true,
                    works: true,
                };
                let reply = match frame.content.unwrap() {
                    Request::Owners => Reply::Owners {
                        key: Some(PublicKey([1; 32])),
                        owners: Owners::new(),
                    },
                    Request::Functions => {
                        Reply::Functions(Functions::from_slice(&[bus()]).unwrap())
                    }
                    Request::Search => Reply::Found(
                        Found::from_slice(&[part(1, "MPU6050"), part(2, "odd"), part(3, "odd")])
                            .unwrap(),
                    ),
                    Request::Measure(1) => {
                        Reply::Measured(values(&[("temperature", "°C"), ("rotation x", "°/s")]))
                    }
                    Request::Measure(2) => Reply::Measured(values(&[
                        ("\n[Use it]", "x"),
                        ("", "x"),
                        ("light", "l\nx\""),
                        ("light", "lx"),
                    ])),
                    Request::Measure(_) => Reply::Measured(values(&[
                        ("a", ""),
                        ("b", ""),
                        ("c", ""),
                        ("d", ""),
                        ("e", ""),
                        ("f", ""),
                        ("g", ""),
                        ("h", ""),
                    ])),
                    _ => {
                        let status = evolos_device::NetworkStatus {
                            kept: None,
                            link: Link::Off,
                            change: Change::None,
                        };
                        Reply::Network(status)
                    }
                };
                let mut buffer = [0; frame::MAX_FRAME];
                let bytes = frame::write(frame.number, &reply, &mut buffer).unwrap();
                answers.extend_from_slice(bytes);
            }
        }
        now += Duration::from_millis(500);
        heard = match answers.is_empty() {
            true => meeting.time(now),
            false => {
                let (port, bytes) = (PORT, answers);
                meeting.event(&SerialEvent::Data { port, bytes }, now)
            }
        };
        assert!(now < Duration::from_secs(60), "it never ends");
    };
    let measures: Vec<&str> = said.measures.iter().map(|one| one.what.as_str()).collect();
    assert_eq!(
        measures,
        ["rotation x", "light", "a", "b", "c", "d", "e", "f"]
    );
    assert_eq!(said.measures[1].unit, "lx");
}
