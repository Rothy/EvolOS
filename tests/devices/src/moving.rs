//! A device in the network goes to another Wi-Fi, while the cell `keys`, the chat and a
//! cable all want something.

use evolos_device::{Access, Password, Reply};

use super::{
    wifi::{NAME, PASSWORD, given, known},
    *,
};

impl Machine {
    /// A light in the Wi-Fi "Old", and a thermometer at the cable. The rule says that all
    /// belong in [`NAME`].
    fn with_light_and_thermometer() -> Machine {
        let mut machine = Machine::with_thermometer();
        let light = &mut machine.device;
        light.board.set_firmware("0.9.1");
        light.over_cable(Request::Join(Access {
            name: "Old".try_into().unwrap(),
            password: Password("not-the-new-one".try_into().unwrap()),
        }));
        light.is_silent = |request| matches!(request, Request::Join(_));
        machine.join();
        machine.network = Some(machine.connect(Service::DeviceConnections));
        machine.pass(3);
        machine.ask(&DevicesRequest::SetWifi {
            id: 20,
            place: None,
            network: Some(WifiName(NAME.into())),
        });
        machine.pass(2);
        assert_eq!(machine.desk().asked, [], "a rule alone asks for nothing");
        machine
    }

    /// The light is in the network that it was told.
    fn join(&mut self) {
        let own = [PLACE.parse::<SocketAddr>().unwrap().ip()];
        let own = own.into_iter().collect();
        let turn = self.device.node.network().0;
        self.device.node.network_connected(turn, &own, -50);
    }

    fn move_light(&mut self) {
        let light = self.device.key();
        for request in move_devices(21, &WifiName(NAME.into()), &[light]) {
            self.ask(&request);
        }
        assert!(self.told.contains(&DevicesEvent::Done { id: 21 }));
    }

    fn end(&self) -> Option<MoveEnd> {
        let mut events = self.told.iter().rev();
        let moving = events.find_map(|event| match event {
            DevicesEvent::Moving(moving) => Some(moving),
            _ => None,
        });
        match moving?.step {
            MoveStep::Over(end) => Some(end),
            _ => None,
        }
    }

    fn password_of_light(&self) -> String {
        let access = self.device.node.network().1.unwrap();
        access.password.0.as_str().into()
    }

    fn numbers(&mut self) -> Vec<u32> {
        let all = self
            .desk()
            .asked
            .iter()
            .filter_map(|request| match request {
                DeviceWifiRequest::Give { number, .. } => Some(*number),
                _ => None,
            });
        all.collect()
    }
}

/// One password for both ways to a device. Nobody else sees it.
#[test]
fn nobody_sees_the_password_of_a_pairing_and_a_move() {
    let mut machine = Machine::with_light_and_thermometer();
    let id = machine.say_yes(known());
    machine.wait(8);
    assert!(matches!(machine.outcome(id), Some(Ok(_))));

    machine.move_light();
    machine.wait(3);
    assert_eq!(machine.password_of_light(), PASSWORD);
    machine.join();
    machine.wait(20);
    assert_eq!(machine.end(), Some(MoveEnd::Done));
    let Reply::Network(status) = machine.device.over_cable(Request::Network) else {
        panic!("no answer");
    };
    assert_eq!(status.kept.unwrap().as_str(), NAME);

    let asked = machine.desk().asked.clone();
    let [
        DeviceWifiRequest::Give { number: first, .. },
        DeviceWifiRequest::Works { number: paired },
        DeviceWifiRequest::Give { number: second, .. },
        DeviceWifiRequest::Works { number: moved },
    ] = asked[..]
    else {
        panic!("{asked:?}");
    };
    assert!(first == paired && second == moved && first != second);
    assert!(!machine.saved.is_empty());
    let log = kernel(|kernel| kernel.log.join("\n"));
    assert!(log.contains("moving devices: 1 of 1"), "{log}");
    machine.assert_secret();
}

/// Both ask at the same time, and the answers come in the other order.
#[test]
fn a_pairing_and_a_move_do_not_mix_up_their_answers() {
    let mut machine = Machine::with_light_and_thermometer();
    machine.desk().is_slow = true;
    machine.move_light();
    let id = machine.say_yes(known());
    machine.wait(1);
    let [of_move, of_pairing] = machine.numbers()[..] else {
        panic!("two questions");
    };
    let keys = machine.desk().keys.as_mut().unwrap();
    keys.send(&given(of_pairing, PASSWORD)).unwrap();
    machine.wait(8);
    assert!(matches!(machine.outcome(id), Some(Ok(_))));
    assert_eq!(machine.password_of_light(), "not-the-new-one");
    let keys = machine.desk().keys.as_mut().unwrap();
    keys.send(&given(of_move, PASSWORD)).unwrap();
    machine.wait(1);
    assert_eq!(machine.password_of_light(), PASSWORD);
    machine.join();
    machine.wait(20);
    assert_eq!(machine.end(), Some(MoveEnd::Done));
    machine.assert_secret();
}

#[test]
fn without_the_keys_a_move_ends() {
    // They go while they are asked.
    let mut machine = Machine::with_light_and_thermometer();
    machine.desk().is_slow = true;
    machine.move_light();
    let [number] = machine.numbers()[..] else {
        panic!("one question");
    };
    machine.desk().keys = None;
    machine.wait(1);
    assert_eq!(machine.end(), Some(MoveEnd::NoPassword));
    // New ones say something that nobody asked them.
    let mut keys: Link<DeviceWifiEvent, DeviceWifiRequest> = machine.connect(Service::DeviceWifi);
    keys.send(&given(number, PASSWORD)).unwrap();
    machine.desk().keys = Some(keys);
    machine.wait(120);
    assert_eq!(machine.password_of_light(), "not-the-new-one");
    assert_eq!(machine.numbers().len(), 1);

    // Nobody is there at all.
    machine.desk().keys = None;
    machine.wait(1);
    machine.told.clear();
    machine.move_light();
    machine.wait(1);
    assert_eq!(machine.end(), Some(MoveEnd::NoPassword));
    machine.assert_secret();
}
