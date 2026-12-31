//! Where a password gets to, and where the name of a network does.

use super::*;
use crate::{DevicesEvent, DevicesRequest, home::holds, kernel::kernel};

/// The computers join one unit, so the second one gets a copy of the list.
pub fn join(home: &mut Home, stick: Stick) {
    home.second(stick);
    home.pass(Duration::from_secs(10));
    let ask = |home: &mut Home, pc: usize, request| {
        home.pcs[pc].devices.send(&request).unwrap();
        home.pass(Duration::from_secs(3));
    };
    ask(home, 0, DevicesRequest::StartUnit("Home".into()));
    ask(home, 0, DevicesRequest::AllowJoin("Kitchen".into()));
    ask(home, 1, DevicesRequest::FindUnits);
    let found = home.pcs[1].heard.iter().find_map(|event| match event {
        DevicesEvent::UnitFound { id, .. } => Some(*id),
        _ => None,
    });
    ask(home, 1, DevicesRequest::JoinUnit(found.unwrap()));
    ask(home, 0, DevicesRequest::SameDigits);
    ask(home, 1, DevicesRequest::SameDigits);
    home.pass(Duration::from_secs(60));
}

fn all_ways() -> Home {
    let mut home = unlocked();
    let sensor = home.add(Sensor::thermometer(0));
    home.plug(0, sensor);
    agree(&mut home);
    let other = home.add(Sensor::thermometer(1));
    home.plug(0, other);
    home.wait_for("Use this device?", 10);
    home.click("Another Wi-Fi");
    home.click("A Wi-Fi that is not here");
    type_wifi(&mut home, OTHER, "sevenbrownboats");
    home.wait_for("did not take the password.", 90);
    home.types(TYPED);
    home.types("\n");
    assert!(home.wait(60, |home| home.sensors[other].is_connected()));
    home.pass(Duration::from_secs(20));
    join(&mut home, Stick::default());
    home
}

#[test]
fn a_password_gets_only_from_the_keys_to_the_device() {
    let mut home = all_ways();
    let from = |service: &str, cell| (Some(service.to_string()), cell);
    // The device gets it over the cable.
    let device = [from("DeviceWifi", "keys"), from("Serial", "devices")];
    // This computer joins with what is in the file too.
    let known = [&device[..], &[from("WifiKeys", "keys")]].concat();
    let typed = [&device[..], &[from("Keys", "chat")]].concat();
    assert_eq!(home.senders_of(PASSWORD), known.iter().cloned().collect());
    for password in [TYPED, "sevenbrownboats"] {
        let senders = home.senders_of(password);
        assert!(typed.iter().all(|one| senders.contains(one)), "{senders:?}");
        // What was typed can be for this computer too.
        let mut others = senders.iter().filter(|one| !typed.contains(one));
        assert!(others.all(|one| *one == known[2]), "{senders:?}");
    }

    let log = kernel(|kernel| kernel.log.join("\n"));
    let lists: Vec<Vec<u8>> = home.pcs.iter().map(|pc| pc.stick.devices.clone()).collect();
    assert!(
        lists.iter().all(|list| holds(list, "Thermometer")),
        "both have it"
    );
    let sees: Vec<String> = home.pcs.iter_mut().map(|pc| pc.sees()).collect();
    for password in [PASSWORD, TYPED, "sevenbrownboats"] {
        assert!(!log.contains(password));
        assert!(!sees.iter().any(|text| text.contains(password)));
        for pc in &home.pcs {
            let stick = &pc.stick;
            let files = [&stick.devices, &stick.automation, &stick.unit];
            let keys = stick.keys.as_ref();
            assert!(
                !files
                    .into_iter()
                    .chain(keys)
                    .any(|file| holds(file, password))
            );
            let lines = pc.told.iter().chain(&pc.wanted);
            assert!(!lines.into_iter().any(|line| line.contains(password)));
        }
    }
}

#[test]
fn no_log_no_list_and_no_automation_gets_the_name_of_a_network() {
    let home = all_ways();
    let log = kernel(|kernel| kernel.log.join("\n"));
    for name in [NAME, OTHER] {
        assert!(!log.contains(name), "{log}");
        for (service, cell) in home.senders_of(name) {
            let service = service.expect("the manager hears no name");
            let may = [
                "DeviceWifi",
                "Devices",
                "Keys",
                "Radio",
                "Serial",
                "Wifi",
                "WifiKeys",
            ];
            assert!(may.contains(&service.as_str()), "{service} from {cell}");
        }
        for pc in &home.pcs {
            let files = [&pc.stick.devices, &pc.stick.automation, &pc.stick.unit];
            assert!(!files.into_iter().any(|file| holds(file, name)));
            let lines = pc.told.iter().chain(&pc.wanted);
            let found: Vec<_> = lines.filter(|line| line.contains(name)).collect();
            assert!(found.is_empty(), "{found:?}");
        }
    }
}
