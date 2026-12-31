//! The person sits at a computer, another one keeps the list, and both reach each other.

use super::{
    pulled::{drive, pull_everywhere},
    secrets::join,
    *,
};
use crate::{
    DeskState, DeviceProblem, DevicesEvent, DevicesRequest, PairingProblem, PairingStep,
    SerialEvent, Service, Tag, home::holds, kernel::kernel,
};
use evolos_device::{PublicKey, Reply, Request, Rights};

const STUDY: usize = 0;
const KITCHEN: usize = 1;
const READY: &str = "Thermometer is ready.";

/// The study keeps the list and knows no password. The person sits down in the kitchen and
/// opens the file of keys there.
fn in_the_kitchen() -> Home {
    let mut home = Home::new(Stick::default(), None, both());
    home.pass(Duration::from_secs(10));
    join(&mut home, with_keys());
    home.seat = KITCHEN;
    open_keys(&mut home);
    assert!(home.wait(30, is_open), "{:?}", desk(&home));
    home
}

fn desk(home: &Home) -> Option<DeskState> {
    let mut heard = home.pcs[KITCHEN].heard.iter().rev();
    heard.find_map(|event| match event {
        DevicesEvent::Desk(state) => Some(*state),
        _ => None,
    })
}

fn is_open(home: &mut Home) -> bool {
    desk(home) == Some(DeskState::Open)
}

fn keys_of_managers(home: &Home) -> Vec<PublicKey> {
    let mut heard = home.pcs[STUDY].heard.iter().rev();
    let unit = heard.find_map(|event| match event {
        DevicesEvent::Unit(unit) => unit.as_ref(),
        _ => None,
    });
    let managers = unit.expect("there is one").managers.iter();
    managers.map(|one| one.key).collect()
}

/// The devices that a chat shows now, by their names.
fn shown(home: &Home, pc: usize) -> Vec<(String, PublicKey, bool)> {
    let mut all: Vec<(String, PublicKey, bool)> = Vec::new();
    for event in &home.pcs[pc].heard {
        match event {
            DevicesEvent::Device(info) => {
                let new = (info.name.clone(), info.key, info.is_connected);
                match all.iter_mut().find(|one| one.1 == info.key) {
                    Some(old) => *old = new,
                    None => all.push(new),
                }
            }
            DevicesEvent::Removed(key) => all.retain(|one| one.1 != *key),
            _ => {}
        }
    }
    all.sort_by(|one, other| one.0.cmp(&other.0));
    all
}

/// The computer that keeps the list reaches it, and both persons and both sticks have it
/// once.
#[track_caller]
fn assert_in_both(home: &mut Home, sensor: usize) {
    let key = home.sensors[sensor].device.key();
    let expected = vec![("Thermometer".to_string(), key, true)];
    let is_there = |home: &mut Home| {
        [STUDY, KITCHEN]
            .iter()
            .all(|&pc| shown(home, pc) == expected)
    };
    let is_there = home.wait(120, is_there);
    let both = [shown(home, STUDY), shown(home, KITCHEN)];
    assert!(is_there, "{both:?}, not {expected:?}");
    home.pass(Duration::from_secs(20));
    for pc in &home.pcs {
        assert!(holds(&pc.stick.devices, "Thermometer"));
        assert!(!holds(&pc.stick.devices, "Thermometer 2"));
    }
}

/// How often a password went from the file of keys to a device.
fn passwords(home: &Home) -> usize {
    home.count_sent(Service::DeviceWifi, "keys", |data| holds(data, PASSWORD))
}

#[test]
fn a_new_device_gets_into_the_list_of_the_other_computer() {
    let mut home = in_the_kitchen();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(KITCHEN, sensor);
    home.wait_for("Use this device?", 30);
    home.wait_for("It joins your Wi-Fi \"Harbour\"", 0);
    home.click("Use it");
    home.wait_for(READY, 90);
    assert_joined(&home, sensor, NAME, PASSWORD);
    assert_in_both(&mut home, sensor);

    let [study, kitchen] = keys_of_managers(&home)[..] else {
        panic!("two computers");
    };
    let device = &mut home.sensors[sensor].device;
    let Reply::Managers(list) = device.over_cable(Request::Managers) else {
        panic!("it knows its managers");
    };
    assert_eq!(list.leader, Some(study));
    assert_eq!(list.all.len(), 2);
    assert!(list.all.iter().any(|one| one.key == kitchen));

    // The computer with the list never hears the password.
    let from = |service: &str, cell| (Some(service.to_string()), cell);
    let expected = [
        from("DeviceWifi", "keys"),
        from("Serial", "devices"),
        // For its own Wi-Fi card.
        from("WifiKeys", "keys"),
    ];
    assert_eq!(home.senders_of(PASSWORD), expected.into());

    // Plugged in again, it is an old friend.
    home.pull(sensor);
    home.pass(Duration::from_secs(5));
    home.plug(KITCHEN, sensor);
    home.pass(Duration::from_secs(60));
    home.never_says("Use this device?");
    assert_in_both(&mut home, sensor);
    assert_eq!(passwords(&home), 1);
}

#[test]
fn a_new_device_ends_well_at_every_moment_for_two_computers() {
    let begin = || {
        let mut home = in_the_kitchen();
        let sensor = home.add(Sensor::thermometer(0));
        (home, sensor)
    };
    let (pulled, paired) = pull_everywhere(begin, NAME, PASSWORD);
    assert!(pulled > 20, "only {pulled} moments");
    assert!(paired > 0 && paired < pulled, "{paired} of {pulled}");
}

/// The other computer is away for a while, from every moment on.
#[test]
fn a_line_that_ends_loses_no_device() {
    let (mut in_time, mut later) = (0, 0);
    for rounds in 0.. {
        let mut home = in_the_kitchen();
        let sensor = home.add(Sensor::thermometer(0));
        home.pcs[KITCHEN].heard.clear();
        home.cut_after = Some(rounds);
        home.plug(KITCHEN, sensor);
        home.wait(60, |home| {
            if home.pc().place_of("Use it").is_some() {
                home.pc().click("Use it");
                home.settle();
            }
            home.cut_after.is_none() || home.pc().sees().contains(READY)
        });
        if home.cut_after.is_some() {
            break;
        }
        let is_joined = home.wait(40, |home| home.sensors[sensor].is_connected());
        home.mend_lines();
        // Without the other computer, nothing of it has begun, or it went on by itself.
        if !is_joined {
            later += 1;
            assert_eq!(home.sensors[sensor].login(), None, "after {rounds}");
            assert!(
                drive(&mut home, sensor),
                "after {rounds}: {}",
                home.pc().sees()
            );
        } else {
            in_time += 1;
        }
        assert_in_both(&mut home, sensor);
        assert_joined(&home, sensor, NAME, PASSWORD);
        assert_eq!(passwords(&home), 1, "after {rounds}");
    }
    assert!(in_time > 10 && later > 5, "{in_time} and {later}");
}

/// Until the device has the Wi-Fi, and then nobody reaches the other computer.
fn paired_without_a_line() -> (Home, usize) {
    let mut home = in_the_kitchen();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(KITCHEN, sensor);
    home.click("Use it");
    let has_begun = |home: &mut Home| {
        let mut heard = home.pcs[KITCHEN].heard.iter();
        heard.any(|event| matches!(event, DevicesEvent::Pairing { step, .. } if *step != PairingStep::Asking))
    };
    assert!(home.wait(30, has_begun));
    home.cut_lines();
    assert!(home.wait(30, |home| home.sensors[sensor].is_connected()));
    (home, sensor)
}

#[test]
fn whoever_waits_too_long_adds_it_later_with_one_click() {
    let (mut home, sensor) = paired_without_a_line();
    home.pass(Duration::from_secs(60));
    let is_away = |home: &mut Home| {
        let mut heard = home.pcs[KITCHEN].heard.iter();
        let problem = PairingProblem::Away;
        heard.any(|event| matches!(event, DevicesEvent::NotPaired { problem: one, .. } if *one == problem))
    };
    assert!(!is_away(&mut home), "too early");
    assert!(home.wait(80, is_away));
    let ready = "The device is ready, but the computer that keeps your list does not answer.";
    home.wait_for(ready, 5);
    home.mend_lines();
    home.wait_for("It stays in the Wi-Fi \"Harbour\".", 120);
    home.click("Use it");
    home.wait_for(READY, 60);
    assert_in_both(&mut home, sensor);
    assert_eq!(passwords(&home), 1, "it has it already");
}

/// The study is broken, and the person gives the list to the kitchen in the middle of it.
#[test]
fn whoever_takes_over_adds_the_device_itself() {
    let (mut home, sensor) = paired_without_a_line();
    home.pass(Duration::from_secs(20));
    let devices = &mut home.pcs[KITCHEN].devices;
    devices.send(&DevicesRequest::TakeOver).unwrap();
    let is_paired = |home: &mut Home| {
        let mut heard = home.pcs[KITCHEN].heard.iter();
        heard.any(|event| matches!(event, DevicesEvent::Paired { .. }))
    };
    assert!(home.wait(60, is_paired), "{}", home.pc().sees());
    let key = home.sensors[sensor].device.key();
    let has_it = |home: &mut Home| shown(home, KITCHEN) == [("Thermometer".into(), key, true)];
    assert!(home.wait(60, has_it), "{:?}", shown(&home, KITCHEN));
    assert_eq!(desk(&home), Some(DeskState::Here));
    // The study comes back and follows, and so does the device.
    home.mend_lines();
    assert_in_both(&mut home, sensor);
    let kitchen = keys_of_managers(&home)[KITCHEN];
    let device = &mut home.sensors[sensor].device;
    let Reply::Managers(list) = device.over_cable(Request::Managers) else {
        panic!("it knows its managers");
    };
    assert_eq!(list.leader, Some(kitchen));
}

#[test]
fn a_card_that_waits_goes_on_when_the_line_is_back() {
    let mut home = in_the_kitchen();
    home.cut_lines();
    home.pass(Duration::from_secs(20));
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(KITCHEN, sensor);
    let title = "The computer that keeps your list does not answer";
    home.wait_for(title, 30);
    assert_eq!(home.pc().place_of("Use it"), None);
    home.mend_lines();
    home.wait_for("It joins your Wi-Fi \"Harbour\"", 120);
    home.never_says(title);
    home.click("Use it");
    home.wait_for(READY, 90);
    assert_in_both(&mut home, sensor);
}

#[test]
fn two_people_add_a_device_at_the_same_time() {
    let mut home = at_a_cable();
    join(&mut home, with_keys());
    home.seat = KITCHEN;
    open_keys(&mut home);
    assert!(home.wait(30, is_open));
    let sensors = [0, 1].map(|at| home.add(Sensor::thermometer(at)));
    for pc in [STUDY, KITCHEN] {
        home.plug(pc, sensors[pc]);
    }
    for pc in [STUDY, KITCHEN] {
        home.wait_at(pc, "Use this device?", 30);
    }
    home.pass(Duration::from_secs(1));
    for pc in [STUDY, KITCHEN] {
        home.pcs[pc].click("Use it");
    }
    let mut keys = sensors.map(|sensor| home.sensors[sensor].device.key());
    keys.sort_by_key(|key| key.0);
    let have_both = |home: &mut Home| {
        [STUDY, KITCHEN].iter().all(|&pc| {
            let all = shown(home, pc);
            let mut found: Vec<_> = all.iter().map(|one| one.1).collect();
            found.sort_by_key(|key| key.0);
            let names: Vec<_> = all.iter().map(|one| one.0.as_str()).collect();
            let is_connected = all.iter().all(|one| one.2);
            found == keys && names == ["Thermometer", "Thermometer 2"] && is_connected
        })
    };
    let is_there = home.wait(120, have_both);
    assert!(
        is_there,
        "{:?}",
        [shown(&home, STUDY), shown(&home, KITCHEN)]
    );
    for sensor in sensors {
        assert_joined(&home, sensor, NAME, PASSWORD);
    }
}

/// One click of a person, with more requests than a channel holds. In the middle of them,
/// the other person changes the same device.
#[test]
fn a_long_click_never_looks_as_if_somebody_had_seen_more() {
    let mut home = in_the_kitchen();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(KITCHEN, sensor);
    home.click("Use it");
    home.wait_for(READY, 90);
    assert_in_both(&mut home, sensor);
    home.pass(Duration::from_secs(20));
    home.pcs[KITCHEN].heard.clear();

    let device = home.sensors[sensor].device.key();
    let read = |tag: &str| vec![Tag::read(tag).unwrap()];
    let tag = |home: &mut Home, pc: usize, tag: &str| {
        let tags = read(tag);
        let request = DevicesRequest::Tag { device, tags };
        home.pcs[pc].devices.send(&request).unwrap();
    };
    tag(&mut home, STUDY, "Room: Cellar");
    let kitchen = &mut home.pcs[KITCHEN].devices;
    for _ in 0..100 {
        // About nothing, and it takes its place in the channel.
        kitchen.send(&DevicesRequest::Watch(None)).unwrap();
    }
    tag(&mut home, KITCHEN, "Room: Kitchen");
    home.settle();
    home.pass(Duration::from_secs(5));
    let problem = DeviceProblem::ChangedMeanwhile;
    let refused = DevicesEvent::NotTaken {
        device: Some(device),
        problem,
    };
    assert!(home.pcs[KITCHEN].heard.contains(&refused));
    let tags = |home: &Home| {
        [STUDY, KITCHEN].map(|pc| {
            let mut heard = home.pcs[pc].heard.iter().rev();
            heard.find_map(|event| match event {
                DevicesEvent::Device(info) => Some(info.tags.clone()),
                _ => None,
            })
        })
    };
    let everywhere = |tag: &str| [Some(read(tag)), Some(read(tag))];
    assert_eq!(tags(&home), everywhere("Room: Cellar"));

    // Whoever has seen it may change it.
    tag(&mut home, KITCHEN, "Room: Kitchen");
    home.pass(Duration::from_secs(20));
    assert_eq!(tags(&home), everywhere("Room: Kitchen"));
}

/// More waits for the chat in the study than a short queue holds.
#[test]
fn a_chat_that_hangs_stops_nobody_at_another_computer() {
    let mut home = in_the_kitchen();
    let sensor = home.add(Sensor::with_light(0));
    home.plug(STUDY, sensor);
    home.seat = STUDY;
    type_wifi(&mut home, OTHER, TYPED);
    let key = home.sensors[sensor].device.key();
    let is_there = |home: &mut Home| shown(home, KITCHEN).iter().any(|one| one.1 == key && one.2);
    assert!(home.wait(90, is_there), "{}", home.pc().sees());
    let Reply::Functions(all) = home.sensors[sensor].device.over_cable(Request::Functions) else {
        panic!("it has a light");
    };
    let (device, functions) = (key, all.to_vec());
    let rights = Rights::ALL;
    for request in [
        DevicesRequest::Accept { device, functions },
        DevicesRequest::Allow { device, rights },
    ] {
        home.pcs[STUDY].devices.send(&request).unwrap();
    }
    home.pass(Duration::from_secs(20));

    home.pcs[STUDY].hangs = true;
    let heard = home.pcs[STUDY].heard.len();
    for port in 1000..1200 {
        let found = SerialEvent::Found {
            port,
            vendor: 1,
            product: 1,
            name: "Something".into(),
        };
        home.pcs[STUDY].usb.send(&found).unwrap();
    }
    home.pass(Duration::from_secs(30));
    let id = 77;
    let switch = DevicesRequest::Switch {
        id,
        device: key,
        function: "garden light".into(),
        on: true,
        agreed: true,
    };
    home.pcs[KITCHEN].devices.send(&switch).unwrap();
    let is_done = |home: &mut Home| {
        let done = DevicesEvent::State { id, on: true };
        home.pcs[KITCHEN].heard.contains(&done)
    };
    let is_done = home.wait(10, is_done);
    assert!(is_done, "{:?}", home.pcs[KITCHEN].heard.last());
    assert_eq!(home.sensors[sensor].device.board.pin(8), Some(true));
    assert_eq!(home.pcs[STUDY].heard.len(), heard);
}

/// Somebody can look at the log for a mistake, and it names nobody.
#[test]
fn the_log_names_no_device_and_no_network() {
    let mut home = in_the_kitchen();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(KITCHEN, sensor);
    home.click("Use it");
    home.wait_for(READY, 90);
    let log = kernel(|kernel| kernel.log.join("\n"));
    assert!(log.contains("paired a device for another computer"));
    for words in [NAME, PASSWORD, "Thermometer", "Kitchen"] {
        assert!(!log.contains(words), "{words}");
    }
}
