//! What happens on a device when a person ends to use it, over the network and with the
//! code of a real one.

use std::time::Duration;

use evolos_device::{Access, Link, Password, PublicKey, Reply, Request};
use evolos_protocol::{DeviceConnectionRequest, DevicesEvent, DevicesRequest};

use crate::{Effect, center_tests::Home};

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
