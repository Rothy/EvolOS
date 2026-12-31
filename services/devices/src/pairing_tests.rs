//! Pairing with the code of a real device at the other end of the cable.

use std::{net::IpAddr, time::Duration};

use evolos_device::{
    Access, Addresses, Managers, Name, NetworkProblem, Password, PublicKey, Publisher, Reply,
    Request, Rights, frame::Receiver,
};
use evolos_fake_device::{FakeDevice, publisher, random};
use evolos_protocol::{
    MAX_SERIAL, PairWifi, PairingProblem, PairingStep, SerialEvent, SerialRequest,
};

use crate::{
    Agreed, Center, Effect,
    device::leading::Lead,
    managers_tests::Home,
    pairing::{Paired, Pairing, Progress, Wanted},
    tests::output,
};

const PORT: u32 = 3;

/// The device on a cable, with a Wi-Fi that has one password.
pub(crate) struct Cable {
    pub device: FakeDevice,
    pub password: &'static str,
    /// So many bytes of its answers get lost.
    lost: usize,
    pub is_mute: bool,
    /// Which requests get lost, and to which ones the answers do.
    pub is_dropped: fn(&Request) -> bool,
    pub is_unanswered: fn(&Request) -> bool,
    /// Everything that somebody asked.
    pub asked: Vec<Request>,
    ear: Receiver,
}

impl Cable {
    pub fn new() -> Cable {
        Cable::with(FakeDevice::new(&[output("light", 8)]))
    }

    pub fn with(device: FakeDevice) -> Cable {
        Cable {
            device,
            password: "a long password",
            lost: 0,
            is_mute: false,
            is_dropped: |_| false,
            is_unanswered: |_| false,
            asked: Vec::new(),
            ear: Receiver::new(),
        }
    }

    pub fn joins(&self) -> usize {
        let is_join = |one: &&Request| matches!(one, Request::Join(_));
        self.asked.iter().filter(is_join).count()
    }

    pub fn take(&mut self, request: &SerialRequest) -> Vec<SerialEvent> {
        let port = PORT;
        match request {
            SerialRequest::Open { .. } => vec![SerialEvent::Opened { port }],
            SerialRequest::Write { bytes, .. } => {
                assert!(bytes.len() <= MAX_SERIAL);
                let frames = bytes
                    .iter()
                    .filter_map(|byte| self.ear.push::<Request>(*byte));
                let new: Vec<Request> = frames.filter_map(|frame| frame.content).collect();
                let mut answers = b"boot: noise\0".to_vec();
                if !new.iter().any(self.is_dropped) {
                    let answer = self.device.arrived_by_cable(bytes);
                    if !new.iter().any(self.is_unanswered) {
                        answers.extend(answer);
                    }
                }
                self.asked.extend(new);
                let lost = self.lost.min(answers.len());
                self.lost -= lost;
                if self.is_mute {
                    answers.clear();
                }
                let parts = answers[lost.min(answers.len())..].chunks(9);
                let parts = parts.map(|bytes| SerialEvent::Data {
                    port,
                    bytes: bytes.into(),
                });
                parts.collect()
            }
            _ => Vec::new(),
        }
    }

    /// The radio of the device needs a while.
    pub fn use_radio(&mut self) {
        if let (_, Some(access)) = self.device.node.network() {
            if access.password.0 == self.password {
                let addresses: [IpAddr; 2] =
                    ["fe80::1".parse().unwrap(), "192.168.1.40".parse().unwrap()];
                let addresses = Addresses::from_slice(&addresses).unwrap();
                self.device
                    .node
                    .network_connected(self.device.node.network().0, &addresses, -50);
            } else {
                self.device
                    .node
                    .network_failed(self.device.node.network().0, NetworkProblem::Password);
            }
        }
    }
}

fn access(password: &str) -> Option<Access> {
    Some(Access {
        name: "Home".try_into().unwrap(),
        password: Password(password.try_into().unwrap()),
    })
}

fn wanted(access: Option<Access>) -> Wanted {
    Wanted {
        id: 1,
        port: PORT,
        name: Some("Balcony".into()),
        wifi: access.map_or(PairWifi::Keep, PairWifi::Typed),
        met: None,
        is_rejoin: false,
    }
}

/// Without having seen anything of the device.
fn agreed() -> Agreed {
    Agreed {
        name: Some("Balcony".into()),
        ..Agreed::default()
    }
}

const ME: PublicKey = PublicKey([9; 32]);
const PUBLISHER: u8 = 3;

fn pair(
    cable: &mut Cable,
    wanted: Wanted,
    me: PublicKey,
) -> (Result<Paired, PairingProblem>, Vec<PairingStep>) {
    pair_with(cable, wanted, |_| Some(Lead::alone(me)))
}

/// `lead` hears what the device was asked until then.
fn pair_with(
    cable: &mut Cable,
    wanted: Wanted,
    lead: impl Fn(&[Request]) -> Option<Lead>,
) -> (Result<Paired, PairingProblem>, Vec<PairingStep>) {
    let mut now = Duration::from_secs(50);
    let (first, publisher) = (lead(&[]).unwrap(), publisher(PUBLISHER));
    let (mut pairing, open) = Pairing::new(wanted, agreed(), first, publisher, 1, now);
    let mut requests = vec![open];
    let mut steps = Vec::new();
    let mut take = |progress: Progress, requests: &mut Vec<_>| {
        requests.extend(progress.driver);
        steps.extend(progress.step);
        progress.result
    };
    for round in 0..400 {
        for request in std::mem::take(&mut requests) {
            for event in cable.take(&request) {
                let progress = pairing.follow(lead(&cable.asked), now);
                if let Some(result) = take(progress, &mut requests) {
                    return (result, steps);
                }
                let progress = pairing.event(event, now);
                if let Some(result) = take(progress, &mut requests) {
                    let close = SerialRequest::Close { port: PORT };
                    assert_eq!(requests.last(), Some(&close));
                    assert_eq!(
                        pairing.time(now + Duration::from_secs(999), true),
                        Progress::default()
                    );
                    return (result, steps);
                }
            }
        }
        if requests.is_empty() {
            assert!(pairing.deadline() >= now);
            now = now.max(pairing.deadline());
            if round % 4 == 3 {
                cable.use_radio();
            }
            if let Some(result) = take(pairing.time(now, true), &mut requests) {
                return (result, steps);
            }
        }
    }
    panic!("it never ends");
}

#[test]
fn a_device_gets_its_wifi_its_owner_and_its_name() {
    let mut cable = Cable::new();
    let (result, steps) = pair(&mut cable, wanted(access("a long password")), ME);
    let paired = result.unwrap();
    assert_eq!(paired.key, cable.device.key());
    let places = ["[fe80::1]:48630", "192.168.1.40:48630"].map(|place| place.parse().unwrap());
    assert_eq!(paired.addresses, places);
    assert_eq!(
        steps,
        [
            PairingStep::Asking,
            PairingStep::Joining,
            PairingStep::Exchanging
        ]
    );
    assert_eq!(cable.device.node.rights(&ME), Some(Rights::ALL));
    let Reply::About(about) = cable.device.over_cable(Request::About) else {
        panic!("no answer");
    };
    assert_eq!(about.name, Name::try_from("Balcony").unwrap());

    // Once more, and it keeps its Wi-Fi.
    let again = pair(&mut cable, wanted(None), ME).0;
    assert_eq!(again, Ok(paired));
}

fn managers(cable: &mut Cable) -> Managers {
    match cable.device.over_cable(Request::Managers) {
        Reply::Managers(managers) => managers,
        other => panic!("{other:?}"),
    }
}

/// The person sits at the second one. The first one leads.
#[test]
fn a_device_at_the_cable_of_another_manager_gets_the_whole_unit() {
    let mut home = Home::with_unit(3, 0);
    home.join(1, "Kitchen");
    home.join(2, "Cellar");
    home.pass(5);
    let lead = home.pcs[1].center.devices.lead_at_cable().unwrap();
    let mut cable = Cable::new();
    let given = |_: &[Request]| Some(lead.clone());
    let (result, _) = pair_with(&mut cable, wanted(access("a long password")), given);
    assert_eq!(result.unwrap().key, cable.device.key());
    let list = managers(&mut cable);
    let keys: Vec<PublicKey> = list.all.iter().map(|one| one.key).collect();
    assert_eq!(keys.len(), 3);
    for at in 0..3 {
        assert!(keys.contains(&home.own_key(at)), "{at}");
        assert_eq!(
            cable.device.node.rights(&home.own_key(at)),
            Some(Rights::ALL)
        );
    }
    let role = home.pcs[0].center.devices.unit().unwrap().role;
    assert_eq!(role.active, home.own_key(0));
    assert_eq!(
        (list.leader, list.number),
        (Some(role.active), role.version.number)
    );
}

/// The Wi-Fi can take minutes, and the role goes to another one before each question.
#[test]
fn whoever_leads_at_the_end_gets_the_device() {
    let [old, new, other] = [4, 5, 6].map(|number| PublicKey([number; 32]));
    let led_by = |leader, number, rest: PublicKey| Lead {
        leader,
        number,
        managers: vec![
            (leader, "One".try_into().unwrap()),
            (rest, "Two".try_into().unwrap()),
        ],
    };
    let (before, after) = (led_by(old, 3, other), led_by(new, 4, other));
    let mut cable = Cable::new();
    let is_ok = |result: Result<_, _>| assert!(result.is_ok(), "{result:?}");
    let known = |cable: &mut Cable, lead: &dyn Fn(&[Request]) -> Option<Lead>| {
        pair_with(cable, wanted(access("a long password")), lead).0
    };
    is_ok(known(&mut cable, &|_| Some(before.clone())));
    let all = cable.asked.len();
    assert!(all > 6, "{:?}", cable.asked);
    for at in 0..all {
        let mut cable = Cable::new();
        is_ok(known(&mut cable, &|asked| {
            let lead = if asked.len() > at { &after } else { &before };
            Some(lead.clone())
        }));
        let list = managers(&mut cable);
        assert_eq!((list.leader, list.number), (Some(new), 4), "{at}");
        let keys = list.all.iter().map(|one| one.key);
        assert_eq!(keys.collect::<Vec<_>>(), [new, other], "{at}");

        // This computer has no key any more.
        let mut cable = Cable::new();
        let result = known(&mut cable, &|asked| {
            (asked.len() <= at).then(|| before.clone())
        });
        assert_eq!(result, Err(PairingProblem::NoKey), "{at}");
    }
}

fn publishers(cable: &mut Cable) -> Vec<PublicKey> {
    match cable.device.over_cable(Request::Publishers) {
        Reply::Publishers(all) => all.iter().map(|one| one.key).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_takes_the_firmware_of_this_evolos_and_forgets_nobody() {
    let mut cable = Cable::new();
    let trust = |cable: &mut Cable, number| {
        cable.device.over_cable(Request::Trust(Publisher {
            key: publisher(number),
            name: "somebody".try_into().unwrap(),
        }))
    };
    trust(&mut cable, 7);
    for _ in 0..2 {
        let (result, _) = pair(&mut cable, wanted(access("a long password")), ME);
        assert!(result.is_ok());
        assert_eq!(publishers(&mut cable), [7, PUBLISHER].map(publisher));
    }

    // Without room for another one, it can be used all the same.
    let mut cable = Cable::new();
    for number in 10..14 {
        trust(&mut cable, number);
    }
    let (result, _) = pair(&mut cable, wanted(access("a long password")), ME);
    assert!(result.is_ok());
    assert_eq!(publishers(&mut cable), [10, 11, 12, 13].map(publisher));
}

#[test]
fn a_wrong_password_gives_nothing_away() {
    let mut cable = Cable::new();
    let (result, _) = pair(&mut cable, wanted(access("something else")), ME);
    let problem = PairingProblem::Network(NetworkProblem::Password);
    assert_eq!(result, Err(problem));
    assert_eq!(cable.device.node.rights(&ME), None);
    let (result, _) = pair(&mut cable, wanted(None), ME);
    assert_eq!(result, Err(PairingProblem::NoNetwork));
}

#[test]
fn lost_answers_are_asked_for_again() {
    for lost in [1, 30, 200] {
        let mut cable = Cable::new();
        cable.lost = lost;
        let (result, _) = pair(&mut cable, wanted(access("a long password")), ME);
        assert!(result.is_ok(), "{result:?}");
    }
}

#[test]
fn a_mute_device_does_not_hold_anybody_up() {
    let mut cable = Cable::new();
    cable.is_mute = true;
    let (result, _) = pair(&mut cable, wanted(None), ME);
    assert_eq!(result, Err(PairingProblem::Silent));
}

#[test]
fn a_paired_device_is_in_the_list_and_stays_once() {
    let mut center = Center::new(random);
    assert_eq!(center.loaded(&[], true), Ok(true));
    let paired = Paired {
        key: PublicKey([4; 32]),
        addresses: vec!["192.168.1.40:48630".parse().unwrap()],
    };
    let effects = center.paired("Balcony", &paired).unwrap();
    assert!(matches!(effects[..], [Effect::Chat(_)]), "{effects:?}");
    let moved = Paired {
        addresses: vec!["192.168.1.41:48630".parse().unwrap()],
        ..paired.clone()
    };
    center.paired("Window", &moved).unwrap();
    assert_eq!(center.devices.names(), [(paired.key, "Window".into())]);
    let addresses = center.devices.addresses(paired.key);
    assert_eq!(addresses[0], moved.addresses[0]);
    let other = Paired {
        key: PublicKey([5; 32]),
        ..paired
    };
    assert_eq!(
        center.paired("window", &other),
        Err(PairingProblem::Name),
        "two devices would have one name"
    );
}
