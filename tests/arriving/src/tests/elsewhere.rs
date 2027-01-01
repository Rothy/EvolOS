//! The person sits at a computer, and another one keeps the list. No computer reaches the
//! other one here, as after a new router.

use super::{secrets::join, *};
use crate::{DevicesEvent, DevicesRequest, PairWifi, PairingProblem};
use evolos_device::{Reply, Request};

const KITCHEN: usize = 1;

/// The person has a device in the living room, sits down in the kitchen and opens the
/// file of keys there.
fn in_the_kitchen() -> (Home, usize) {
    let mut home = Home::new(Stick::default(), None, both());
    home.pass(Duration::from_secs(10));
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    type_wifi(&mut home, OTHER, TYPED);
    home.wait_for(QUESTION, 60);
    home.hang_up(sensor);
    join(&mut home, with_keys());
    home.seat = KITCHEN;
    open_keys(&mut home);
    home.cut_lines();
    home.pass(Duration::from_secs(20));
    (home, sensor)
}

#[test]
fn a_known_device_gets_its_wifi_without_the_other_computer() {
    let (mut home, sensor) = in_the_kitchen();
    home.sensors[sensor].power(false);
    home.around = vec![(NAME, PASSWORD)];
    home.pass(Duration::from_secs(5));
    let key = home.sensors[sensor].device.key();
    let managers = |home: &mut Home| {
        let device = &mut home.sensors[sensor].device;
        device.over_cable(Request::Managers)
    };
    let before = managers(&mut home);
    assert!(matches!(&before, Reply::Managers(list) if list.all.len() == 2));
    home.plug(KITCHEN, sensor);
    home.wait_for("This says it is Thermometer. It is not in your Wi-Fi", 90);
    home.click("Give it");
    home.wait_for("Thermometer is in your Wi-Fi again.", 90);
    assert_joined(&home, sensor, NAME, PASSWORD);
    assert_eq!(home.sensors[sensor].device.key(), key);
    assert_eq!(managers(&mut home), before, "only its Wi-Fi is new");
    // The keys of the kitchen gave it, and only this computer has it.
    let from = |service: &str, cell| (Some(service.to_string()), cell);
    let expected = [
        from("DeviceWifi", "keys"),
        from("Serial", "devices"),
        // For its own Wi-Fi card.
        from("WifiKeys", "keys"),
    ];
    assert_eq!(home.senders_of(PASSWORD), expected.into());
}

#[test]
fn a_new_device_gets_nothing_without_the_other_computer() {
    let (mut home, _) = in_the_kitchen();
    let sensor = home.add(Sensor::thermometer(1));
    let port = home.plug(KITCHEN, sensor);
    let title = "The computer that keeps your list does not answer";
    home.wait_for(title, 30);
    home.wait_for("Switch it on, or plug the device in there.", 0);
    home.never_says("Use it");
    home.click("Try again");
    home.wait_for("It still does not answer.", 5);

    // Also if the chat asks for it.
    let id = 77;
    let pair = DevicesRequest::Pair {
        id,
        port,
        name: None,
        wifi: PairWifi::Known(NAME.into()),
        met: None,
    };
    home.pcs[KITCHEN].devices.send(&pair).unwrap();
    home.pass(Duration::from_secs(10));
    let heard = &home.pcs[KITCHEN].heard;
    let problem = PairingProblem::Away;
    assert!(heard.contains(&DevicesEvent::NotPaired { id, problem }));
    let has_begun = |event: &DevicesEvent| matches!(event, DevicesEvent::Pairing { .. });
    assert!(!heard.iter().any(has_begun), "nobody touched the port");
    assert_eq!(home.sensors[sensor].login(), None);
    let own = (Some("WifiKeys".to_string()), "keys");
    assert_eq!(home.senders_of(PASSWORD), [own].into());
    home.click("Close");
    home.pass(Duration::from_secs(30));
    home.never_says(title);
}
