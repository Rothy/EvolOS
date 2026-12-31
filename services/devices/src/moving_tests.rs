//! Devices with the code of real ones go to another Wi-Fi. Their radio and the cell `keys`
//! exist only here.

mod again;
mod others;
mod trouble;

use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
    time::Duration,
};

use evolos_device::{Access, NetworkProblem, Password, PublicKey, Request, Rights};
use evolos_fake_device::FakeDevice;
use evolos_protocol::{
    DeviceProblem, DeviceWifi, DeviceWifiEvent, DeviceWifiRequest, DevicesEvent, DevicesRequest,
    MoveEnd, MoveState, MoveStep, Moving, Tag, WifiLogin, WifiName, move_devices,
};

use crate::{center_tests::Home, pairing::places};

/// Easy to find, wherever it goes.
pub const SECRET: &str = "easy-to-find-7391";
/// Until a device is in a network, or knows that the password is wrong.
const JOINS: Duration = Duration::from_secs(5);
/// Until it gives up a network that is not there. It tries three times.
const SEARCHES: Duration = Duration::from_secs(63);

/// The Wi-Fi around the devices.
struct Network {
    password: &'static str,
    /// EvolOS reaches devices in it.
    is_reached: bool,
    /// Its devices keep the address that they had in the old one.
    is_same: bool,
}

struct Radio {
    turn: u32,
    /// When it knows more, if it is busy.
    next: Option<Duration>,
    /// What goes wrong for this one in each network but the old one.
    trouble: Option<NetworkProblem>,
    /// It starts again before it can join. So it is in the old one after that.
    restarts: bool,
    /// It takes no other Wi-Fi.
    refuses: bool,
    /// EvolOS has nothing to do with it any more.
    is_gone: bool,
}

/// What the cell `keys` does with a question.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    Answers(Duration),
    KnowsNothing,
    Silent,
}

struct World {
    home: Home,
    networks: BTreeMap<&'static str, Network>,
    radios: Vec<Radio>,
    keys: Keys,
    /// Answers of `keys` on their way.
    answers: Vec<(Duration, DeviceWifiEvent)>,
    /// How many of the questions were seen.
    heard: usize,
    /// Every request to join that arrived, with the number of the device.
    told: Vec<usize>,
    next_id: u32,
}

fn wifi(name: &str) -> WifiName {
    WifiName(name.into())
}

fn addresses(net: usize, number: usize) -> evolos_device::Addresses {
    let own: IpAddr = format!("192.168.{net}.{}", 10 + number).parse().unwrap();
    let inside: IpAddr = format!("fe80::{}", 10 + number).parse().unwrap();
    [own, inside].into_iter().collect()
}

/// As a person did it long ago.
fn join_old(device: &mut FakeDevice, number: usize) {
    device.over_cable(Request::Join(Access {
        name: "Old".try_into().unwrap(),
        password: Password("not-the-new-one".try_into().unwrap()),
    }));
    let turn = device.node.network().0;
    device
        .node
        .network_connected(turn, &addresses(1, number), -50);
}

impl World {
    /// So many devices in the Wi-Fi "Old", and the rule that all of them belong in "New".
    fn new(count: usize) -> World {
        let mut world = World::without_rule(count);
        world.rule("", Some("New"));
        world
    }

    fn without_rule(count: usize) -> World {
        let mut radios = Vec::new();
        let home = Home::prepared(count, |number, thing| {
            thing.device.board.set_firmware("0.9.1");
            // That is the usual case: the answer does not come any more.
            thing.device.is_silent = |request| matches!(request, Request::Join(_));
            join_old(&mut thing.device, number);
            thing.inside = Some(places(&addresses(1, number))[0]);
            radios.push(Radio {
                turn: thing.device.node.network().0,
                next: None,
                trouble: None,
                restarts: false,
                refuses: false,
                is_gone: false,
            });
        });
        let network = |password| Network {
            password,
            is_reached: true,
            is_same: false,
        };
        let networks = [
            ("Old", network("not-the-new-one")),
            ("New", network(SECRET)),
            ("Third", network(SECRET)),
        ];
        let mut world = World {
            home,
            networks: networks.into(),
            radios,
            keys: Keys::Answers(Duration::from_secs(1)),
            answers: Vec::new(),
            heard: 0,
            told: Vec::new(),
            next_id: 100,
        };
        world.seconds(20);
        world
    }

    fn seconds(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.home.seconds(1);
            self.work_keys();
            self.work_radios();
            let away = self.radios.iter().filter(|radio| radio.next.is_some());
            assert!(away.count() <= 1, "one at a time");
        }
    }

    /// Until this is so.
    fn until(&mut self, is_so: impl Fn(&World) -> bool) {
        for _ in 0..3600 {
            if is_so(self) {
                return;
            }
            self.seconds(1);
        }
        panic!("it never came: {:?}", self.moving());
    }

    fn work_keys(&mut self) {
        let new = self.home.asked[self.heard..].to_vec();
        self.heard += new.len();
        for request in new {
            let DeviceWifiRequest::Give { number, name } = request else {
                continue;
            };
            let network = self.networks.get(name.as_str());
            let event = match self.keys {
                Keys::Silent => continue,
                Keys::KnowsNothing => DeviceWifiEvent::NotGiven { number },
                Keys::Answers(_) => {
                    let password = network.map_or(SECRET, |network| network.password).into();
                    let login = WifiLogin { name, password };
                    DeviceWifiEvent::Given { number, login }
                }
            };
            let takes = match self.keys {
                Keys::Answers(takes) => takes,
                _ => Duration::ZERO,
            };
            self.answers.push((self.home.now + takes, event));
        }
        let now = self.home.now;
        let due: Vec<_> = self.answers.extract_if(.., |(at, _)| *at <= now).collect();
        for (_, event) in due {
            let effects = self.home.center.keys(event, now);
            self.home.follow(effects);
        }
    }

    /// The password for a question, whichever one is open.
    fn give(&mut self, number: u32) {
        let (name, password) = ("New".into(), SECRET.into());
        let login = WifiLogin { name, password };
        let event = DeviceWifiEvent::Given { number, login };
        let effects = self.home.center.keys(event, self.home.now);
        self.home.follow(effects);
    }

    fn last_question(&self) -> u32 {
        match self.home.asked.last() {
            Some(DeviceWifiRequest::Give { number, .. }) => *number,
            other => panic!("{other:?}"),
        }
    }

    fn work_radios(&mut self) {
        let now = self.home.now;
        for number in 0..self.radios.len() {
            if self.radios[number].is_gone {
                continue;
            }
            let (turn, _) = self.home.things[number].device.node.network();
            if turn != self.radios[number].turn && self.radios[number].refuses {
                let device = &mut self.home.things[number].device;
                join_old(device, number);
                self.radios[number].turn = device.node.network().0;
            } else if turn != self.radios[number].turn {
                self.told.push(number);
                self.home.pull_out(number);
                if self.radios[number].restarts {
                    self.home.things[number].device.start();
                }
                let (turn, access) = self.home.things[number].device.node.network();
                let takes = self.takes(number, &access.unwrap());
                let radio = &mut self.radios[number];
                (radio.turn, radio.next) = (turn, Some(now + takes));
            } else if self.radios[number].next.is_some_and(|next| now >= next) {
                self.try_to_join(number);
            }
        }
    }

    fn trouble(&self, number: usize, access: &Access) -> Option<NetworkProblem> {
        let name = access.name.as_str();
        if name == "Old" {
            return None;
        }
        let Some(network) = self.networks.get(name) else {
            return Some(NetworkProblem::NotFound);
        };
        let is_wrong = access.password.0 != network.password;
        let trouble = self.radios[number].trouble;
        trouble.or(is_wrong.then_some(NetworkProblem::Password))
    }

    fn takes(&self, number: usize, access: &Access) -> Duration {
        match self.trouble(number, access) {
            Some(NetworkProblem::NotFound) => SEARCHES,
            _ => JOINS,
        }
    }

    fn try_to_join(&mut self, number: usize) {
        let now = self.home.now;
        let turn = self.radios[number].turn;
        let access = self.home.things[number].device.node.network().1.unwrap();
        let trouble = self.trouble(number, &access);
        let thing = &mut self.home.things[number];
        let Some(problem) = trouble else {
            let name = access.name.as_str();
            let network = &self.networks[name];
            let net = if name == "Old" || network.is_same {
                1
            } else {
                2
            };
            let all = addresses(net, number);
            thing.address = places(&all)[1];
            thing.is_on = network.is_reached;
            thing.device.node.network_connected(turn, &all, -50);
            self.radios[number].next = None;
            return;
        };
        thing.device.node.network_failed(turn, problem);
        let (turn, access) = thing.device.node.network();
        let takes = self.takes(number, &access.unwrap());
        let radio = &mut self.radios[number];
        (radio.turn, radio.next) = (turn, Some(now + takes));
    }

    fn key(&self, number: usize) -> PublicKey {
        self.home.things[number].device.key()
    }

    fn keys(&self) -> Vec<PublicKey> {
        (0..self.home.things.len()).map(|at| self.key(at)).collect()
    }

    fn rule(&mut self, place: &str, network: Option<&str>) {
        self.home.chat(DevicesRequest::SetWifi {
            id: 1,
            place: Tag::read(place),
            network: network.map(wifi),
        });
    }

    fn tag(&mut self, number: usize, tag: &str) {
        let device = self.key(number);
        let tags = Tag::read(tag).into_iter().collect();
        self.home.chat(DevicesRequest::Tag { device, tags });
    }

    /// A person presses the button for these devices. Returns why nothing happens.
    fn press(&mut self, network: &str, devices: &[PublicKey]) -> Option<DeviceProblem> {
        self.next_id += 1;
        for request in move_devices(self.next_id, &wifi(network), devices) {
            self.home.chat(request);
        }
        self.home.seconds(0);
        let answers = self.answers_to(self.next_id);
        assert_eq!(answers.len(), 1, "one answer");
        answers[0].clone()
    }

    fn answers_to(&self, wanted: u32) -> Vec<Option<DeviceProblem>> {
        let answers = self.home.events.iter().filter_map(|event| match event {
            DevicesEvent::Done { id } if *id == wanted => Some(None),
            DevicesEvent::Failed { id, problem } if *id == wanted => Some(Some(problem.clone())),
            _ => None,
        });
        answers.collect()
    }

    fn press_all(&mut self) {
        let all = self.keys();
        assert_eq!(self.press("New", &all), None);
    }

    fn allow(&mut self, number: usize, rights: Rights) {
        let device = self.key(number);
        self.home.chat(DevicesRequest::Allow { device, rights });
    }

    /// What the chat heard last.
    fn moving(&self) -> Option<&Moving> {
        let mut events = self.home.events.iter().rev();
        events.find_map(|event| match event {
            DevicesEvent::Moving(moving) => Some(moving),
            _ => None,
        })
    }

    fn end(&self) -> Option<MoveEnd> {
        match self.moving()?.step {
            MoveStep::Over(end) => Some(end),
            _ => None,
        }
    }

    fn until_the_end(&mut self) -> MoveEnd {
        self.until(|world| world.end().is_some());
        self.end().unwrap()
    }

    fn counts(&self) -> (u16, u16) {
        self.moving().map_or((0, 0), |last| (last.done, last.all))
    }

    /// What the chat heard last of this device.
    fn wifi_of(&self, number: usize) -> &DeviceWifi {
        let key = self.key(number);
        let mut events = self.home.events.iter().rev();
        let wifi = events.find_map(|event| match event {
            DevicesEvent::DeviceWifi(wifi) if wifi.device == key => Some(wifi),
            _ => None,
        });
        wifi.expect("something about its Wi-Fi")
    }

    fn state(&self, number: usize) -> MoveState {
        self.wifi_of(number).state.clone()
    }

    /// The device says itself where it is.
    fn is_in(&self, number: usize, network: &str) -> bool {
        let access = self.home.things[number].device.node.network().1;
        self.radios[number].next.is_none() && access.is_some_and(|access| access.name == network)
    }

    fn gives(&self) -> usize {
        let is_give =
            |request: &&DeviceWifiRequest| matches!(request, DeviceWifiRequest::Give { .. });
        self.home.asked.iter().filter(is_give).count()
    }

    /// What `keys` heard about the password.
    fn verdicts(&self) -> Vec<bool> {
        let all = self.home.asked.iter().filter_map(|request| match request {
            DeviceWifiRequest::Works { .. } => Some(true),
            DeviceWifiRequest::Fails { .. } => Some(false),
            DeviceWifiRequest::Give { .. } => None,
        });
        all.collect()
    }

    /// For an hour, nobody is told and `keys` is not asked.
    fn assert_quiet(&mut self) {
        let (told, gives) = (self.told.len(), self.gives());
        self.seconds(3600);
        assert_eq!((self.told.len(), self.gives()), (told, gives));
    }
}

#[test]
fn all_move_one_after_the_other() {
    let mut world = World::new(4);
    assert_eq!(world.wifi_of(0).has, Some(wifi("Old")));
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (4, 4));
    let told: BTreeSet<usize> = world.told.iter().copied().collect();
    assert_eq!((world.told.len(), told.len()), (4, 4), "each one once");
    for number in 0..4 {
        assert!(world.is_in(number, "New"));
        assert_eq!(world.wifi_of(number).has, Some(wifi("New")));
        assert_eq!(world.state(number), MoveState::Still);
    }
    assert_eq!(world.gives(), 4, "one question for each");
    assert_eq!(world.verdicts(), [true], "only the first one proves it");
    let done = world.home.events.iter().filter_map(|event| match event {
        DevicesEvent::Moving(moving) => Some(moving.done),
        _ => None,
    });
    assert!(done.is_sorted(), "it only grows");
    world.assert_quiet();
}

/// The device sends its answer before it leaves.
#[test]
fn an_answer_to_the_request_changes_nothing() {
    let mut world = World::new(3);
    for thing in &mut world.home.things {
        thing.device.is_silent = |_| false;
    }
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.counts(), world.told.len()), ((3, 3), 3));
}

/// There is more than one line at a time, and not enough for all.
#[test]
fn more_devices_than_lines_move() {
    let mut world = World::new(30);
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.counts(), world.told.len()), ((30, 30), 30));
}

/// The new one can hand out the same addresses. An old line must not count then.
#[test]
fn a_device_with_the_same_address_moves() {
    let mut world = World::new(2);
    world.networks.get_mut("New").unwrap().is_same = true;
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert!(world.is_in(0, "New") && world.is_in(1, "New"));
}

/// The person agreed to exactly these devices. So more than the right to see is not needed.
#[test]
fn a_device_that_may_only_be_seen_moves() {
    let mut world = World::new(1);
    let nothing = Rights {
        observe: true,
        control: false,
        develop: false,
    };
    world.allow(0, nothing);
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert!(world.is_in(0, "New"));
}

#[test]
fn whoever_is_there_already_is_not_told() {
    let mut world = World::new(3);
    let first = world.key(0);
    assert_eq!(world.press("New", &[first]), None);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    world.press_all();
    assert_eq!(world.counts(), (1, 3), "it counts");
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.told.len(), 3);

    world.press_all();
    world.seconds(5);
    assert_eq!((world.end(), world.counts()), (Some(MoveEnd::Done), (3, 3)));
    assert_eq!((world.told.len(), world.gives()), (3, 3));
}

#[test]
fn only_the_named_devices_move() {
    let mut world = World::new(3);
    let named = world.key(1);
    assert_eq!(world.press("New", &[named]), None);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.as_slice(), world.counts()), (&[1][..], (1, 1)));
    world.assert_quiet();
}

/// Of the named devices, only those move whose rule says so.
#[test]
fn another_rule_goes_before_the_press() {
    let mut world = World::new(3);
    world.tag(2, "Room: Garage");
    world.rule("Room: Garage", Some("Third"));
    world.press_all();
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (2, 2));
    assert!(world.is_in(2, "Old"));

    let all = world.keys();
    let nothing = Some(DeviceProblem::NothingToMove);
    assert_eq!(world.press("Old", &all), nothing, "no rule says that");
    assert_eq!(world.press("New", &[]), nothing);
    assert_eq!(world.press("New", &all[2..]), nothing);
    assert_eq!(world.press("New", &[PublicKey([9; 32])]), nothing);
    assert_eq!(world.press("Third", &all), None);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (1, 1));
    assert!(world.is_in(2, "Third"));
}

/// Rules, folders and tags say what should be. Nobody is told because of them.
#[test]
fn a_rule_or_a_tag_alone_sends_nothing() {
    let mut world = World::without_rule(3);
    world.rule("", Some("New"));
    world.rule("Room: Garage", Some("Third"));
    world.tag(0, "Room: Garage");
    world
        .home
        .chat(DevicesRequest::Folders(vec!["Room".into()]));
    world.assert_quiet();
    assert_eq!((world.told.len(), world.gives()), (0, 0));
    assert_eq!(world.moving(), None);
}

/// Somebody changes the rules or the tags while it goes on.
#[test]
fn a_move_never_grows_by_itself() {
    let mut world = World::new(4);
    world.tag(3, "Room: Garage");
    world.rule("Room: Garage", Some("Third"));
    let named = [world.key(0), world.key(1), world.key(3)];
    assert_eq!(world.press("New", &named), None);
    assert_eq!(world.counts(), (0, 2));
    // From now on the rule for all counts for the last one.
    world.tag(3, "");
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (2, 2));
    assert!(world.is_in(2, "Old") && world.is_in(3, "Old"));
    world.assert_quiet();
}

#[test]
fn a_device_with_a_new_rule_is_left_out() {
    let mut world = World::new(3);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    let last = (0..3).filter(|number| !world.told.contains(number));
    for number in last.collect::<Vec<usize>>() {
        world.tag(number, "Room: Garage");
    }
    world.rule("Room: Garage", Some("Third"));
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.gives()), (1, 1));
    world.assert_quiet();
}

/// One more press for the same network adds devices. For another one, it has to wait.
#[test]
fn devices_can_be_added_while_it_goes_on() {
    let mut world = World::new(4);
    let all = world.keys();
    assert_eq!(world.press("New", &all[..2]), None);
    world.until(|world| !world.told.is_empty());
    assert_eq!(world.press("New", &all[1..3]), None);
    assert_eq!(world.counts().1, 3);
    world.rule("Room: Garage", Some("Third"));
    world.tag(3, "Room: Garage");
    let other = Some(DeviceProblem::OtherMove);
    assert_eq!(world.press("Third", &all), other);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.counts(), world.told.len()), ((3, 3), 3));
    assert_eq!(world.press("Third", &all), None);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
}

/// The chat can end between two parts of its wish.
#[test]
fn half_a_wish_moves_nobody() {
    let mut world = World::new(30);
    let all = world.keys();
    let mut parts = move_devices(5, &wifi("New"), &all);
    assert_eq!(parts.len(), 2);
    let (second, first) = (parts.pop().unwrap(), parts.pop().unwrap());
    world.home.chat(first);
    assert_eq!(world.answers_to(5), [], "not yet");
    let effects = world.home.center.chat_connected(world.home.now);
    world.home.follow(effects);
    world.home.chat(second);
    assert_eq!(world.answers_to(5), [None]);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (6, 6), "only what the new chat named");

    let mut world = World::without_rule(30);
    for part in move_devices(5, &wifi("New"), &all) {
        world.home.chat(part);
    }
    let nothing = Some(DeviceProblem::NothingToMove);
    assert_eq!(world.answers_to(5), [nothing], "one answer for all parts");
}

/// The second one is switched off. It moves as soon as it is back, because the person
/// agreed to it and EvolOS did not start again.
#[test]
fn a_device_that_is_off_has_its_turn_later() {
    let mut world = World::new(2);
    world.home.pull_out(1);
    world.press_all();
    world.until(|world| world.moving().is_some_and(|it| it.step == MoveStep::Waits));
    world.seconds(3600);
    assert_eq!((world.counts(), world.state(1)), ((1, 2), MoveState::Waits));
    world.home.things[1].is_on = true;
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!(world.counts(), (2, 2));
}

/// The order of the contract: the devices, then the rules, where each one is, and how far
/// the move is.
#[test]
fn a_new_chat_hears_how_far_it_is() {
    let mut world = World::new(3);
    world.press_all();
    world.until(|world| world.told.len() == 2);
    world.home.events.clear();
    let effects = world.home.center.chat_connected(world.home.now);
    world.home.follow(effects);
    let place = |event: &DevicesEvent| match event {
        DevicesEvent::WifiRules { .. } => 1,
        DevicesEvent::DeviceWifi(_) => 2,
        DevicesEvent::Moving(_) => 3,
        _ => 0,
    };
    let order: Vec<u8> = world.home.events.iter().map(place).collect();
    assert!(order.is_sorted() && order.ends_with(&[1, 2, 2, 2, 3]));
    let moving = world.moving().unwrap();
    assert_eq!(moving.network, wifi("New"));
    assert_eq!(moving.step, MoveStep::At(world.key(world.told[1])));
    assert_eq!(world.state(world.told[1]), MoveState::Tries);
    assert_eq!(world.state(world.told[0]), MoveState::Still);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
}

/// Only the request to the device has it, and that one is encrypted.
#[test]
fn nobody_sees_the_password() {
    let mut world = World::new(3);
    world.radios[2].trouble = Some(NetworkProblem::Password);
    world.press_all();
    let mut shown = String::new();
    for _ in 0..60 {
        world.seconds(1);
        shown += &String::from_utf8_lossy(&world.home.center.devices.save());
    }
    shown += &format!("{:?} {:?}", world.home.events, world.home.asked);
    assert!(world.told.len() == 3 && !shown.contains(SECRET));
    let login = WifiLogin {
        name: "New".into(),
        password: SECRET.into(),
    };
    let login = crate::device::moving::Login::new(login, &wifi("New")).unwrap();
    let wish = crate::device::Wish::Move(login);
    let shown = format!("{wish:?}");
    assert!(!shown.contains(SECRET) && !shown.contains("New"), "{shown}");
}
