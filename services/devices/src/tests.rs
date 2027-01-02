//! The service against the same code that runs on a real device, on a board
//! that exists only in memory.

use std::{net::SocketAddr, time::Duration};

use evolos_device::{
    Access, Function, Functions, Kind, Owner, Password, PublicKey, Pull, Refusal, Reply, Request,
    Right, Rights, VERSION, Value, Values, frame::Frame,
};
use evolos_embedded::{Asker, Node};
use evolos_fake_device::FakeBoard;
use evolos_protocol::{
    DeviceInfo, DeviceListRequest, DeviceProblem, DevicesEvent, DevicesRequest, FIRST_RIGHTS, Harm,
    MAX_DEVICES, MAX_SAID, MAX_TAGS, MAX_WIFI_RULES, Said, Tag, WifiName, read_tags, tags_text,
};
use evolos_unit::Part;

use crate::{Center, Devices, Input, NotAdded, OnStick, Output, Unreadable};

const KEY: PublicKey = PublicKey([7; 32]);
const LIGHT: &str = "garden light";
const LIGHT_PIN: u8 = 8;
const ALL: Rights = Rights::ALL;
/// The key of this EvolOS.
const ME: PublicKey = PublicKey([42; 32]);

/// EvolOS on one side, a device on the other, and a connection in memory.
struct Home {
    devices: Devices,
    node: Node<FakeBoard>,
    board: FakeBoard,
    now: Duration,
    /// Everything the device got.
    requests: Vec<Request>,
    events: Vec<DevicesEvent>,
    /// Requests that the device got, while its answers are lost.
    is_silent: bool,
}

pub(crate) fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

pub(crate) fn output(name: &str, pin: u8) -> Function {
    Function {
        name: name.try_into().unwrap(),
        pin,
        kind: Kind::Output {
            active_low: false,
            safe: false,
        },
    }
}

/// What a part measured, by its name and its unit.
pub(crate) fn values(all: &[(&str, &str)]) -> Values {
    let all = all.iter().map(|(what, unit)| Value {
        what: (*what).try_into().unwrap(),
        unit: (*unit).try_into().unwrap(),
        thousandths: 1000,
    });
    all.collect()
}

/// Reads both files of the stick: the list, and what it has for Automation.
pub(crate) fn load(center: &mut Center, list: &[u8], record: &[u8]) {
    assert_eq!(center.loaded(list, true), Ok(true));
    if center.automation_loaded(record, true) == Ok(false) {
        // `OnStick` does not hand it on yet.
        let seat = center.devices.seat_mut();
        seat.load_follower(record).unwrap();
        center.look();
    }
}

fn button() -> Function {
    Function {
        name: "button".try_into().unwrap(),
        pin: 9,
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    }
}

fn said(harm: Harm) -> Said {
    Said {
        about: "lamp at the gate".into(),
        harm,
    }
}

impl Home {
    fn new() -> Home {
        let board = FakeBoard::default();
        let mut devices = Devices::default();
        devices.add(KEY, "Workshop", &[]).unwrap();
        let mut home = Home {
            devices,
            node: Node::start(board.clone()),
            board,
            now: Duration::from_secs(100),
            requests: Vec::new(),
            events: Vec::new(),
            is_silent: false,
        };
        home.own(ALL);
        home
    }

    /// What the device lets this EvolOS do. Only the cable changes it.
    fn own(&mut self, rights: Rights) {
        let owner = Owner {
            key: ME,
            name: "EvolOS".try_into().unwrap(),
            rights,
        };
        let reply = self.ask(Asker::Cable, 0, Request::AddOwner(owner));
        assert!(!matches!(reply, Reply::Refused(_)), "{reply:?}");
    }

    /// Connected, with all rights, a harmless light and a button.
    fn ready() -> Home {
        let mut home = Home::new();
        home.connect();
        home.allow(ALL);
        home.describe(vec![output(LIGHT, LIGHT_PIN), button()]);
        home.say(LIGHT, said(Harm::Harmless));
        home.requests.clear();
        home.events.clear();
        home
    }

    fn input(&mut self, input: Input) {
        let mut waiting = self.devices.handle(input, self.now);
        while !waiting.is_empty() {
            let mut next = Vec::new();
            for output in waiting {
                match output {
                    Output::Chat(event) => self.events.push(event),
                    Output::Disconnect(_)
                    | Output::HangUp(_)
                    | Output::Leave { .. }
                    | Output::LeaveLater { .. }
                    | Output::Measured(_) => {}
                    Output::Control { .. } => panic!("Automation asked for nothing"),
                    Output::Keys(_) => panic!("nothing moves"),
                    Output::Send {
                        device,
                        number,
                        request,
                    } => {
                        self.requests.push((*request).clone());
                        let reply = Box::new(self.ask_node(number, *request));
                        if !self.is_silent {
                            let input = Input::Reply {
                                device,
                                number,
                                reply,
                            };
                            next.extend(self.devices.handle(input, self.now));
                        }
                    }
                }
            }
            waiting = next;
        }
    }

    fn ask_node(&mut self, number: u16, request: Request) -> Reply {
        self.ask(Asker::Owner(ME), number, request)
    }

    fn ask(&mut self, asker: Asker, number: u16, request: Request) -> Reply {
        let frame = Frame {
            version: VERSION,
            number,
            content: Some(request),
        };
        self.node.answer(asker, &frame)
    }

    fn connect(&mut self) {
        self.input(Input::Connected {
            device: KEY,
            address: address("192.168.1.40:4000"),
        });
    }

    fn chat(&mut self, request: DevicesRequest) -> Option<DevicesEvent> {
        self.input(Input::Chat(request));
        self.events.last().cloned()
    }

    fn allow(&mut self, rights: Rights) {
        self.chat(DevicesRequest::Allow {
            device: KEY,
            rights,
        });
    }

    fn say(&mut self, function: &str, said: Said) {
        self.chat(DevicesRequest::Say {
            device: KEY,
            function: function.into(),
            said,
        });
    }

    fn describe(&mut self, functions: Vec<Function>) -> Option<DevicesEvent> {
        self.chat(DevicesRequest::Describe {
            id: 1,
            device: KEY,
            functions,
        })
    }

    fn switch(&mut self, on: bool, agreed: bool) -> Option<DevicesEvent> {
        self.chat(DevicesRequest::Switch {
            id: 2,
            device: KEY,
            function: LIGHT.into(),
            on,
            agreed,
        })
    }

    fn read(&mut self, function: &str) -> Option<DevicesEvent> {
        self.chat(DevicesRequest::Read {
            id: 3,
            device: KEY,
            function: function.into(),
        })
    }

    /// Somebody else changes the description, for example over the cable.
    fn describe_over_cable(&mut self, functions: &[Function]) {
        let functions = Functions::from_slice(functions).unwrap();
        let reply = self.ask(Asker::Cable, 0, Request::Describe(functions));
        assert!(matches!(reply, Reply::Described(_)));
    }

    fn pin(&self, pin: u8) -> Option<bool> {
        self.board.pin(pin)
    }

    /// What the list shows now, as a chat that just started gets it.
    fn shown(&mut self) -> (DeviceInfo, Vec<DevicesEvent>) {
        let mut all = self
            .devices
            .handle(Input::ChatConnected, self.now)
            .into_iter()
            .map(|output| match output {
                Output::Chat(event) => event,
                other => panic!("{other:?}"),
            });
        assert!(matches!(all.next(), Some(DevicesEvent::Folders(_))));
        assert_eq!(all.next(), Some(DevicesEvent::Unit(None)));
        let Some(DevicesEvent::Device(info)) = all.next() else {
            panic!("no device");
        };
        (info, all.collect())
    }

    fn said_about(&mut self, name: &str) -> Said {
        let (_, functions) = self.shown();
        let mut all = functions.into_iter().filter_map(|event| match event {
            DevicesEvent::Function { function, .. } => Some(function),
            _ => None,
        });
        all.find(|info| info.function.name == name).unwrap().said
    }

    fn has_switched(&self) -> bool {
        let mut all = self.requests.iter();
        all.any(|request| matches!(request, Request::Switch { .. }))
    }
}

fn failed(id: u32, problem: DeviceProblem) -> Option<DevicesEvent> {
    Some(DevicesEvent::Failed { id, problem })
}

#[test]
fn a_light_is_described_and_switched() {
    let mut home = Home::new();
    home.connect();
    home.allow(ALL);
    let described = home.describe(vec![output(LIGHT, LIGHT_PIN)]);
    assert_eq!(
        described,
        Some(DevicesEvent::Described {
            id: 1,
            cautions: vec![]
        })
    );
    for on in [true, false] {
        let state = home.switch(on, true);
        assert_eq!(state, Some(DevicesEvent::State { id: 2, on }));
        assert_eq!(home.pin(LIGHT_PIN), Some(on));
    }
    let (info, _) = home.shown();
    assert_eq!((info.chip.as_str(), info.functions), ("Fake", 1));
    assert!(info.is_connected && info.last_contact == Some(home.now));
}

#[test]
fn no_right_includes_another() {
    let only = |right| Rights {
        observe: right == Right::Observe,
        control: right == Right::Control,
        develop: right == Right::Develop,
    };
    let rights = [Right::Observe, Right::Control, Right::Develop];
    for given in rights {
        let mut home = Home::ready();
        home.allow(only(given));
        home.requests.clear();
        let results = [
            (Right::Observe, home.read("button")),
            (Right::Control, home.switch(true, true)),
            (Right::Develop, home.describe(vec![output("fan", 3)])),
        ];
        for (needed, result) in results {
            let is_missing = matches!(
                result,
                Some(DevicesEvent::Failed { problem: DeviceProblem::Missing(right), .. })
                    if right == needed
            );
            assert_eq!(is_missing, needed != given, "{given:?}: {result:?}");
        }
        assert_eq!(home.has_switched(), given == Right::Control);
    }
    let mut home = Home::ready();
    home.allow(Rights {
        observe: false,
        control: false,
        develop: false,
    });
    home.requests.clear();
    home.switch(true, true);
    home.read("button");
    assert_eq!(home.requests, [], "nothing may arrive at the device");
}

/// Even if EvolOS made a mistake, the device keeps to its own list.
#[test]
fn the_device_sets_the_limit() {
    let mut home = Home::ready();
    home.own(FIRST_RIGHTS);
    let refused = |right| DeviceProblem::Refused(Refusal::NotAllowed(right));
    assert_eq!(home.switch(true, true), failed(2, refused(Right::Control)));
    assert_eq!(home.pin(LIGHT_PIN), Some(false));
    let described = home.describe(vec![output("fan", 3)]);
    assert_eq!(described, failed(1, refused(Right::Develop)));
    let state = home.read(LIGHT);
    assert_eq!(state, Some(DevicesEvent::State { id: 3, on: false }));
}

#[test]
fn after_pairing_a_device_can_only_be_observed() {
    let mut home = Home::new();
    assert_eq!(home.shown().0.rights, FIRST_RIGHTS);
    assert_eq!((FIRST_RIGHTS.control, FIRST_RIGHTS.develop), (false, false));
}

#[test]
fn only_what_is_harmless_works_without_a_yes() {
    for harm in [Harm::Unknown, Harm::Possible] {
        let mut home = Home::ready();
        home.say(LIGHT, said(harm));
        assert_eq!(home.switch(true, false), failed(2, DeviceProblem::Consent));
        assert!(!home.has_switched());
        let state = home.switch(true, true);
        assert_eq!(state, Some(DevicesEvent::State { id: 2, on: true }));
    }
    let state = Home::ready().switch(true, false);
    assert_eq!(state, Some(DevicesEvent::State { id: 2, on: true }));
}

#[test]
fn the_measured_state_counts_and_not_the_wish() {
    let mut home = Home::ready();
    home.board.force(LIGHT_PIN, false);
    let state = home.switch(true, false);
    assert_eq!(state, Some(DevicesEvent::State { id: 2, on: false }));
}

#[test]
fn another_description_stops_everything_until_a_person_accepts_it() {
    let mut home = Home::ready();
    let heater = [output(LIGHT, 5), button()];
    home.describe_over_cable(&heater);
    home.requests.clear();
    // The connection never broke, so only the look before switching notices it.
    assert_eq!(home.switch(true, true), failed(2, DeviceProblem::Changed));
    assert!(!home.has_switched());
    assert_eq!(home.pin(5), Some(false));
    let changed = DevicesEvent::Changed {
        device: KEY,
        functions: heater.to_vec(),
    };
    assert!(home.shown().1.contains(&changed));

    // Accepting something else than the device has does nothing.
    let mut accept = |functions: &[Function]| {
        home.chat(DevicesRequest::Accept {
            device: KEY,
            functions: functions.to_vec(),
        });
        home.switch(true, true)
    };
    let other = [output(LIGHT, 6), button()];
    assert_eq!(accept(&other), failed(2, DeviceProblem::Changed));
    let state = accept(&heater);
    assert_eq!(state, Some(DevicesEvent::State { id: 2, on: true }));
    // The light is on another pin, so nobody knows any more what it is.
    assert_eq!(home.said_about(LIGHT), Said::default());
}

#[test]
fn what_a_person_said_stays_with_the_same_function() {
    let mut home = Home::ready();
    home.describe(vec![output("fan", 3), output(LIGHT, LIGHT_PIN)]);
    assert_eq!(home.said_about(LIGHT), said(Harm::Harmless));
    assert_eq!(home.said_about("fan"), Said::default());
}

#[test]
fn nobody_claims_to_know_what_became_of_a_lost_switch() {
    let mut home = Home::ready();
    home.is_silent = true;
    home.switch(true, false);
    let late = home.requests.len();
    home.now += Duration::from_secs(6);
    home.input(Input::Nothing);
    // The device only got the question for its functions, so nothing happened.
    let last = home.events.last().cloned();
    assert_eq!(last, failed(2, DeviceProblem::Unreachable));
    assert_eq!(home.requests.len(), late);

    let mut home = Home::ready();
    let sent = home.devices.handle(
        Input::Chat(DevicesRequest::Switch {
            id: 2,
            device: KEY,
            function: LIGHT.into(),
            on: true,
            agreed: false,
        }),
        home.now,
    );
    let [Output::Send { number, .. }] = sent[..] else {
        panic!("{sent:?}");
    };
    let functions = home.ask_node(number, Request::Functions);
    let sent = home.devices.handle(
        Input::Reply {
            device: KEY,
            number,
            reply: Box::new(functions),
        },
        home.now,
    );
    let [Output::Send { request, .. }] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert!(matches!(**request, Request::Switch { .. }));
    home.input(Input::Lost(KEY));
    let last = home.events.last().cloned();
    assert_eq!(last, failed(2, DeviceProblem::Unconfirmed));
    // Coming back reads the state and never switches again.
    home.connect();
    assert!(!home.has_switched());
    assert!(home.requests.contains(&Request::Read {
        name: LIGHT.try_into().unwrap()
    }));
}

#[test]
fn a_late_answer_belongs_to_nothing() {
    let mut home = Home::ready();
    for number in 0..200 {
        home.input(Input::Reply {
            device: KEY,
            number,
            reply: Box::new(Reply::State { on: true }),
        });
    }
    assert_eq!(home.events, []);
}

#[test]
fn a_right_taken_back_counts_at_once() {
    let mut home = Home::ready();
    let request = DevicesRequest::Switch {
        id: 2,
        device: KEY,
        function: LIGHT.into(),
        on: true,
        agreed: true,
    };
    let sent = home.devices.handle(Input::Chat(request), home.now);
    let [Output::Send { number, .. }] = sent[..] else {
        panic!("{sent:?}");
    };
    home.allow(FIRST_RIGHTS);
    let reply = Box::new(home.ask_node(number, Request::Functions));
    home.input(Input::Reply {
        device: KEY,
        number,
        reply,
    });
    let missing = DeviceProblem::Missing(Right::Control);
    assert_eq!(home.events.last().cloned(), failed(2, missing));
    assert!(!home.has_switched());
}

#[test]
fn a_device_tells_where_else_it_can_be_reached() {
    let mut home = Home::ready();
    let access = Access {
        name: "Home".try_into().unwrap(),
        password: Password("a long password".try_into().unwrap()),
    };
    let reply = home.ask(Asker::Cable, 0, Request::Join(access));
    assert!(matches!(reply, Reply::Network(_)));
    let mut say_places = |places: [&str; 2]| {
        let places = places.map(|place| place.parse().unwrap());
        home.node
            .network_connected(home.node.network().0, &places.into_iter().collect(), -50);
        home.connect();
        let known = home.devices.addresses(KEY).to_vec();
        known.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let old = "192.168.1.40:4000";
    // Its address of IPv6 never changes, so it is tried next.
    assert_eq!(
        say_places(["192.168.1.41", "fe80::1"]),
        ["[fe80::1]:48630", "192.168.1.41:48630", old]
    );
    // If only the old way works, nothing puts the other one first again.
    let known = [old, "[fe80::1]:48630", "192.168.1.41:48630"];
    assert_eq!(say_places(["192.168.1.41", "fe80::1"]), known);
}

#[test]
fn the_key_counts_and_not_the_address() {
    let mut home = Home::ready();
    let places = [
        "10.0.0.9:4000",
        "[fe80::1234]:4000",
        "[2001:db8::7]:4000",
        "192.168.1.40:4000",
        "[fd00::5]:4000",
    ];
    for place in places {
        home.input(Input::Connected {
            device: KEY,
            address: address(place),
        });
        assert_eq!(home.shown().0.address, Some(address(place)));
        assert_eq!(home.said_about(LIGHT), said(Harm::Harmless));
    }
    let known = home.devices.addresses(KEY);
    let expected = places.iter().rev().take(4).map(|place| address(place));
    assert!(known.iter().copied().eq(expected), "{known:?}");

    // The form of IPv6 for an address of IPv4 is the same place.
    home.input(Input::Connected {
        device: KEY,
        address: address("[::ffff:192.168.1.40]:4000"),
    });
    let known = home.devices.addresses(KEY);
    assert_eq!(known[0], address("192.168.1.40:4000"));
    assert_eq!(known.len(), 4);

    // A stranger at the same address is not in the list.
    home.events.clear();
    home.requests.clear();
    home.input(Input::Connected {
        device: PublicKey([8; 32]),
        address: address("192.168.1.40:4000"),
    });
    assert_eq!((home.events.len(), home.requests.len()), (0, 0));
}

#[test]
fn the_list_has_limits() {
    let mut devices = Devices::default();
    let key = |index: usize| {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&(index as u64).to_le_bytes());
        PublicKey(key)
    };
    for index in 0..MAX_DEVICES {
        devices
            .add(key(index), &format!("Device {index}"), &[])
            .unwrap();
    }
    let full = devices.add(PublicKey([99; 32]), "One more", &[]);
    assert_eq!(full, Err(NotAdded::Full));
    assert_eq!(devices.add(key(0), "New", &[]), Err(NotAdded::Known));

    let mut devices = Devices::default();
    devices.add(KEY, "Workshop", &[]).unwrap();
    for name in ["workshop", "", " x", "a\nb", "<tool_call>", &"x".repeat(25)] {
        let result = devices.add(PublicKey([1; 32]), name, &[]);
        assert_eq!(result, Err(NotAdded::Name), "{name}");
    }
}

#[test]
fn tags_sort_and_give_no_rights() {
    let mut home = Home::new();
    home.connect();
    let rights = home.shown().0.rights;
    let mut tag = |tags: Vec<Tag>| {
        home.chat(DevicesRequest::Tag { device: KEY, tags });
        let info = home.shown().0;
        assert_eq!(info.rights, rights);
        tags_text(&info.tags)
    };
    let own = read_tags("Place: Berlin, control").unwrap();
    assert_eq!(tag(own.clone()), "Place: Berlin, control");
    let twice = [own.clone(), read_tags("place: Bonn").unwrap()].concat();
    assert_eq!(tag(twice), "place: Bonn, control");
    let not_valid = Tag {
        group: None,
        value: "a, b".into(),
    };
    assert_eq!(tag(vec![not_valid]), "place: Bonn, control");
    let many = (0..=MAX_TAGS).map(|index| Tag::read(&format!("t{index}")).unwrap());
    assert_eq!(tag(many.collect()), "place: Bonn, control");
    assert_eq!(tag(Vec::new()), "");
}

#[test]
fn a_person_cannot_say_too_much() {
    let mut home = Home::ready();
    for about in ["x".repeat(MAX_SAID + 1), "a\nb".into()] {
        let harm = Harm::Harmless;
        home.say(LIGHT, Said { about, harm });
        assert_eq!(home.said_about(LIGHT), said(Harm::Harmless));
    }
    home.say(
        LIGHT,
        Said {
            about: "ü".repeat(MAX_SAID),
            harm: Harm::Possible,
        },
    );
    assert_eq!(home.said_about(LIGHT).harm, Harm::Possible);
}

#[test]
fn wishes_that_make_no_sense_are_refused() {
    let mut home = Home::ready();
    let unknown = DeviceProblem::UnknownFunction;
    assert_eq!(home.read("pin 8"), failed(3, unknown));
    home.say("button", said(Harm::Harmless));
    let switch = DevicesRequest::Switch {
        id: 4,
        device: KEY,
        function: "button".into(),
        on: true,
        agreed: true,
    };
    assert_eq!(home.chat(switch), failed(4, DeviceProblem::NotAnOutput));
    let read = DevicesRequest::Read {
        id: 5,
        device: PublicKey([9; 32]),
        function: LIGHT.into(),
    };
    assert_eq!(home.chat(read), failed(5, DeviceProblem::UnknownDevice));
    let many = home.describe(vec![button(); 17]);
    assert_eq!(many, failed(1, DeviceProblem::TooMany));
    let twice = home.describe(vec![button(), button()]);
    let is_refused = matches!(
        twice,
        Some(DevicesEvent::Failed {
            problem: DeviceProblem::Refused(Refusal::Description { index: 1, .. }),
            ..
        })
    );
    assert!(is_refused, "{twice:?}");
}

#[test]
fn a_removed_device_is_forgotten() {
    let mut home = Home::ready();
    let request = DevicesRequest::Remove { device: KEY };
    let outputs = home.devices.handle(Input::Chat(request), home.now);
    assert_eq!(
        outputs,
        [
            Output::Chat(DevicesEvent::Removed(KEY)),
            // The connection ends after the device forgot its Wi-Fi.
            Output::Leave {
                device: KEY,
                number: 7
            }
        ]
    );
    home.requests.clear();
    home.connect();
    assert_eq!(home.requests, []);
    let gone = home.switch(true, true);
    assert_eq!(gone, failed(2, DeviceProblem::UnknownDevice));
}

/// A device that was taken over answers what it wants.
#[test]
fn no_answer_of_a_device_does_harm() {
    let mut state = 1u32;
    let mut random = move |most: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) % most
    };
    let mut home = Home::ready();
    let odd = |name: &str| {
        let function = output(name, 1);
        Reply::Functions(Functions::from_slice(&[function.clone(), function]).unwrap())
    };
    let known = Functions::from_slice(&[output(LIGHT, LIGHT_PIN), button()]).unwrap();
    let replies = [
        Reply::State { on: true },
        odd("same"),
        odd("<tool_call>"),
        Reply::Functions(Functions::new()),
        Reply::Functions(known),
        Reply::Described(Default::default()),
        Reply::Refused(Refusal::NotUnderstood),
    ];
    let mut waiting: Vec<u16> = Vec::new();
    for _ in 0..20_000 {
        home.now += Duration::from_millis(random(900).into());
        let input = match random(8) {
            0 => Input::Lost(KEY),
            1 => Input::Connected {
                device: KEY,
                address: address("[fd00::5]:4000"),
            },
            2 => Input::Nothing,
            3 | 4 => Input::Chat(DevicesRequest::Switch {
                id: 2,
                device: KEY,
                function: LIGHT.into(),
                on: true,
                agreed: random(2) == 0,
            }),
            _ => Input::Reply {
                device: KEY,
                number: waiting.pop().unwrap_or_default(),
                reply: Box::new(replies[random(replies.len() as u32) as usize].clone()),
            },
        };
        for output in home.devices.handle(input, home.now) {
            match output {
                Output::Send { number, .. } => waiting.push(number),
                Output::Chat(DevicesEvent::Changed { functions, .. }) => {
                    assert!(functions.iter().all(|one| one.name != "<tool_call>"));
                }
                _ => {}
            }
        }
        assert!(
            home.devices
                .deadline()
                .is_none_or(|at| at + Duration::from_secs(60) > home.now)
        );
    }
}

#[test]
fn a_restart_keeps_what_a_person_decided() {
    let mut home = Home::ready();
    let tags = read_tags("Place: Berlin, spare").unwrap();
    home.chat(DevicesRequest::Tag { device: KEY, tags });
    home.chat(DevicesRequest::Folders(vec!["Place".into(), "Type".into()]));
    let before = home.shown();
    home.devices.load(&home.devices.save()).unwrap();
    let after = home.shown();
    assert!(!after.0.is_connected);
    let kept = |info: &DeviceInfo| (info.rights, info.address, tags_text(&info.tags));
    assert_eq!(kept(&after.0), kept(&before.0));
    assert_eq!(home.said_about(LIGHT), said(Harm::Harmless));
    // The device is still the same, so it works at once.
    home.connect();
    assert_eq!(
        home.switch(true, false),
        Some(DevicesEvent::State { id: 2, on: true })
    );
    let all = home.devices.handle(Input::ChatConnected, home.now);
    let folders = DevicesEvent::Folders(vec!["Place".into(), "Type".into()]);
    assert_eq!(all[0], Output::Chat(folders));
}

#[test]
fn a_change_during_the_restart_is_noticed() {
    let mut home = Home::ready();
    let data = home.devices.save();
    home.devices.load(&data).unwrap();
    home.describe_over_cable(&[output(LIGHT, 5)]);
    home.connect();
    assert_eq!(home.switch(true, true), failed(2, DeviceProblem::Changed));
}

#[test]
fn the_longest_list_fits_on_the_stick() {
    let mut devices = Devices::default();
    let long = "ü".repeat(MAX_SAID);
    for index in 0..MAX_DEVICES {
        let mut key = [255; 32];
        key[..2].copy_from_slice(&(index as u16).to_le_bytes());
        let key = PublicKey(key);
        let name = format!("{index:03}{}", "x".repeat(21));
        let addresses: Vec<_> = (1..=4)
            .map(|last| {
                address(&format!(
                    "[ffff:ffff:ffff:ffff:ffff:ffff:ffff:{last}]:65535"
                ))
            })
            .collect();
        devices.add(key, &name, &addresses).unwrap();
        let tags = (0..MAX_TAGS).map(|tag| Tag {
            group: Some(format!("{tag}{}", "x".repeat(31))),
            value: "x".repeat(32),
        });
        let request = DevicesRequest::Tag {
            device: key,
            tags: tags.collect(),
        };
        devices.handle(Input::Chat(request), Duration::ZERO);
        let functions: Vec<Function> = (0..evolos_device::MAX_FUNCTIONS as u8)
            .map(|pin| output(&format!("{pin:02}{}", "x".repeat(22)), pin))
            .collect();
        devices.know(key, &functions, &long);
    }
    for index in 0..MAX_WIFI_RULES {
        let place = (index > 0).then(|| Tag {
            group: Some(format!("{index:02}{}", "x".repeat(30))),
            value: "x".repeat(32),
        });
        let network = Some(WifiName("x".repeat(32)));
        let id = 1;
        let request = DevicesRequest::SetWifi { id, place, network };
        let outputs = devices.handle(Input::Chat(request), Duration::ZERO);
        assert_eq!(
            outputs.last(),
            Some(&Output::Chat(DevicesEvent::Done { id }))
        );
    }
    let data = devices.save();
    assert!(data.len() <= evolos_saved::DEVICES.most, "{}", data.len());
    let mut again = Devices::default();
    again.load(&data).unwrap();
    assert!(again.save() == data);
}

#[test]
fn a_damaged_list_is_not_replaced() {
    let mut home = Home::ready();
    let data = home.devices.save();
    let mut newer = data.clone();
    newer[0] = 2;
    for bad in [
        &newer[..],
        &data[..data.len() - 1],
        &[1, 255, 255],
        &[data.clone(), vec![0]].concat(),
    ] {
        assert_eq!(home.devices.load(bad), Err(Unreadable));
        assert_eq!(home.devices.save(), data);
    }
    // Every other change in the file does no harm.
    for place in 1..data.len() {
        for bits in [0x01, 0x80, 0xFF] {
            let mut broken = data.clone();
            broken[place] ^= bits;
            let mut devices = Devices::default();
            let _ = devices.load(&broken);
            devices.handle(Input::ChatConnected, Duration::ZERO);
        }
    }
    home.devices.load(&[]).unwrap();
    let shown = home.devices.handle(Input::ChatConnected, home.now);
    let is_device = |one: &Output| matches!(one, Output::Chat(DevicesEvent::Device(_)));
    // The folders, the unit and the rules for the Wi-Fi, all of them empty.
    assert!(shown.len() == 3 && !shown.iter().any(is_device));
}

/// Everything the storage is told now, as a list for each save.
fn saved(stick: &mut OnStick, devices: &Devices) -> Vec<Vec<u8>> {
    let (mut lists, mut list) = (vec![], vec![]);
    while let Some(DeviceListRequest::Save { data, last }) = stick.next_request(devices) {
        list.extend(data);
        if last {
            lists.push(std::mem::take(&mut list));
        }
    }
    assert_eq!(list, [], "a list was not sent to its end");
    lists
}

#[test]
fn a_new_list_never_replaces_one_that_was_not_seen() {
    let mut old = Devices::default();
    old.add(KEY, "Balcony", &[]).unwrap();
    let list = old.save();

    let (mut stick, mut devices) = (OnStick::default(), Devices::default());
    stick.changed();
    assert_eq!(stick.next_request(&devices), None, "nothing was read yet");
    let (first, rest) = list.split_at(5);
    assert_eq!(stick.receive(first, false, &mut devices), Ok(false));
    assert_eq!(devices.count(), 0);
    assert_eq!(stick.receive(rest, true, &mut devices), Ok(true));
    assert_eq!(devices.save(), list);
    stick.changed();
    assert_eq!(saved(&mut stick, &devices), [] as [Vec<u8>; 0]);

    devices.add(ME, "Cellar", &[]).unwrap();
    stick.changed();
    assert_eq!(saved(&mut stick, &devices), [devices.save()]);

    // A new storage has the list from before the last change.
    stick.storage_connected();
    stick.changed();
    assert_eq!(stick.next_request(&devices), None);
    assert_eq!(stick.receive(&list, true, &mut devices), Ok(false));
    assert_eq!(devices.count(), 2);
    assert_eq!(saved(&mut stick, &devices), [devices.save()]);

    // Another EvolOS has written this one.
    stick.storage_connected();
    assert_eq!(stick.receive(&[200], true, &mut devices), Err(Unreadable));
    stick.changed();
    assert_eq!(stick.next_request(&devices), None);
}

#[test]
fn a_change_waits_until_a_long_list_is_sent() {
    let mut devices = Devices::default();
    for number in 0..MAX_DEVICES {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&number.to_le_bytes());
        let name = format!("Device {number}");
        devices.add(PublicKey(key), &name, &[]).unwrap();
    }
    let mut stick = OnStick::default();
    let mut nothing = Devices::default();
    assert_eq!(stick.receive(&[], true, &mut nothing), Ok(true));
    stick.changed();
    let Some(DeviceListRequest::Save { data, last: false }) = stick.next_request(&devices) else {
        panic!("the list is long");
    };
    let before = devices.save();
    devices.add(KEY, "One more", &[]).unwrap_err();
    let remove = DevicesRequest::Remove {
        device: PublicKey([0; 32]),
    };
    devices.handle(Input::Chat(remove), Duration::ZERO);
    stick.changed();
    let mut lists = saved(&mut stick, &devices);
    lists[0].splice(0..0, data);
    assert_eq!(lists, [before, devices.save()]);
}

#[test]
fn a_person_does_not_wait_for_the_news() {
    let mut home = Home::ready();
    home.chat(DevicesRequest::Watch(Some(KEY)));
    let handle = |home: &mut Home, input| {
        let outputs = home.devices.handle(input, home.now);
        outputs.into_iter().find_map(|output| match output {
            Output::Send {
                number, request, ..
            } => Some((number, *request)),
            _ => None,
        })
    };
    let (number, request) = handle(&mut home, Input::Nothing).unwrap();
    assert_eq!(request, Request::About, "the first of many questions");
    let wish = DevicesRequest::Switch {
        id: 9,
        device: KEY,
        function: LIGHT.into(),
        on: true,
        agreed: true,
    };
    assert_eq!(handle(&mut home, Input::Chat(wish)), None);
    let mut next = (number, request);
    for expected in ["Functions", "Switch"] {
        let reply = Box::new(home.ask_node(next.0, next.1));
        let input = Input::Reply {
            device: KEY,
            number: next.0,
            reply,
        };
        next = handle(&mut home, input).unwrap();
        assert!(format!("{:?}", next.1).starts_with(expected), "{next:?}");
    }
}
