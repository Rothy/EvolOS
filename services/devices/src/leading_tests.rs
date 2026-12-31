//! Several EvolOS and devices with the code of real ones: a device never obeys
//! two of them.

use evolos_device::{Managers, Owner, PublicKey, Refusal, Reply, Request, Rights};
use evolos_fake_device::FakeDevice;
use evolos_protocol::{DeviceProblem, DevicesEvent, DevicesRequest, Harm, Said, Standing};
use evolos_unit::Part;

use crate::{
    device::leading::{knows_managers, short_name},
    managers_tests::Home,
    tests::{address, output},
};

const PIN: u8 = 8;

impl Home {
    /// Two managers, and devices that the first one paired.
    pub fn with_things(count: usize, has_list: bool) -> Home {
        Home::with_pcs_and_things(2, count, has_list)
    }

    pub fn with_pcs_and_things(pcs: usize, count: usize, has_list: bool) -> Home {
        let mut home = Home::with_unit(pcs, 0);
        for at in 0..count {
            let mut thing = FakeDevice::new(&[output("light", PIN)]);
            home.pair(0, &mut thing, has_list);
            let place = address(&format!("192.168.1.{}:48630", 40 + at));
            let (key, name) = (thing.key(), format!("Lamp {at}"));
            let devices = &mut home.pcs[0].center.devices;
            devices.add(key, &name, &[place]).unwrap();
            home.things.push((thing, place));
            home.ask(
                0,
                DevicesRequest::Allow {
                    device: key,
                    rights: Rights::ALL,
                },
            );
            home.ask(
                0,
                DevicesRequest::Accept {
                    device: key,
                    functions: vec![output("light", PIN)],
                },
            );
        }
        for at in 0..pcs {
            home.connect_things(at);
        }
        home.pass(5);
        for at in 0..count {
            let device = home.things[at].0.key();
            home.ask(
                0,
                DevicesRequest::Accept {
                    device,
                    functions: vec![output("light", PIN)],
                },
            );
            home.ask(
                0,
                DevicesRequest::Say {
                    device,
                    function: "light".into(),
                    said: Said {
                        about: String::new(),
                        harm: Harm::Harmless,
                    },
                },
            );
        }
        home
    }

    fn pair(&mut self, at: usize, thing: &mut FakeDevice, has_list: bool) {
        let owner = Owner {
            key: self.pcs[at].center.own_key().unwrap(),
            name: "EvolOS".try_into().unwrap(),
            rights: Rights::ALL,
        };
        thing.over_cable(Request::AddOwner(owner));
        if has_list {
            let Reply::Managers(old) = thing.over_cable(Request::Managers) else {
                panic!("no answer");
            };
            let lead = self.pcs[at].center.devices.lead_for_new().unwrap();
            let list = lead.first_list(&old).unwrap();
            let reply = thing.over_cable(Request::SetManagers(list));
            assert!(matches!(reply, Reply::Managers(_)), "{reply:?}");
        }
    }

    fn list(&mut self, thing: usize) -> Managers {
        match self.things[thing].0.over_cable(Request::Managers) {
            Reply::Managers(managers) => managers,
            other => panic!("{other:?}"),
        }
    }

    pub fn own_key(&self, at: usize) -> PublicKey {
        self.pcs[at].center.own_key().unwrap()
    }

    /// What became of it, from the side of this EvolOS.
    fn switch(&mut self, at: usize, thing: usize, on: bool) -> Option<DeviceProblem> {
        self.pcs[at].events.clear();
        let device = self.things[thing].0.key();
        self.ask(
            at,
            DevicesRequest::Switch {
                id: 5,
                device,
                function: "light".into(),
                on,
                agreed: true,
            },
        );
        self.pass(12);
        let mut events = self.pcs[at].events.iter();
        events
            .find_map(|event| match event {
                DevicesEvent::State { id: 5, .. } => Some(None),
                DevicesEvent::Failed { id: 5, problem } => Some(Some(problem.clone())),
                _ => None,
            })
            .expect("an answer")
    }

    fn is_on(&self, thing: usize) -> bool {
        self.things[thing].0.board.pin(PIN) == Some(true)
    }

    fn standing(&mut self, at: usize, thing: usize) -> Standing {
        let key = self.things[thing].0.key();
        let effects = self.pcs[at].center.chat_connected(self.now);
        let mut all = effects.into_iter().filter_map(|effect| match effect {
            crate::Effect::Chat(DevicesEvent::Device(info)) if info.key == key => {
                Some(info.standing)
            }
            _ => None,
        });
        all.next().expect("the device")
    }
}

#[test]
fn devices_learn_the_new_manager_and_follow_it_without_the_cable() {
    let mut home = Home::with_things(9, true);
    home.join(1, "Küche: PC 1");
    // More devices than lines, so some of them wait.
    home.pass(150);
    let (first, kitchen) = (home.own_key(0), home.own_key(1));
    for thing in 0..9 {
        let list = home.list(thing);
        assert_eq!(list.leader, Some(first));
        let names = list.all.iter().map(|one| one.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["EvolOS", "Küche PC 1"]);
        assert_eq!(home.standing(0, thing), Standing::Fine);
    }
    for at in [0, 1] {
        assert_eq!(home.manager(at, 1).unwrap().known, Some(9), "{at}");
    }
    assert_eq!(home.switch(0, 0, true), None);
    assert!(home.is_on(0));

    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(150);
    for thing in 0..9 {
        let list = home.list(thing);
        assert_eq!((list.leader, list.number), (Some(kitchen), 2));
    }
    assert!(home.is_on(0), "a change of the manager changes no output");
    assert_eq!(home.switch(1, 0, false), None);
    assert!(!home.is_on(0));
    // The devices do not obey the first one any more, but it asks the kitchen for this.
    assert_eq!(home.switch(0, 0, true), None);
    assert!(home.is_on(0));
    home.split();
    assert_eq!(home.switch(0, 0, false), Some(DeviceProblem::NotReached));
    assert!(home.is_on(0));
}

/// Both reach the devices, but not each other.
#[test]
fn a_device_never_obeys_two_managers() {
    let mut home = Home::with_things(2, true);
    home.join(1, "Kitchen");
    home.pass(30);
    assert_eq!(home.switch(0, 0, true), None);
    home.split();
    home.pass(30);
    home.ask(1, DevicesRequest::TakeOver);
    home.pass(10);
    let kitchen = home.own_key(1);
    assert_eq!(home.list(0).leader, Some(kitchen));
    // The old one still believes to be active, and has an open connection.
    let problem = home.switch(0, 0, false);
    assert!(
        matches!(
            problem,
            Some(DeviceProblem::Refused(Refusal::NotLeading { number: 2 }))
        ),
        "{problem:?}"
    );
    assert!(home.is_on(0));
    assert_eq!(home.standing(0, 0), Standing::Other);
    assert!(
        home.pcs[0].center.devices.own_unit().is_some(),
        "a device alone does not depose a manager"
    );
    assert_eq!(home.switch(1, 0, false), None);
    assert!(!home.is_on(0));

    home.is_split = false;
    home.pass(90);
    assert!(home.pcs[0].center.devices.is_passive());
    assert_eq!(home.list(0).leader, Some(kitchen));
}

#[test]
fn whoever_is_removed_loses_every_device() {
    for ends in [false, true] {
        let mut home = Home::with_things(1, true);
        home.join(1, "Kitchen");
        home.pass(30);
        let kitchen = home.own_key(1);
        assert!(home.things[0].0.node.rights(&kitchen).is_some());
        if ends {
            home.ask(0, DevicesRequest::EndUnit);
        } else {
            home.ask(0, DevicesRequest::RemoveManager(kitchen));
        }
        home.pass(30);
        assert_eq!(home.things[0].0.node.rights(&kitchen), None, "{ends}");
        assert_eq!(home.list(0).all.len(), 1);
        assert_eq!(home.switch(0, 0, true), None);
    }
}

#[test]
fn a_device_from_before_can_be_used_and_needs_the_cable_once() {
    let mut home = Home::with_things(1, false);
    home.join(1, "Kitchen");
    home.pass(30);
    assert_eq!(home.standing(0, 0), Standing::NeedsCable);
    assert_eq!(home.manager(0, 1).unwrap().known, Some(0));
    assert_eq!(home.switch(0, 0, true), None);
    let (mut thing, place) = home.things.remove(0);
    home.pair(0, &mut thing, true);
    let paired = crate::Paired {
        key: thing.key(),
        addresses: vec![place],
    };
    home.things.push((thing, place));
    home.pcs[0].center.paired("Lamp 0", &paired).unwrap();
    home.pass(30);
    assert_eq!(home.standing(0, 0), Standing::Fine);
    assert_eq!(home.manager(0, 1).unwrap().known, Some(1));
}

#[test]
fn an_older_firmware_is_asked_only_what_it_knows() {
    let mut home = Home::with_things(0, false);
    let mut thing = FakeDevice::new(&[output("light", PIN)]);
    thing.board.set_firmware("0.6.4");
    home.pair(0, &mut thing, false);
    let place = address("192.168.1.40:48630");
    let devices = &mut home.pcs[0].center.devices;
    devices.add(thing.key(), "Old", &[place]).unwrap();
    home.things.push((thing, place));
    home.join(1, "Kitchen");
    home.pass(30);
    assert_eq!(home.standing(0, 0), Standing::Unknown);
    assert_eq!(home.manager(0, 1).unwrap().known, Some(0));
}

/// This EvolOS ended a unit with a higher number, or lost its number.
#[test]
fn a_new_unit_goes_on_with_the_number_of_its_devices() {
    let mut home = Home::with_things(1, true);
    let me = home.own_key(0);
    let mut list = home.list(0);
    (list.number, list.counter) = (40, 3);
    home.things[0].0.over_cable(Request::SetManagers(list));
    home.join(1, "Kitchen");
    home.pass(30);
    let number = |home: &Home, at: usize| {
        let unit = home.pcs[at].center.devices.unit();
        unit.unwrap().role.version.number
    };
    assert_eq!((number(&home, 0), number(&home, 1)), (40, 40));
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(30);
    assert_eq!(home.list(0).number, 41);
    assert_ne!(home.list(0).leader, Some(me));
}

/// Nothing else may happen for a long time.
#[test]
fn a_higher_number_is_saved_and_shared_at_once() {
    let mut home = Home::with_things(1, true);
    home.join(1, "Kitchen");
    home.pass(30);
    let now = home.now;
    let center = &mut home.pcs[0].center;
    assert_eq!(center.next_save(), None);
    let seat = center.devices.seat_mut();
    let old = seat.unit().unwrap().role.version;
    seat.raise(old.number + 5);
    center.go_on(now);
    assert!(center.next_save().is_some());
    let new = center.devices.unit().unwrap().role.version;
    assert_eq!((new.number, new.counter), (old.number + 5, old.counter + 1));
}

#[test]
fn the_cable_does_not_take_a_device_out_of_another_unit() {
    let mut home = Home::with_things(1, true);
    let other = {
        let unit = home.pcs[1].center.devices.lead_for_new().unwrap();
        let old = home.list(0);
        unit.first_list(&old)
    };
    assert_eq!(other, None);
}

/// It was off while the third manager came, took over and removed the first one.
#[test]
fn a_device_learns_at_the_cable_who_leads_after_everything_changed() {
    let mut home = Home::with_pcs_and_things(3, 1, true);
    home.join(1, "Kitchen");
    home.pass(30);
    let keys: Vec<PublicKey> = (0..3).map(|at| home.own_key(at)).collect();
    home.move_thing(0, None);
    home.pass(30);
    home.join(2, "Cellar");
    home.pass(5);
    home.ask(0, DevicesRequest::ChangeActive(keys[2]));
    home.pass(30);
    home.ask(2, DevicesRequest::RemoveManager(keys[0]));
    home.pass(30);
    assert_eq!(home.list(0).leader, Some(keys[0]), "it heard of nothing");

    let (mut thing, place) = home.things.remove(0);
    home.pair(2, &mut thing, true);
    home.things.push((thing, place));
    let list = home.list(0);
    let mut all: Vec<PublicKey> = list.all.iter().map(|owner| owner.key).collect();
    all.sort_unstable_by_key(|key| key.0);
    let mut unit = vec![keys[1], keys[2]];
    unit.sort_unstable_by_key(|key| key.0);
    assert_eq!((all, list.leader), (unit, Some(keys[2])));
    let role = home.pcs[2].center.devices.unit().unwrap().role;
    assert_eq!(list.number, role.version.number);
    assert_eq!(home.things[0].0.node.rights(&keys[0]), None);
}

#[test]
fn names_and_versions_fit_the_device() {
    for (name, short) in [
        ("Kitchen", "Kitchen"),
        ("", "EvolOS"),
        ("  ...  ", "EvolOS"),
        (
            "Ä very long name of a PC in the cellar",
            "Ä very long name of a P",
        ),
    ] {
        let kept = short_name(name);
        assert_eq!(kept.as_str(), short);
        assert!(crate::device::is_name(&kept));
    }
    for version in ["0.7.0", "0.12.3", "1.0.0"] {
        assert!(knows_managers(version), "{version}");
    }
    for version in ["0.6.4", "", "x", "0", "7"] {
        assert!(!knows_managers(version), "{version}");
    }
}
