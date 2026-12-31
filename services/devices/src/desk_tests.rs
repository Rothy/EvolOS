//! What the manager that keeps the list does for the people at the others.

use alloc::vec;
use core::time::Duration;

use evolos_device::{Function, PublicKey, Rights};
use evolos_protocol::{DeviceProblem, DeviceSetup, DevicesEvent, DevicesRequest, Said, Tag};
use evolos_unit::Part;

use crate::{
    Devices, Input, Output, Watcher,
    managers_tests::{Home, device},
    tests::output,
};

const NOW: Duration = Duration::from_secs(100);

fn devices(count: usize) -> Devices {
    let mut devices = Devices::default();
    for at in 0..count {
        let key = device(at);
        devices.add(key, &format!("Lamp {at}"), &[]).unwrap();
        devices.know(key, &[output("light", 8)], "");
    }
    devices
}

fn two() -> Home {
    let mut home = Home::with_unit(2, 3);
    home.join(1, "Kitchen");
    home
}

fn read(id: u32, device: PublicKey) -> DevicesRequest {
    DevicesRequest::Read {
        id,
        device,
        function: "light".into(),
    }
}

#[test]
fn a_page_stays_open_as_long_as_anybody_looks_at_it() {
    let mut devices = devices(2);
    let (lamp, other) = (device(0), device(1));
    let far = [1, 2].map(|at| Watcher::Manager(device(100 + at)));
    let is_open = |devices: &Devices, key| devices.is_busy(key);
    assert!(!is_open(&devices, lamp));
    devices.handle(Input::Chat(DevicesRequest::Watch(Some(lamp))), NOW);
    let shown = devices.watch(far[0], Some(lamp), NOW);
    let is_picture = |one: &Output| matches!(one, Output::Chat(DevicesEvent::Picture { .. }));
    assert!(shown.iter().any(is_picture), "{shown:?}");
    devices.watch(far[1], Some(other), NOW);

    // The chat here goes, and later begins again.
    devices.handle(Input::ChatConnected, NOW);
    assert!(is_open(&devices, lamp) && is_open(&devices, other));
    devices.handle(Input::Chat(DevicesRequest::Watch(Some(lamp))), NOW);
    devices.watch(far[0], None, NOW);
    assert!(is_open(&devices, lamp));
    devices.handle(Input::Chat(DevicesRequest::Watch(None)), NOW);
    assert!(!is_open(&devices, lamp) && is_open(&devices, other));

    // Each of them has one page.
    devices.watch(far[1], Some(lamp), NOW);
    assert!(is_open(&devices, lamp) && !is_open(&devices, other));
    devices.watch(far[1], Some(device(9)), NOW);
    assert!(!is_open(&devices, lamp));

    // A device that comes back is another one.
    devices.watch(far[1], Some(lamp), NOW);
    devices.handle(Input::Chat(DevicesRequest::Remove { device: lamp }), NOW);
    devices.add(lamp, "Again", &[]).unwrap();
    assert!(!is_open(&devices, lamp));
}

#[test]
fn what_would_be_dropped_without_a_word_has_a_reason() {
    let mut devices = devices(2);
    let (lamp, nobody) = (device(0), device(9));
    let tag = |tags: &[&str]| DevicesRequest::Tag {
        device: lamp,
        tags: tags
            .iter()
            .map(|&value| Tag {
                group: None,
                value: value.into(),
            })
            .collect(),
    };
    let rename = |name: &str| DevicesRequest::Rename {
        device: lamp,
        name: name.into(),
    };
    let show = |name: &str| DevicesRequest::Setup {
        id: 1,
        device: lamp,
        setup: DeviceSetup::Rename(name.into()),
    };
    let accept = |functions: &[Function]| DevicesRequest::Accept {
        device: lamp,
        functions: functions.into(),
    };
    let folders = |count| DevicesRequest::Folders(vec!["Room".into(); count]);
    let known = output("light", 8);
    for (request, expected) in [
        (read(1, lamp), None),
        (read(1, nobody), Some(DeviceProblem::UnknownDevice)),
        (
            DevicesRequest::Remove { device: nobody },
            Some(DeviceProblem::UnknownDevice),
        ),
        (
            DevicesRequest::Allow {
                device: nobody,
                rights: Rights::ALL,
            },
            Some(DeviceProblem::UnknownDevice),
        ),
        // The view says it again by itself.
        (DevicesRequest::Watch(Some(nobody)), None),
        (rename("Heater"), None),
        // The same letters in another size are its own name.
        (rename("LAMP 0"), None),
        (rename("lamp 1"), Some(DeviceProblem::Name)),
        (rename(" "), Some(DeviceProblem::Name)),
        (show("Lamp 0"), None),
        (show("Heater"), Some(DeviceProblem::ChangedMeanwhile)),
        (tag(&["garage"]), None),
        (tag(&["gar\nage"]), Some(DeviceProblem::Busy)),
        (tag(&["garage"; 9]), Some(DeviceProblem::Busy)),
        (folders(3), None),
        (folders(4), Some(DeviceProblem::Busy)),
        // Somebody else said yes to the same ones already.
        (accept(core::slice::from_ref(&known)), None),
        (accept(&[output("heater", 9)]), Some(DeviceProblem::Changed)),
        (DevicesRequest::StopMoving, None),
    ] {
        assert_eq!(devices.objection(&request), expected, "{request:?}");
    }

    // With an objection, nothing but an answer happens.
    let before = devices.save();
    for request in [rename("lamp 1"), tag(&["gar\nage"]), folders(4)] {
        assert_eq!(devices.handle(Input::Chat(request), NOW), []);
    }
    let said = DevicesRequest::Say {
        device: nobody,
        function: "light".into(),
        said: Said::default(),
    };
    assert_eq!(devices.objection(&said), Some(DeviceProblem::UnknownDevice));
    assert_eq!(devices.handle(Input::Chat(said), NOW), []);
    assert_eq!(devices.save(), before);
}

#[test]
fn at_every_cable_a_device_hears_who_leads() {
    let home = two();
    let keys = [0, 1].map(|at| home.pcs[at].center.own_key().unwrap());
    let leads = [0, 1].map(|at| home.pcs[at].center.devices.lead_at_cable().unwrap());
    assert_eq!(leads[0], leads[1]);
    assert_eq!(leads[1].leader, keys[0]);
    let managers: Vec<PublicKey> = leads[1].managers.iter().map(|one| one.0).collect();
    assert_eq!(managers, keys);
    // Only the leader tells it over the network.
    let lead = home.pcs[0].center.devices.lead_for_new();
    assert_eq!(lead.as_ref(), Some(&leads[0]));
    assert_eq!(home.pcs[1].center.devices.lead_for_new(), None);
}

#[test]
fn whoever_waits_for_a_device_hears_that_the_list_is_another_one() {
    let mut home = two();
    let lamp = device(0);
    home.pcs[0]
        .center
        .devices
        .know(lamp, &[output("light", 8)], "");
    home.pass(5);
    for id in home.pcs[1].lines.keys().copied().collect::<Vec<_>>() {
        home.cut(1, id);
    }
    home.pcs[0].is_on = false;
    home.pass(40);
    home.ask(1, DevicesRequest::TakeOver);
    home.pcs[0].is_on = true;
    home.pcs[0].events.clear();
    let mut asked = 0;
    while !home.pcs[0].center.devices.is_passive() {
        home.ask(0, read(asked, lamp));
        asked += 1;
        assert!(asked < 90, "nobody overruled it");
        home.pass(1);
    }
    let events = home.pcs[0].events.iter();
    let mut answered: Vec<u32> = events
        .filter_map(|event| match event {
            DevicesEvent::Failed { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    answered.sort_unstable();
    assert_eq!(answered, (0..asked).collect::<Vec<u32>>());

    // The same if this computer leaves the unit.
    let mut devices = devices(1);
    assert_eq!(devices.handle(Input::Chat(read(7, lamp)), NOW), []);
    let outputs = devices.leave(NOW);
    let failed = Output::Chat(DevicesEvent::Failed {
        id: 7,
        problem: DeviceProblem::Unreachable,
    });
    assert_eq!(outputs.last(), Some(&failed));
}
