//! From plugging in a sensor to its Wi-Fi: the USB driver, the cell `keys` and the chat
//! are played here, and the sensor runs the code of a real one.

use std::net::IpAddr;

use evolos_device::{
    Access, Addresses, Functions, Link as DeviceLink, NetworkProblem, Password, Reply,
};
use evolos_fake_device::THERMOMETER;

use super::*;

const PORT: u32 = 3;
/// Easy to find, wherever they are.
pub const NAME: &str = "Harbour";
pub const PASSWORD: &str = "horse battery";

/// What is at the cable, and the cell `keys`.
pub struct Desk {
    usb: Link<SerialEvent, SerialRequest>,
    pub keys: Option<Link<DeviceWifiEvent, DeviceWifiRequest>>,
    device: FakeDevice,
    /// What a person let devices have.
    lets: Option<&'static str>,
    /// It is opening its file, and answers nothing.
    pub is_slow: bool,
    /// The keyboard of the device comes right before the answer.
    has_keyboard: bool,
    pub asked: Vec<DeviceWifiRequest>,
    is_open: bool,
}

impl Desk {
    /// Returns whether there was anything to do.
    pub fn answer(&mut self) -> bool {
        // As the driver does it, what did not fit goes out now.
        let mut is_new = self.usb.is_behind();
        self.usb.flush().unwrap();
        while let Some(keys) = &mut self.keys
            && let Ok(Some((request, _))) = keys.receive()
        {
            is_new = true;
            self.asked.push(request.clone());
            let DeviceWifiRequest::Give { number, name } = request else {
                continue;
            };
            assert_eq!(name, NAME);
            if self.is_slow {
                continue;
            }
            if self.has_keyboard {
                let port = PORT;
                self.usb.send(&SerialEvent::BesideInput { port }).unwrap();
            }
            let event = match self.lets {
                Some(password) => given(number, password),
                None => DeviceWifiEvent::NotGiven { number },
            };
            keys.send(&event).unwrap();
        }
        while let Ok(Some((request, _))) = self.usb.receive() {
            is_new = true;
            match request {
                SerialRequest::Open { port, .. } => {
                    self.is_open = true;
                    self.usb.send(&SerialEvent::Opened { port }).unwrap();
                }
                SerialRequest::Close { .. } => self.is_open = false,
                SerialRequest::Write { port, bytes } => {
                    assert!(self.is_open);
                    let bytes = self.device.arrived_by_cable(&bytes);
                    if !bytes.is_empty() {
                        let event = SerialEvent::Data { port, bytes };
                        self.usb.send(&event).unwrap();
                    }
                }
                SerialRequest::SetLines { .. } => panic!("the device must not start again"),
            }
        }
        is_new
    }

    fn use_radio(&mut self) {
        self.device.node.work();
        if let (_, Some(access)) = self.device.node.network() {
            if access.password.0 == PASSWORD {
                let own: [IpAddr; 1] = ["192.168.1.77".parse().unwrap()];
                let own = Addresses::from_slice(&own).unwrap();
                self.device
                    .node
                    .network_connected(self.device.node.network().0, &own, -50);
            } else {
                self.device
                    .node
                    .network_failed(self.device.node.network().0, NetworkProblem::Password);
            }
        }
    }

    fn link(&mut self) -> DeviceLink {
        match self.device.over_cable(Request::Network) {
            Reply::Network(status) => status.link,
            other => panic!("{other:?}"),
        }
    }
}

pub fn given(number: u32, password: &str) -> DeviceWifiEvent {
    let login = WifiLogin {
        name: NAME.into(),
        password: password.into(),
    };
    DeviceWifiEvent::Given { number, login }
}

pub fn known() -> PairWifi {
    PairWifi::Known(NAME.into())
}

fn bus() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

impl Machine {
    /// With a person who has just plugged in a thermometer.
    pub fn with_thermometer() -> Machine {
        let mut machine = Machine::with_desk(&[bus()]);
        machine.desk().device.board.plug(THERMOMETER);
        machine.plug_in();
        machine.wait(8);
        machine
    }

    fn with_desk(functions: &[Function]) -> Machine {
        let mut machine = Machine::empty(outputs(0), Machine::list);
        machine.pass(1);
        machine.put_up_desk(functions);
        machine
    }

    fn put_up_desk(&mut self, functions: &[Function]) {
        self.desk = Some(Desk {
            usb: self.connect(Service::Serial),
            keys: Some(self.connect(Service::DeviceWifi)),
            device: FakeDevice::new(functions),
            lets: Some(PASSWORD),
            is_slow: false,
            has_keyboard: false,
            asked: Vec::new(),
            is_open: false,
        });
    }

    pub fn desk(&mut self) -> &mut Desk {
        self.desk.as_mut().unwrap()
    }

    fn usb(&mut self, event: SerialEvent) {
        self.desk().usb.send(&event).unwrap();
        self.settle();
    }

    fn plug_in(&mut self) {
        self.usb(SerialEvent::Found {
            port: PORT,
            vendor: 0x303A,
            product: 0x1001,
            name: "a port".into(),
        });
    }

    pub fn wait(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.pass(1);
            self.desk().use_radio();
        }
    }

    fn mets(&self) -> Vec<Met> {
        let mets = self.told.iter().filter_map(|event| match event {
            DevicesEvent::Met(met) => Some((**met).clone()),
            _ => None,
        });
        mets.collect()
    }

    fn met(&self) -> Met {
        self.mets().pop().expect("the device said what it is")
    }

    /// The card. Returns the number of the wish.
    pub fn say_yes(&mut self, wifi: PairWifi) -> u32 {
        let met = Some(self.met().number);
        self.ask(&DevicesRequest::Pair {
            id: 5,
            port: PORT,
            name: None,
            wifi,
            met,
        });
        5
    }

    fn rejoin(&mut self, met: u32) {
        self.ask(&DevicesRequest::Rejoin {
            id: 6,
            port: PORT,
            wifi: known(),
            met,
        });
    }

    /// What became of the wish with this number.
    pub fn outcome(&self, wish: u32) -> Option<Result<PublicKey, PairingProblem>> {
        self.told.iter().find_map(|event| match event {
            DevicesEvent::Paired { id, device } if *id == wish => Some(Ok(*device)),
            DevicesEvent::NotPaired { id, problem } if *id == wish => Some(Err(problem.clone())),
            _ => None,
        })
    }

    /// The last name and place of a device in the list.
    fn info(&self, key: PublicKey) -> Option<(String, Option<SocketAddr>)> {
        self.told.iter().rev().find_map(|event| match event {
            DevicesEvent::Device(info) if info.key == key => {
                Some((info.name.clone(), info.address))
            }
            _ => None,
        })
    }

    /// Nothing that leaves the cell has the password, except on its way to the device.
    pub fn assert_secret(&self) {
        let log = kernel(|kernel| kernel.log.join("\n"));
        for secret in [NAME, PASSWORD] {
            assert!(!log.contains(secret), "{log}");
        }
        let has_password = |data: &[u8]| {
            data.windows(PASSWORD.len())
                .any(|part| part == PASSWORD.as_bytes())
        };
        for event in &self.told {
            let data = postcard::to_allocvec(event).unwrap();
            assert!(!has_password(&data) && !format!("{event:?}").contains(PASSWORD));
        }
        assert!(!has_password(&self.saved));
        assert!(!self.kept.iter().any(|(data, _)| has_password(data)));
    }
}

#[test]
fn one_yes_gives_a_thermometer_its_wifi_and_its_name() {
    let mut machine = Machine::with_thermometer();
    let met = machine.met();
    assert!(!met.steers && !met.beside_input && met.known.is_none());
    assert_eq!(met.measures[0].what, "temperature");
    let place = |machine: &Machine, wanted: fn(&DevicesEvent) -> bool| {
        machine.told.iter().rposition(wanted).unwrap()
    };
    let plugged = place(&machine, |event| matches!(event, DevicesEvent::Plugged(_)));
    let told = place(&machine, |event| matches!(event, DevicesEvent::Met(_)));
    assert!(plugged < told);
    assert_eq!(machine.desk().asked, [], "nobody said yes");

    let id = machine.say_yes(known());
    machine.wait(8);
    let key = machine.desk().device.key();
    assert_eq!(machine.outcome(id), Some(Ok(key)));
    assert!(matches!(
        machine.desk().link(),
        DeviceLink::Connected { .. }
    ));
    let info = machine.info(key).unwrap();
    assert_eq!(info.0, "Thermometer");
    let asked = machine.desk().asked.clone();
    let [
        DeviceWifiRequest::Give { number, .. },
        DeviceWifiRequest::Works { number: works },
    ] = asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(number, works);
    assert!(!machine.saved.is_empty());
    machine.assert_secret();

    // It says once more what it is, and now EvolOS knows it.
    machine.wait(60);
    assert_eq!(machine.mets().len(), 2);
    assert_eq!(machine.met().known, Some(key));
    machine.chat = Some(machine.connect(Service::Devices));
    machine.pass(1);
    assert_eq!(machine.mets().len(), 3);
    assert_eq!(machine.met().known, Some(key));
    assert_eq!(
        machine.desk().asked.len(),
        2,
        "and it gets nothing by itself"
    );
}

#[test]
fn a_new_chat_hears_of_the_device_again() {
    let mut machine = Machine::with_thermometer();
    let met = machine.met();
    machine.told.clear();
    machine.chat = Some(machine.connect(Service::Devices));
    machine.pass(1);
    assert_eq!(machine.mets(), [met]);
    let is_plugged = |event: &DevicesEvent| matches!(event, DevicesEvent::Plugged(_));
    let is_met = |event: &DevicesEvent| matches!(event, DevicesEvent::Met(_));
    let plugged = machine.told.iter().position(is_plugged);
    assert!(plugged < machine.told.iter().position(is_met));
}

/// Otherwise a known device would look new after each start.
#[test]
fn nobody_talks_to_a_device_before_the_list_is_read() {
    let mut machine = Machine::without_list(&outputs(0));
    machine.chat = Some(machine.connect(Service::Devices));
    machine.put_up_desk(&[bus()]);
    machine.plug_in();
    machine.wait(20);
    assert_eq!(machine.mets(), []);
    let list = machine.list();
    machine.give_list(&list);
    machine.wait(10);
    assert_eq!(machine.mets().len(), 1);
    machine.assert_secret();
}

#[test]
fn a_known_device_joins_again_and_stays_as_it_is() {
    let mut machine = Machine::with_desk(&[bus()]);
    // The one in the list is at the cable.
    let desk = machine.desk.as_mut().unwrap();
    std::mem::swap(&mut desk.device, &mut machine.device);
    machine.plug_in();
    machine.wait(8);
    let key = machine.desk().device.key();
    let met = machine.met();
    assert_eq!(met.known, Some(key));
    assert!(met.steers);
    let before = machine.info(key);
    machine.told.clear();
    machine.rejoin(met.number);
    machine.wait(8);
    assert_eq!(machine.outcome(6), Some(Ok(key)));
    assert!(matches!(
        machine.desk().link(),
        DeviceLink::Connected { .. }
    ));
    assert_eq!(machine.info(key), None, "nothing in the list is new");
    assert_eq!(before, Some(("Hall".into(), Some(PLACE.parse().unwrap()))));
    machine.assert_secret();
}

#[test]
fn a_device_with_a_keyboard_cannot_say_yes_by_itself() {
    // It is there from the start.
    let mut machine = Machine::with_desk(&[bus()]);
    machine.plug_in();
    machine.usb(SerialEvent::BesideInput { port: PORT });
    machine.wait(8);
    assert!(machine.met().beside_input);
    let id = machine.say_yes(known());
    machine.wait(8);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::BesideInput)));
    assert_eq!(machine.desk().asked, []);
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    // What a person types is for this device alone.
    let access = Access {
        name: NAME.try_into().unwrap(),
        password: Password(PASSWORD.try_into().unwrap()),
    };
    machine.say_yes(PairWifi::Typed(access));
    machine.wait(8);
    assert!(matches!(machine.outcome(id), Some(Ok(_))));
    assert_eq!(machine.desk().asked, []);
    machine.assert_secret();

    // It comes right before the password.
    let mut machine = Machine::with_thermometer();
    machine.desk().has_keyboard = true;
    let old = machine.met().number;
    let id = machine.say_yes(known());
    machine.wait(8);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::BesideInput)));
    assert_eq!(machine.desk().link(), DeviceLink::Off);
    let met = machine.met();
    assert!(met.beside_input && met.number != old);
    let is_new = |event: &DevicesEvent| matches!(event, DevicesEvent::Met(met) if met.beside_input);
    let is_over = |event: &DevicesEvent| matches!(event, DevicesEvent::NotPaired { .. });
    let new = machine.told.iter().position(is_new);
    assert!(new < machine.told.iter().position(is_over));
    machine.assert_secret();
}

/// The driver tells so much that the cell does not read all of it at once.
#[test]
fn the_password_waits_until_the_driver_has_said_everything() {
    let mut machine = Machine::with_thermometer();
    // It is asked for nothing more before it gets the password.
    machine.desk().device.board.set_firmware("0.9.1");
    machine.desk().is_slow = true;
    let id = machine.say_yes(known());
    let asked = machine.desk().asked.clone();
    let [DeviceWifiRequest::Give { number, .. }] = asked[..] else {
        panic!("{asked:?}");
    };
    let desk = machine.desk();
    for _ in 0..ROUND + 3 {
        desk.usb.send(&SerialEvent::Written { port: PORT }).unwrap();
    }
    let beside = SerialEvent::BesideInput { port: PORT };
    desk.usb.send(&beside).unwrap();
    let keys = desk.keys.as_mut().unwrap();
    keys.send(&given(number, PASSWORD)).unwrap();
    machine.wait(5);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::BesideInput)));
    assert_eq!(machine.desk().link(), DeviceLink::Off);
}

#[test]
fn without_a_yes_to_the_keys_nobody_gets_a_password() {
    let mut machine = Machine::with_thermometer();
    machine.desk().lets = None;
    let number = machine.met().number;
    let id = machine.say_yes(known());
    machine.wait(3);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::NoPassword)));

    // The person opens the file and says the same again.
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    assert_eq!(machine.met().number, number);
    machine.desk().lets = Some(PASSWORD);
    let id = machine.say_yes(known());
    machine.wait(8);
    assert!(matches!(machine.outcome(id), Some(Ok(_))));
    let numbers: Vec<u32> = machine
        .desk()
        .asked
        .iter()
        .map(|one| match one {
            DeviceWifiRequest::Give { number, .. }
            | DeviceWifiRequest::Works { number }
            | DeviceWifiRequest::Fails { number } => *number,
        })
        .collect();
    assert!(numbers[0] != numbers[1] && numbers[1] == numbers[2]);
}

/// The other end can go at any time, and an answer without a question means nothing.
#[test]
fn the_keys_come_and_go_and_say_what_they_want() {
    let mut machine = Machine::with_thermometer();
    for number in 0..3 {
        let mut keys = machine.connect(Service::DeviceWifi);
        Link::<DeviceWifiEvent, DeviceWifiRequest>::send(&mut keys, &given(number, PASSWORD))
            .unwrap();
        machine.desk().keys = Some(keys);
        machine.pass(1);
        assert_eq!(machine.desk().asked, [], "nobody asked for it");
    }
    // It ends while it is asked.
    machine.desk().is_slow = true;
    let id = machine.say_yes(known());
    assert_eq!(machine.outcome(id), None);
    machine.desk().keys = None;
    machine.wait(1);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::NoPassword)));

    // A new one knows nothing of the question.
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    machine.desk().keys = Some(machine_keys(&mut machine));
    machine.say_yes(known());
    machine.desk().keys = Some(machine_keys(&mut machine));
    machine.wait(1);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::NoPassword)));

    // Nobody is there at all.
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    machine.desk().keys = None;
    machine.wait(1);
    machine.say_yes(known());
    machine.wait(3);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::NoPassword)));
    machine.assert_secret();
}

fn machine_keys(machine: &mut Machine) -> Link<DeviceWifiEvent, DeviceWifiRequest> {
    machine.connect(Service::DeviceWifi)
}

#[test]
fn a_wrong_password_can_be_tried_again_with_the_same_card() {
    let mut machine = Machine::with_thermometer();
    machine.desk().lets = Some("cow battery");
    let id = machine.say_yes(known());
    machine.wait(12);
    let problem = PairingProblem::Network(NetworkProblem::Password);
    assert_eq!(machine.outcome(id), Some(Err(problem)));
    let asked = machine.desk().asked.clone();
    let [
        DeviceWifiRequest::Give { number, .. },
        DeviceWifiRequest::Fails { number: fails },
    ] = asked[..]
    else {
        panic!("it does not work, so nothing is saved: {asked:?}");
    };
    assert_eq!(number, fails);
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    machine.desk().lets = Some(PASSWORD);
    machine.say_yes(known());
    machine.wait(12);
    assert!(matches!(machine.outcome(id), Some(Ok(_))));
}

#[test]
fn a_person_can_stop_and_an_answer_that_comes_later_does_nothing() {
    let mut machine = Machine::with_thermometer();
    machine.desk().is_slow = true;
    let id = machine.say_yes(known());
    let asked = machine.desk().asked.clone();
    let [DeviceWifiRequest::Give { number, .. }] = asked[..] else {
        panic!("{asked:?}");
    };
    machine.ask(&DevicesRequest::StopPairing);
    let keys = machine.desk().keys.as_mut().unwrap();
    keys.send(&given(number, PASSWORD)).unwrap();
    machine.wait(5);
    assert_eq!(machine.desk().link(), DeviceLink::Off);
    assert_eq!(machine.outcome(id), None);
    assert!(!machine.desk().is_open);
    machine.assert_secret();
}

#[test]
fn a_yes_after_the_device_changed_does_nothing() {
    let mut machine = Machine::with_thermometer();
    let number = machine.met().number;
    // Another number, and a device that is not in the list.
    for (at, met) in [(0, number + 1), (1, number)] {
        machine.told.clear();
        machine.rejoin(met);
        machine.wait(2);
        assert_eq!(machine.outcome(6), Some(Err(PairingProblem::Changed)));
        let first = &machine.told[0];
        assert!(matches!(first, DevicesEvent::Met(_)), "{at}: {first:?}");
    }
    // It is unplugged while it is paired.
    machine.desk().is_slow = true;
    let id = machine.say_yes(known());
    machine.usb(SerialEvent::Gone { port: PORT });
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::Unplugged)));
    let last = machine.told.last();
    assert_eq!(last, Some(&DevicesEvent::Unplugged(PORT)));
    machine.rejoin(number);
    assert_eq!(machine.desk().asked.len(), 1);

    // Another device answers at the port by now.
    machine.desk().is_slow = false;
    machine.plug_in();
    machine.wait(8);
    machine.desk().device = FakeDevice::new(&[bus()]);
    machine
        .told
        .retain(|event| matches!(event, DevicesEvent::Met(_)));
    let old = machine.met().number;
    machine.say_yes(known());
    machine.wait(1);
    assert_eq!(machine.outcome(id), Some(Err(PairingProblem::Changed)));
    assert_eq!(machine.desk().link(), DeviceLink::Off);
    assert_eq!(machine.desk().asked.len(), 1);
    machine.wait(12);
    assert_ne!(machine.met().number, old, "a new talk");
}

/// A talk ends for whoever needs the port, and begins again.
#[test]
fn the_page_of_the_devices_goes_before_a_talk() {
    let mut machine = Machine::with_desk(&[bus()]);
    machine.plug_in();
    machine.pass(1);
    assert!(machine.desk().is_open && machine.mets().is_empty());
    machine.ask(&DevicesRequest::Pair {
        id: 7,
        port: PORT,
        name: Some("Attic".into()),
        wifi: PairWifi::Keep,
        met: None,
    });
    machine.pass(2);
    // It is in no Wi-Fi, so this fails, and EvolOS asks what it is.
    assert_eq!(machine.outcome(7), Some(Err(PairingProblem::NoNetwork)));
    machine.wait(10);
    assert_eq!(machine.mets().len(), 1);

    machine.ask(&DevicesRequest::Look { port: PORT });
    machine.wait(10);
    let mets = machine.mets();
    assert_eq!(mets.len(), 2);
    assert_ne!(mets[0].number, mets[1].number);
}

/// A device with an output waits for a person, whatever the card was about.
#[test]
fn only_what_measures_is_accepted_with_the_same_yes() {
    let light = outputs(0);
    for (functions, is_accepted) in [(vec![bus()], true), ([light, vec![bus()]].concat(), false)] {
        let mut machine = Machine::with_desk(&functions);
        machine.plug_in();
        machine.wait(8);
        let id = machine.say_yes(known());
        machine.wait(8);
        assert!(matches!(machine.outcome(id), Some(Ok(_))));
        // From now on, it is the device in the network.
        let desk = machine.desk.as_mut().unwrap();
        std::mem::swap(&mut desk.device, &mut machine.device);
        let key = machine.device.key();
        machine.told.clear();
        machine.network = Some(machine.connect(Service::DeviceConnections));
        machine.pass(3);
        let changed = machine
            .told
            .iter()
            .any(|event| matches!(event, DevicesEvent::Changed { device, .. } if *device == key));
        assert_eq!(changed, !is_accepted);
        let count = machine.told.iter().rev().find_map(|event| match event {
            DevicesEvent::Device(info) if info.key == key => Some(info.functions),
            _ => None,
        });
        assert_eq!(count, Some(u8::from(is_accepted)));
        let all = Functions::from_slice(&functions).unwrap();
        assert_eq!(
            machine.device.over_cable(Request::Functions),
            Reply::Functions(all)
        );
    }
}
