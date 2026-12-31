//! What happens on a device when a person begins or ends to use it, over the network
//! and with the code of a real one.

use std::time::Duration;

use evolos_device::{Access, Function, Functions, Kind, Link, Password, PublicKey, Reply, Request};
use evolos_protocol::{DeviceConnectionRequest, DevicesEvent, DevicesRequest};

use crate::{
    Added, Devices, Effect, arrivals::Agreed, center_tests::Home, pairing::Paired, tests::output,
};

const GRACE: u64 = 7;

fn link(home: &mut Home, number: usize) -> Link {
    match home.things[number].device.over_cable(Request::Network) {
        Reply::Network(status) => status.link,
        other => panic!("{other:?}"),
    }
}

/// Connected, and in a Wi-Fi.
fn home(count: usize) -> Home {
    let mut home = Home::new(count);
    for thing in &mut home.things {
        let access = Access {
            name: "Home".try_into().unwrap(),
            password: Password("a long password".try_into().unwrap()),
        };
        thing.device.over_cable(Request::Join(access));
    }
    home.seconds(2);
    home
}

fn remove(home: &mut Home, number: usize) -> PublicKey {
    let device = home.things[number].device.key();
    home.chat(DevicesRequest::Remove { device });
    device
}

#[test]
fn a_device_that_is_removed_forgets_the_wifi() {
    let mut home = home(2);
    assert_ne!(link(&mut home, 0), Link::Off);
    let device = remove(&mut home, 0);
    assert!(home.events.contains(&DevicesEvent::Removed(device)));
    assert_eq!(link(&mut home, 0), Link::Off);
    assert_ne!(link(&mut home, 1), Link::Off, "only this one");
    assert_eq!(home.count_sockets(), 1, "its line is over");
    home.seconds(60);
    assert_eq!(home.count_sockets(), 1);
}

/// The network ends a line at once and drops what is not sent yet.
#[test]
fn the_line_stays_until_the_last_request_is_sent() {
    let mut home = home(1);
    let device = home.things[0].device.key();
    let request = DevicesRequest::Remove { device };
    let effects = home.center.chat(request, home.now);
    let to_network = effects.iter().filter_map(|effect| match effect {
        Effect::Network(request) => Some(request),
        _ => None,
    });
    let to_network: Vec<_> = to_network.collect();
    assert!(
        matches!(to_network[..], [DeviceConnectionRequest::Send { .. }]),
        "{to_network:?}"
    );
}

/// It leaves the Wi-Fi at once, so its answer often gets lost.
#[test]
fn a_removal_does_not_wait_for_an_answer() {
    let mut home = home(1);
    home.things[0].device.is_silent = |request| matches!(request, Request::Leave);
    let device = remove(&mut home, 0);
    assert!(home.events.contains(&DevicesEvent::Removed(device)));
    assert_eq!(home.center.devices.count(), 0);
    assert_eq!(link(&mut home, 0), Link::Off);
    home.seconds(GRACE);
    assert_eq!(home.count_sockets(), 0);

    // Something else was asked right before.
    let mut home = self::home(1);
    home.things[0].delay = Duration::from_millis(300);
    let key = home.things[0].device.key();
    home.chat(DevicesRequest::Watch(Some(key)));
    home.seconds(1);
    remove(&mut home, 0);
    home.seconds(GRACE);
    assert_eq!(link(&mut home, 0), Link::Off);
    assert_eq!(home.count_sockets(), 0);
}

#[test]
fn a_device_that_is_away_is_removed_all_the_same() {
    let mut home = home(1);
    home.pull_out(0);
    let device = remove(&mut home, 0);
    assert!(home.events.contains(&DevicesEvent::Removed(device)));
    home.seconds(60);
    assert_eq!(home.center.devices.count(), 0);
    assert_ne!(link(&mut home, 0), Link::Off, "nobody told it");
}

/// Only a few devices have a line at the same time, and the dialog said that each of
/// them forgets the Wi-Fi.
#[test]
fn many_devices_that_are_removed_forget_the_wifi() {
    const MANY: usize = 30;
    let mut home = home(MANY);
    home.seconds(120);
    assert!(home.infos().iter().all(|info| info.is_connected));
    for number in 0..MANY {
        remove(&mut home, number);
    }
    assert_eq!(home.center.devices.count(), 0);
    home.seconds(100);
    for number in 0..MANY {
        assert_eq!(link(&mut home, number), Link::Off, "{number}");
    }
    assert_eq!(home.count_sockets(), 0);
    let is_kept = |event: &DevicesEvent| matches!(event, DevicesEvent::KeepsWifi(_));
    assert!(!home.events.iter().any(is_kept));
}

/// Its power is gone, and the list has not noticed yet.
#[test]
fn a_removed_device_that_nobody_reached_is_told() {
    const MANY: usize = 12;
    let mut home = home(MANY);
    home.seconds(120);
    // This one has no line at the moment.
    let is_there = |home: &mut Home, number: usize| home.has_socket(number);
    let number = (0..MANY).find(|&number| !is_there(&mut home, number));
    let number = number.expect("there are more devices than lines");
    home.things[number].is_on = false;
    let device = remove(&mut home, number);
    assert!(home.events.contains(&DevicesEvent::Removed(device)));
    home.seconds(119);
    let keeps = DevicesEvent::KeepsWifi(format!("Device {number}"));
    assert!(!home.events.contains(&keeps));
    home.seconds(3);
    assert_eq!(
        home.events.iter().filter(|event| **event == keeps).count(),
        1
    );
    assert_ne!(link(&mut home, number), Link::Off);
    home.events.clear();
    home.seconds(60);
    assert!(!home.events.contains(&keeps));
}

#[test]
fn a_device_that_is_paired_again_keeps_its_wifi() {
    const MANY: usize = 12;
    let mut home = home(MANY);
    home.seconds(120);
    let number = (0..MANY).find(|&number| !home.has_socket(number)).unwrap();
    let key = remove(&mut home, number);
    let place = home.things[number].place();
    home.center.devices.add(key, "Attic", &[place]).unwrap();
    home.seconds(60);
    assert_ne!(link(&mut home, number), Link::Off);
}

#[test]
fn a_device_can_come_back_while_its_old_line_ends() {
    let mut home = home(1);
    home.things[0].device.is_silent = |request| matches!(request, Request::Leave);
    let key = remove(&mut home, 0);
    let place = home.things[0].place();
    home.center.devices.add(key, "Attic", &[place]).unwrap();
    home.seconds(GRACE + 5);
    assert!(home.infos()[0].is_connected);
}

fn sensors() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

/// How many functions count, and whether a person has to look at others, also after a
/// restart. `stick` has the last list that was saved.
fn accepted(home: &mut Home, stick: &mut Vec<u8>) -> (u8, bool) {
    let functions = home.infos()[0].functions;
    let mut new = Vec::new();
    while let Some(request) = home.center.next_save() {
        if let evolos_protocol::DeviceListRequest::Save { data, .. } = request {
            new.extend(data);
        }
    }
    if !new.is_empty() {
        *stick = new;
    }
    let mut after = Devices::default();
    after.load(stick).unwrap();
    assert_eq!(after.all[0].show().len(), 1 + usize::from(functions));
    home.events.clear();
    let effects = home.center.chat_connected(home.now);
    home.follow(effects);
    let mut events = home.events.iter();
    let is_new = events.any(|event| matches!(event, DevicesEvent::Changed { .. }));
    (functions, is_new)
}

/// Paired with the card, which said that it only measures.
fn paired(reports: &[Function]) -> Home {
    let mut home = Home::new(1);
    let thing = &mut home.things[0];
    let functions = Functions::from_slice(reports).unwrap();
    thing.device.over_cable(Request::Describe(functions));
    let paired = Paired {
        key: thing.device.key(),
        addresses: vec![thing.place()],
    };
    let agreed = Agreed {
        key: Some(paired.key),
        functions: vec![sensors()],
        name: Some("Thermometer".into()),
        is_typed: false,
    };
    // What came before belongs to the stick already.
    while home.center.next_save().is_some() {}
    let added = home.center.agreed(1, &agreed, &paired, home.now);
    let Ok(Added::Here(effects, _)) = added else {
        panic!("{added:?}");
    };
    home.follow(effects);
    home
}

#[test]
fn what_a_person_agreed_to_at_the_cable_counts_once() {
    let mut stick = Vec::new();
    let mut home = paired(&[sensors()]);
    home.seconds(3);
    assert_eq!(accepted(&mut home, &mut stick), (1, false));

    // The device has something else by now.
    for others in [
        vec![sensors(), output("heater", 9)],
        vec![output("sensors", 4)],
    ] {
        let mut home = paired(&others);
        home.seconds(3);
        assert_eq!(accepted(&mut home, &mut stick), (0, true));
        // It does not help to come back with the right ones later.
        let functions = Functions::from_slice(&[sensors()]).unwrap();
        home.things[0]
            .device
            .over_cable(Request::Describe(functions));
        home.seconds(30);
        assert_eq!(accepted(&mut home, &mut stick), (0, true));
    }
}

#[test]
fn a_device_that_only_got_its_wifi_stays_as_it_was() {
    let mut home = Home::new(1);
    let key = home.things[0].device.key();
    let before = home.center.devices.save();
    let agreed = Agreed {
        key: Some(key),
        ..Agreed::default()
    };
    let paired = Paired {
        key,
        addresses: vec!["192.168.1.99:48630".parse().unwrap()],
    };
    let added = home.center.agreed(1, &agreed, &paired, home.now);
    assert_eq!(added, Ok(Added::Here(Vec::new(), key)));
    assert_eq!(home.center.devices.save(), before);
}
