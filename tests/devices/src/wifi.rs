//! The way to the cell `keys`, which has the passwords of Wi-Fi networks.

use super::*;

/// The other end can go at any time, and an answer without a question means nothing.
#[test]
fn the_keys_come_and_go_and_say_what_they_want() {
    let mut machine = Machine::new(Harm::Harmless);
    for number in 0..3 {
        let mut keys: Link<DeviceWifiEvent, DeviceWifiRequest> =
            machine.connect(Service::DeviceWifi);
        let login = WifiLogin {
            name: "Harbour".into(),
            password: "horse battery".into(),
        };
        let given = DeviceWifiEvent::Given { number, login };
        keys.send(&given).unwrap();
        machine.pass(1);
        assert!(keys.receive().unwrap().is_none(), "nobody asked for it");
    }
    machine.pass(1);
    machine.ask(&DevicesRequest::Pair {
        id: 5,
        port: 1,
        name: Some("Hall".into()),
        wifi: PairWifi::Known("Harbour".into()),
        met: None,
    });
    machine.ask(&DevicesRequest::Rejoin {
        id: 6,
        port: 1,
        wifi: PairWifi::Keep,
        met: 1,
    });
    for (id, problem) in [
        (5, PairingProblem::NoPassword),
        (6, PairingProblem::Changed),
    ] {
        let answer = DevicesEvent::NotPaired { id, problem };
        assert!(machine.told.contains(&answer), "{answer:?}");
    }
    let log = kernel(|kernel| kernel.log.join("\n"));
    assert!(!log.contains("Harbour") && !log.contains("horse"));
}
