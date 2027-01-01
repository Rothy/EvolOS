//! Several EvolOS of one unit, and new firmware that wants the same devices.

use std::collections::BTreeMap;

use super::*;
use crate::managers_tests::Home;
use evolos_device::{Link, Publisher, Reply};
use evolos_fake_device::{firmware_file, publisher};
use evolos_protocol::{Update, Updates};

fn address_of(number: usize) -> evolos_device::Addresses {
    let own: IpAddr = format!("192.168.1.{}", 40 + number).parse().unwrap();
    [own].into_iter().collect()
}

impl Home {
    /// Two EvolOS. The first one has the devices and the rule, and newer firmware for
    /// them on its stick.
    fn with_rule(count: usize) -> Home {
        let mut home = Home::with_things(count, true);
        for (thing, _) in &mut home.things {
            thing.board.set_firmware("0.9.1");
            thing.over_cable(Request::Trust(Publisher {
                key: publisher(1),
                name: "somebody".try_into().unwrap(),
            }));
            thing.over_cable(Request::Join(Access {
                name: "Old".try_into().unwrap(),
                password: Password("not-the-new-one".try_into().unwrap()),
            }));
        }
        home.files = BTreeMap::from([("Fake".into(), firmware_file("0.9.2", 1))]);
        home.work_radios();
        home.switch_on(0);
        home.connect_things(0);
        home.ask(
            0,
            DevicesRequest::SetWifi {
                id: 1,
                place: None,
                network: Some(wifi("New")),
            },
        );
        home.go_on(20);
        home
    }

    /// Each one joins at once.
    fn work_radios(&mut self) {
        for (number, (thing, _)) in self.things.iter_mut().enumerate() {
            let Reply::Network(status) = thing.over_cable(Request::Network) else {
                panic!("no answer");
            };
            if !matches!(status.link, Link::Connected { .. }) {
                let turn = thing.node.network().0;
                thing.node.network_connected(turn, &address_of(number), -50);
            }
        }
    }

    /// `keys` of each PC knows the password.
    fn work_keys(&mut self) {
        for at in 0..self.pcs.len() {
            for request in std::mem::take(&mut self.pcs[at].keys) {
                if let DeviceWifiRequest::Give { number, name } = request {
                    let password = SECRET.into();
                    let login = WifiLogin { name, password };
                    let event = DeviceWifiEvent::Given { number, login };
                    let now = self.now_of(at);
                    let effects = self.pcs[at].center.keys(event, now);
                    self.follow(at, effects);
                }
            }
        }
    }

    /// Without `keys`.
    fn go_on(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.pass(1);
            self.work_radios();
            for pc in &self.pcs {
                let devices = &pc.center.devices;
                let moves = devices.moves.has_turn();
                assert!(!(moves && devices.is_installing()), "both at once");
            }
        }
    }

    fn work(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.go_on(1);
            self.work_keys();
        }
    }

    fn press(&mut self, at: usize) {
        let all: Vec<PublicKey> = self.things.iter().map(|(thing, _)| thing.key()).collect();
        for request in move_devices(9, &wifi("New"), &all) {
            self.ask(at, request);
        }
    }

    fn network_of(&self, number: usize) -> String {
        let access = self.things[number].0.node.network().1.unwrap();
        access.name.as_str().into()
    }

    fn count_in_new(&self) -> usize {
        let all = 0..self.things.len();
        all.filter(|number| self.network_of(*number) == "New")
            .count()
    }

    fn moving_of(&self, at: usize) -> Option<&Moving> {
        let mut events = self.pcs[at].events.iter().rev();
        events.find_map(|event| match event {
            DevicesEvent::Moving(moving) => Some(moving),
            _ => None,
        })
    }

    fn end_of(&self, at: usize) -> Option<MoveEnd> {
        match self.moving_of(at)?.step {
            MoveStep::Over(end) => Some(end),
            _ => None,
        }
    }

    fn versions(&self) -> Vec<&'static str> {
        let all = self.things.iter();
        all.map(|(thing, _)| thing.board.firmware()).collect()
    }

    fn update(&mut self, number: usize) {
        let device = self.things[number].0.key();
        self.ask(0, DevicesRequest::Update { id: 8, device });
    }
}

/// The rule comes along with the list, also when this EvolOS gets the devices. That is no
/// yes of a person.
#[test]
fn a_list_from_another_manager_alone_asks_for_nothing() {
    let mut home = Home::with_rule(2);
    home.join(1, "Kitchen");
    home.go_on(30);
    let has_rule = |home: &Home, at: usize| {
        let mut events = home.pcs[at].events.iter();
        events.any(
            |event| matches!(event, DevicesEvent::WifiRules { rules, .. } if !rules.is_empty()),
        )
    };
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.go_on(60);
    home.connect_things(1);
    home.ask(1, DevicesRequest::FindUnits);
    let effects = home.pcs[1].center.chat_connected(home.now);
    home.follow(1, effects);
    assert!(has_rule(&home, 1), "it knows the rule");
    home.go_on(1200);
    assert!(home.pcs.iter().all(|pc| pc.keys.is_empty()));
    assert_eq!(home.count_in_new(), 0);

    // A person at this PC presses.
    home.press(1);
    home.work(60);
    assert_eq!(home.end_of(1), Some(MoveEnd::Done));
    assert_eq!(home.count_in_new(), 2);
    assert!(home.moving_of(0).is_some(), "both people see it");
    assert_eq!(home.moving_of(0), home.moving_of(1));
}

/// It can happen at any time of a turn. The devices change hands without waiting, and
/// nobody is told by either of them after that.
#[test]
fn a_move_ends_when_somebody_else_manages_the_devices() {
    for after in 0..12 {
        let mut home = Home::with_rule(3);
        home.join(1, "Kitchen");
        home.work(30);
        home.press(0);
        home.work(after);
        let kitchen = home.own_key(1);
        let is_over = home.end_of(0).is_some();
        home.ask(0, DevicesRequest::ChangeActive(kitchen));
        home.work(20);
        let is_active = home.pcs[1].center.devices.own_unit().is_some();
        assert!(is_active, "{after}");
        let (told, last) = (home.count_in_new(), home.moving_of(0).cloned());
        if !is_over {
            assert_eq!(home.end_of(0), Some(MoveEnd::Replaced), "{after}");
        }
        home.connect_things(1);
        home.work(600);
        assert_eq!(home.count_in_new(), told, "{after}");
        for at in [0, 1] {
            assert_eq!(
                home.moving_of(at),
                last.as_ref(),
                "{at}: it stays as it was"
            );
        }
    }
}

/// The rule goes along to the other managers, and the password never does.
#[test]
fn the_copy_for_another_manager_has_no_password() {
    let mut home = Home::with_rule(2);
    home.join(1, "Kitchen");
    home.work(30);
    home.press(0);
    let mut seen = Vec::new();
    for _ in 0..40 {
        home.work(1);
        for pc in &home.pcs {
            seen.extend(pc.center.devices.save());
        }
    }
    assert_eq!(home.end_of(0), Some(MoveEnd::Done));
    for pc in &home.pcs {
        for event in &pc.events {
            seen.extend(postcard::to_allocvec(event).unwrap());
        }
        seen.extend(pc.unit_file.iter().chain(&pc.stick.written));
        seen.extend(format!("{:?} {:?} {:?}", pc.events, pc.log, pc.notes).bytes());
    }
    let has = |text: &str| seen.windows(text.len()).any(|part| part == text.as_bytes());
    assert!(has("New") && !has(SECRET));
}

/// [`Home::go_on`] looks at each second that they do not overlap.
#[test]
fn new_firmware_and_a_move_take_turns() {
    for after in 0..12 {
        for firmware_first in [true, false] {
            let mut home = Home::with_rule(3);
            if firmware_first {
                home.update(0);
                home.work(after);
                home.press(0);
            } else {
                home.press(0);
                home.work(after);
                home.update(0);
            }
            home.work(120);
            assert_eq!(home.end_of(0), Some(MoveEnd::Done));
            assert_eq!(home.count_in_new(), 3, "{after}");
            let mut events = home.pcs[0].events.iter();
            if events.any(|event| matches!(event, DevicesEvent::Failed { id: 8, .. })) {
                // It had no line in that moment, because it was on its way.
                assert!(!firmware_first);
                home.update(0);
                home.work(60);
            }
            assert_eq!(home.versions(), ["0.9.2", "0.9.1", "0.9.1"], "{after}");
        }
    }
}

/// EvolOS starts again while a device tries its new firmware. A press waits for it.
#[test]
fn a_move_waits_for_firmware_from_before_a_restart() {
    for after in 0..12 {
        let mut home = Home::with_rule(2);
        home.update(0);
        home.work(after);
        home.switch_on(0);
        home.connect_things(0);
        home.press(0);
        home.work(5);
        home.press(0);
        home.work(120);
        assert_eq!(home.count_in_new(), 2, "{after}");
    }
}

/// A person waits for the move. Nobody waits for automatic firmware.
#[test]
fn automatic_firmware_comes_after_the_move() {
    let mut home = Home::with_rule(3);
    home.press(0);
    for number in 0..3 {
        let device = home.things[number].0.key();
        let updates = Updates::Automatic;
        home.ask(0, DevicesRequest::Updates { device, updates });
    }
    while home.end_of(0).is_none() {
        assert_eq!(home.versions(), ["0.9.1"; 3]);
        home.work(1);
    }
    assert_eq!(home.end_of(0), Some(MoveEnd::Done));
    home.work(60);
    assert!(home.versions().contains(&"0.9.2"));
    let is_new = |event: &DevicesEvent| matches!(event, DevicesEvent::Device(info) if matches!(info.update, Update::Sending { .. }));
    assert!(home.pcs[0].events.iter().any(is_new));
}

/// Otherwise both computers would give it a Wi-Fi at the same time.
#[test]
fn a_move_lets_go_of_what_a_person_has_at_another_computer() {
    let mut home = Home::with_rule(2);
    home.join(1, "Kitchen");
    home.go_on(20);
    home.press(0);
    home.go_on(1);
    assert!(home.pcs[0].center.devices.moves.has_turn());
    let keys: Vec<PublicKey> = home.things.iter().map(|(thing, _)| thing.key()).collect();
    for key in keys {
        home.pcs[1].center.at_cable(key);
    }
    home.work(60);
    assert_eq!(home.count_in_new(), 0);
    assert!(home.end_of(0).is_some(), "it waits for nobody");
}
