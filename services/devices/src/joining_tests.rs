//! How a device at the cable gets a password from the file of keys, with the code of a
//! real one at the other end.

use std::{net::IpAddr, time::Duration};

use evolos_device::{
    Access, Addresses, Change, Link, NetworkProblem, Password, PublicKey, Reply, Request,
};
use evolos_fake_device::publisher;
use evolos_protocol::{
    DeviceWifiEvent, DeviceWifiRequest, PairWifi, PairingProblem, PairingStep, SerialEvent,
    WifiLogin,
};

use crate::{
    Agreed,
    device::leading::Lead,
    pairing::{Paired, Pairing, Progress, Wanted},
    pairing_tests::Cable,
};

const PORT: u32 = 3;
const NUMBER: u32 = 41;
const ME: PublicKey = PublicKey([9; 32]);
const GIVE: DeviceWifiRequest = DeviceWifiRequest::Give {
    number: NUMBER,
    name: String::new(),
};
const WORKS: DeviceWifiRequest = DeviceWifiRequest::Works { number: NUMBER };

/// One pairing, step by step.
struct Desk {
    cable: Cable,
    pairing: Pairing,
    now: Duration,
    /// What the cell `keys` was asked for.
    keys: Vec<DeviceWifiRequest>,
    steps: Vec<PairingStep>,
    result: Option<Result<Paired, PairingProblem>>,
    /// How often the radio of the device gets a turn, in seconds.
    radio: Option<u64>,
}

fn known() -> PairWifi {
    PairWifi::Known("Home".into())
}

fn typed(password: &str) -> PairWifi {
    PairWifi::Typed(access("Home", password))
}

fn access(name: &str, password: &str) -> Access {
    Access {
        name: name.try_into().unwrap(),
        password: Password(password.try_into().unwrap()),
    }
}

fn given(number: u32, password: &str) -> DeviceWifiEvent {
    let login = WifiLogin {
        name: "Home".into(),
        password: password.into(),
    };
    DeviceWifiEvent::Given { number, login }
}

fn new_cable(firmware: &'static str) -> Cable {
    let cable = Cable::new();
    cable.device.board.set_firmware(firmware);
    cable
}

impl Desk {
    fn new(cable: Cable, wifi: PairWifi, name: Option<&str>) -> Desk {
        let agreed = Agreed {
            key: Some(cable.device.key()),
            name: name.map(String::from),
            ..Agreed::default()
        };
        Desk::agreed(cable, wifi, agreed)
    }

    fn agreed(cable: Cable, wifi: PairWifi, agreed: Agreed) -> Desk {
        let now = Duration::from_secs(50);
        let wanted = Wanted {
            id: 1,
            port: PORT,
            name: agreed.name.clone(),
            wifi,
            met: Some(1),
            is_rejoin: agreed.name.is_none(),
        };
        let (lead, publisher) = (Lead::alone(ME), publisher(3));
        let (pairing, open) = Pairing::new(wanted, agreed, lead, publisher, NUMBER, now);
        let mut desk = Desk {
            cable,
            pairing,
            now,
            keys: Vec::new(),
            steps: Vec::new(),
            result: None,
            radio: Some(1),
        };
        let progress = Progress {
            driver: vec![open],
            ..Progress::default()
        };
        desk.take(progress);
        desk
    }

    fn take(&mut self, progress: Progress) {
        self.keys.extend(progress.keys);
        self.steps.extend(progress.step);
        if let Some(result) = progress.result {
            assert!(self.result.replace(result).is_none(), "one result");
        }
        for request in progress.driver {
            for event in self.cable.take(&request) {
                let progress = self.pairing.event(event, self.now);
                self.take(progress);
            }
        }
    }

    fn event(&mut self, event: SerialEvent) {
        let progress = self.pairing.event(event, self.now);
        self.take(progress);
    }

    fn keys(&mut self, event: DeviceWifiEvent) {
        let progress = self.pairing.keys(event, self.now);
        self.take(progress);
    }

    /// Time passes, and the driver has nothing to say.
    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.now += Duration::from_secs(1);
            let turn = self
                .radio
                .filter(|every| self.now.as_secs().is_multiple_of(*every));
            if turn.is_some() {
                self.cable.use_radio();
            }
            // The cell comes again at once as long as there is something to do.
            for _ in 0..3 {
                let progress = self.pairing.time(self.now, true);
                self.take(progress);
            }
        }
    }

    /// The first question to the cell `keys`.
    fn is_asking(&self) -> bool {
        self.keys == [with_name(GIVE)]
    }

    fn problem(&self) -> Option<PairingProblem> {
        self.result.clone()?.err()
    }
}

fn with_name(request: DeviceWifiRequest) -> DeviceWifiRequest {
    match request {
        DeviceWifiRequest::Give { number, .. } => DeviceWifiRequest::Give {
            number,
            name: "Home".into(),
        },
        other => other,
    }
}

#[test]
fn a_device_gets_the_password_from_the_file_of_keys() {
    for firmware in ["0.7.0", "0.9.1"] {
        let mut desk = Desk::new(new_cable(firmware), known(), Some("Thermometer"));
        assert!(desk.is_asking(), "{firmware}");
        assert_eq!(desk.cable.joins(), 0);
        desk.pass(20);
        assert_eq!(desk.keys.len(), 1, "it asks once, however long that takes");

        desk.keys(given(NUMBER, "a long password"));
        assert!(desk.pairing.has_password());
        desk.pass(1);
        assert_eq!(desk.cable.joins(), 1);
        assert!(!desk.pairing.has_password(), "it is sent, so it is gone");
        desk.pass(10);
        let paired = desk.result.clone().unwrap().unwrap();
        assert_eq!(paired.key, desk.cable.device.key());
        assert_eq!(desk.keys, [with_name(GIVE), WORKS]);
        assert_eq!(
            desk.steps,
            [
                PairingStep::Asking,
                PairingStep::Joining,
                PairingStep::Exchanging
            ]
        );
    }
}

#[test]
fn without_the_password_the_device_gets_nothing() {
    let refusals: [fn(&mut Desk); 5] = [
        |desk| desk.keys(DeviceWifiEvent::NotGiven { number: NUMBER }),
        |desk| {
            let progress = desk.pairing.keys_lost();
            desk.take(progress);
        },
        // Nobody answers.
        |desk| desk.pass(46),
        // No device takes it.
        |desk| desk.keys(given(NUMBER, "short")),
        // It is for another network.
        |desk| {
            let login = WifiLogin {
                name: "Garage".into(),
                password: "a long password".into(),
            };
            let number = NUMBER;
            desk.keys(DeviceWifiEvent::Given { number, login });
        },
    ];
    for (at, refuse) in refusals.into_iter().enumerate() {
        let mut desk = Desk::new(new_cable("0.9.1"), known(), Some("Thermometer"));
        assert!(desk.is_asking());
        refuse(&mut desk);
        assert_eq!(desk.problem(), Some(PairingProblem::NoPassword), "{at}");
        assert_eq!(desk.cable.joins(), 0);
        assert!(!desk.pairing.has_password());
    }
}

/// The cell `keys` hears of a wrong password, and of nothing else that fails.
#[test]
fn only_a_wrong_password_is_told_to_the_keys() {
    let fails = DeviceWifiRequest::Fails { number: NUMBER };
    for (problem, wifi, expected) in [
        (NetworkProblem::Password, known(), Some(fails)),
        (NetworkProblem::NotFound, known(), None),
        (NetworkProblem::Password, typed("a long password"), None),
    ] {
        let is_known = matches!(wifi, PairWifi::Known(_));
        let mut desk = Desk::new(new_cable("0.9.1"), wifi, Some("Thermometer"));
        desk.radio = None;
        if is_known {
            desk.keys(given(NUMBER, "a long password"));
        }
        desk.pass(1);
        assert_eq!(desk.cable.joins(), 1);
        // The device tries more than once before it gives up.
        for _ in 0..10 {
            if desk.result.is_none() {
                desk.cable
                    .device
                    .node
                    .network_failed(desk.cable.device.node.network().0, problem);
                desk.pass(10);
            }
        }
        let failed = Some(PairingProblem::Network(problem));
        assert_eq!(desk.problem(), failed);
        let told = desk.keys.iter().skip(usize::from(is_known)).cloned();
        assert_eq!(told.collect::<Vec<_>>(), Vec::from_iter(expected));
    }
}

#[test]
fn an_answer_to_another_question_means_nothing() {
    let mut desk = Desk::new(new_cable("0.9.1"), known(), Some("Thermometer"));
    desk.keys(given(NUMBER - 1, "somebody else"));
    desk.keys(DeviceWifiEvent::NotGiven { number: NUMBER + 1 });
    desk.pass(3);
    assert_eq!((desk.cable.joins(), desk.result.clone()), (0, None));
    desk.keys(given(NUMBER, "a long password"));
    // The same once more is no answer any more.
    desk.keys(given(NUMBER, "somebody else"));
    desk.pass(10);
    assert!(matches!(desk.result, Some(Ok(_))));

    // Nobody asked for the password of a device that stays where it is.
    let mut desk = Desk::new(new_cable("0.9.1"), typed("a long password"), None);
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(10);
    assert!(matches!(desk.result, Some(Ok(_))));
    assert_eq!(desk.keys, [], "and the word of the device saves nothing");
}

#[test]
fn a_keyboard_beside_the_device_gets_no_password() {
    let beside = SerialEvent::BesideInput { port: PORT };
    // While `keys` is asked.
    let mut desk = Desk::new(new_cable("0.9.1"), known(), Some("Thermometer"));
    assert!(desk.is_asking());
    desk.event(beside.clone());
    assert_eq!(desk.problem(), Some(PairingProblem::BesideInput));

    // The password is here, and the driver has not said everything yet.
    for firmware in ["0.7.0", "0.9.1"] {
        let mut desk = Desk::new(new_cable(firmware), known(), Some("Thermometer"));
        desk.keys(given(NUMBER, "a long password"));
        desk.now += Duration::from_secs(1);
        let progress = desk.pairing.time(desk.now, false);
        desk.take(progress);
        assert_eq!(desk.cable.joins(), 0);
        assert!(desk.pairing.has_password());
        desk.event(beside.clone());
        assert_eq!(desk.problem(), Some(PairingProblem::BesideInput));
        assert!(!desk.pairing.has_password());
        desk.pass(5);
        assert_eq!(desk.cable.joins(), 0);
    }

    // It has the password already.
    let mut desk = Desk::new(new_cable("0.9.1"), known(), Some("Thermometer"));
    desk.radio = None;
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(1);
    assert_eq!(desk.cable.joins(), 1);
    desk.event(beside.clone());
    assert_eq!(desk.result, None);

    // What a person types there is for this device alone.
    let mut desk = Desk::new(new_cable("0.7.0"), typed("a long password"), None);
    desk.event(beside);
    desk.pass(10);
    assert!(matches!(desk.result, Some(Ok(_))));
}

#[test]
fn a_known_device_only_gets_its_wifi() {
    let mut cable = new_cable("0.9.1");
    cable
        .device
        .over_cable(Request::Rename("Attic".try_into().unwrap()));
    let key = cable.device.key();
    let mut desk = Desk::new(cable, known(), None);
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(10);
    assert_eq!(desk.result.clone().unwrap().unwrap().key, key);
    assert_eq!(desk.keys, [with_name(GIVE), WORKS]);
    let changes = desk.cable.asked.iter().filter(|request| {
        !matches!(
            request,
            Request::About | Request::Owners | Request::Network | Request::Join(_)
        )
    });
    assert_eq!(changes.count(), 0, "{:?}", desk.cable.asked.len());
    assert_eq!(desk.cable.device.node.rights(&ME), None);
    assert_eq!(
        desk.steps,
        [PairingStep::Asking, PairingStep::Joining],
        "no keys are exchanged"
    );
}

#[test]
fn another_device_than_the_one_on_the_card_gets_nothing() {
    for name in [None, Some("Thermometer")] {
        let agreed = Agreed {
            key: Some(PublicKey([1; 32])),
            name: name.map(String::from),
            ..Agreed::default()
        };
        let mut desk = Desk::agreed(new_cable("0.9.1"), known(), agreed);
        desk.pass(5);
        assert_eq!(desk.problem(), Some(PairingProblem::Changed));
        assert_eq!((desk.keys.len(), desk.cable.joins()), (0, 0));
    }
}

/// Before 0.9.1, it could take its old connection for the new one.
#[test]
fn an_older_firmware_leaves_no_wifi_that_works() {
    let connected = |firmware, name| {
        let mut cable = new_cable(firmware);
        let access = access(name, "a long password");
        cable.device.over_cable(Request::Join(access));
        cable.use_radio();
        cable
    };
    for firmware in ["0.7.0", "0.9.0", "mine"] {
        for wifi in [known(), typed("a long password")] {
            let mut desk = Desk::new(connected(firmware, "Garage"), wifi, None);
            desk.pass(3);
            assert_eq!(desk.problem(), Some(PairingProblem::OldFirmware));
            assert_eq!((desk.keys.len(), desk.cable.joins()), (0, 0));
        }
        // It is there already.
        let mut desk = Desk::new(connected(firmware, "Home"), known(), None);
        desk.pass(3);
        assert!(matches!(desk.result, Some(Ok(_))), "{firmware}");
        assert_eq!((desk.keys.len(), desk.cable.joins()), (0, 0));
    }
    let mut desk = Desk::new(connected("0.9.1", "Garage"), known(), None);
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(10);
    assert!(matches!(desk.result, Some(Ok(_))));

    // It came back into its old one while `keys` was asked.
    let mut desk = Desk::new(new_cable("0.9.0"), known(), None);
    assert!(desk.is_asking());
    let garage = access("Garage", "a long password");
    desk.cable.device.over_cable(Request::Join(garage));
    desk.cable.use_radio();
    desk.radio = None;
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(3);
    assert_eq!(desk.problem(), Some(PairingProblem::OldFirmware));
    assert_eq!(desk.cable.joins(), 0);
    assert!(!desk.pairing.has_password());
}

#[test]
fn a_device_has_time_to_try_another_wifi_and_only_for_that() {
    let mut desk = Desk::new(new_cable("0.9.1"), known(), None);
    desk.radio = Some(63);
    desk.keys(given(NUMBER, "something else"));
    desk.pass(100);
    assert_eq!(desk.result, None, "it is still trying");
    desk.pass(99);
    let problem = PairingProblem::Network(NetworkProblem::Password);
    assert_eq!(desk.problem(), Some(problem));
    let fails = DeviceWifiRequest::Fails { number: NUMBER };
    assert_eq!(desk.keys, [with_name(GIVE), fails], "nothing is saved");

    // It never says anything new.
    let mut desk = Desk::new(new_cable("0.9.1"), typed("a long password"), None);
    desk.radio = None;
    desk.pass(198);
    assert_eq!(desk.result, None);
    desk.pass(5);
    assert_eq!(desk.problem(), Some(PairingProblem::NoNetwork));

    // The one that it has gets no more time than before.
    let mut cable = new_cable("0.9.1");
    let old = access("Home", "a long password");
    cable.device.over_cable(Request::Join(old));
    cable.use_radio();
    cable.device.start();
    let mut desk = Desk::new(cable, PairWifi::Keep, None);
    desk.radio = None;
    desk.pass(47);
    assert_eq!(desk.problem(), Some(PairingProblem::NoNetwork));
}

/// The password is gone after it was sent once, so nothing sends it again.
#[test]
fn a_lost_answer_does_not_send_the_password_again() {
    let mut cable = new_cable("0.9.1");
    cable.is_unanswered = |request| matches!(request, Request::Join(_));
    let mut desk = Desk::new(cable, known(), None);
    desk.radio = Some(5);
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(20);
    assert!(matches!(desk.result, Some(Ok(_))));
    assert_eq!(desk.cable.joins(), 1);

    let mut cable = new_cable("0.9.1");
    cable.is_dropped = |request| matches!(request, Request::Join(_));
    let mut desk = Desk::new(cable, known(), None);
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(20);
    assert_eq!(desk.problem(), Some(PairingProblem::Silent));
    assert_eq!(desk.cable.joins(), 1);
}

#[test]
fn a_device_that_starts_again_has_not_joined() {
    let mut desk = Desk::new(new_cable("0.9.1"), known(), None);
    desk.radio = None;
    desk.keys(given(NUMBER, "a long password"));
    desk.pass(2);
    assert_eq!(desk.cable.joins(), 1);
    desk.cable.device.start();
    let Reply::Network(status) = desk.cable.device.over_cable(Request::Network) else {
        panic!("no answer");
    };
    assert_eq!((status.link, status.change), (Link::Off, Change::None));
    desk.pass(3);
    assert_eq!(desk.problem(), Some(PairingProblem::NoNetwork));
    assert_eq!(desk.keys, [with_name(GIVE)]);

    // Back in the old one.
    let mut cable = new_cable("0.9.1");
    let garage = access("Garage", "a long password");
    cable.device.over_cable(Request::Join(garage));
    cable.use_radio();
    let mut desk = Desk::new(cable, known(), None);
    desk.radio = None;
    desk.keys(given(NUMBER, "something else"));
    desk.pass(2);
    desk.cable.device.start();
    let own: [IpAddr; 1] = ["fe80::1".parse().unwrap()];
    let own = Addresses::from_slice(&own).unwrap();
    desk.cable
        .device
        .node
        .network_connected(desk.cable.device.node.network().0, &own, -50);
    desk.pass(3);
    assert_eq!(desk.problem(), Some(PairingProblem::NoNetwork));
    assert_eq!(desk.keys, [with_name(GIVE)]);
}

#[test]
fn whoever_stops_leaves_no_password_behind() {
    let mut busy = new_cable("0.7.0");
    // It says nothing yet, so a typed password waits.
    busy.is_unanswered = |_| true;
    for (cable, wifi) in [
        (new_cable("0.7.0"), known()),
        (busy, typed("a long password")),
    ] {
        let mut desk = Desk::new(cable, wifi, Some("Thermometer"));
        desk.keys(given(NUMBER, "a long password"));
        assert!(desk.pairing.has_password());
        desk.pairing.stop();
        assert!(!desk.pairing.has_password());
        desk.pass(5);
        assert_eq!((desk.cable.joins(), desk.result), (0, None));
    }
    // The cable is pulled out.
    let mut desk = Desk::new(new_cable("0.9.1"), known(), Some("Thermometer"));
    desk.keys(given(NUMBER, "a long password"));
    desk.event(SerialEvent::Gone { port: PORT });
    assert_eq!(desk.problem(), Some(PairingProblem::Unplugged));
    assert!(!desk.pairing.has_password());
}
