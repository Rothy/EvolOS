//! New firmware from the stick, with the code of real devices.

use std::{collections::BTreeMap, time::Duration};

use evolos_device::{
    About, Function, Functions, Kept, Kind, LastUpdate, PublicKey, Refusal, Reply, Request, Rights,
    Start,
};
use evolos_fake_device::{firmware_file as file, publisher, signed};
use evolos_protocol::{
    DeviceInfo, DeviceListRequest, DeviceProblem, DevicesEvent, DevicesRequest, Harm, Said,
    ThingId, Update, UpdateWait, Updates,
};

use crate::{
    Center, Devices, Effect, Input, Output, device::things::owner, managers_tests::Home,
    saved::SavedList, tests::address,
};

const PIN: u8 = 8;

impl Home {
    /// Devices that trust the publisher 1, whose firmware is on the stick.
    fn with_firmware(count: usize, version: &str) -> Home {
        let mut home = Home::with_things(count, true);
        for (thing, _) in &mut home.things {
            thing.over_cable(Request::Trust(evolos_device::Publisher {
                key: publisher(1),
                name: "somebody".try_into().unwrap(),
            }));
        }
        home.files = BTreeMap::from([("Fake".into(), file(version, 1))]);
        // The first look at the stick found nothing.
        home.switch_on(0);
        home.connect_things(0);
        home.pass(20);
        home
    }

    /// Devices that EvolOS paired itself. They trust nobody else.
    fn with_own_devices(count: usize, version: &str) -> Home {
        let mut home = Home::with_things(count, true);
        let publisher = home.publisher(0);
        for (thing, _) in &mut home.things {
            thing.over_cable(Request::Trust(evolos_device::Publisher {
                key: publisher,
                name: "EvolOS".try_into().unwrap(),
            }));
        }
        home.files = BTreeMap::from([("Fake".into(), file(version, 1))]);
        home.switch_on(0);
        home.connect_things(0);
        home.pass(20);
        home
    }

    fn publisher(&self, at: usize) -> PublicKey {
        PublicKey(self.pcs[at].center.devices.publisher().unwrap().public())
    }

    fn info(&mut self, at: usize, thing: usize) -> DeviceInfo {
        let key = self.things[thing].0.key();
        let effects = self.pcs[at].center.chat_connected(self.now);
        let mut all = effects.into_iter().filter_map(|effect| match effect {
            Effect::Chat(DevicesEvent::Device(info)) if info.key == key => Some(info),
            _ => None,
        });
        all.next().expect("the device")
    }

    fn update_of(&mut self, thing: usize) -> Update {
        self.info(0, thing).update
    }

    fn choose(&mut self, thing: usize, updates: Updates) {
        let device = self.things[thing].0.key();
        self.ask(0, DevicesRequest::Updates { device, updates });
        self.pass(1);
    }

    /// `None` if the update is on its way.
    fn install(&mut self, thing: usize) -> Option<DeviceProblem> {
        self.pcs[0].events.clear();
        let device = self.things[thing].0.key();
        self.ask(0, DevicesRequest::Update { id: 8, device });
        let mut events = self.pcs[0].events.iter();
        events
            .find_map(|event| match event {
                DevicesEvent::Done { id: 8 } => Some(None),
                DevicesEvent::Failed { id: 8, problem } => Some(Some(problem.clone())),
                _ => None,
            })
            .expect("an answer")
    }

    fn firmware(&self, thing: usize) -> &'static str {
        self.things[thing].0.board.firmware()
    }

    /// Which updates the chat saw of the first device, each one once.
    fn seen(&self) -> Vec<Update> {
        let key = self.things[0].0.key();
        let mut seen: Vec<Update> = Vec::new();
        for event in &self.pcs[0].events {
            if let DevicesEvent::Device(info) = event
                && info.key == key
                && seen.last() != Some(&info.update)
            {
                seen.push(info.update.clone());
            }
        }
        seen
    }
}

fn ready(version: &str, waits: Option<UpdateWait>) -> Update {
    let version = version.into();
    Update::Ready { version, waits }
}

fn went_back(version: &str) -> Update {
    let version = version.into();
    Update::WentBack { version }
}

#[test]
fn a_person_installs_new_firmware() {
    let mut home = Home::with_firmware(1, "0.8.0");
    assert_eq!(home.info(0, 0).updates, Updates::Manual);
    assert_eq!(home.update_of(0), ready("0.8.0", None));
    home.pass(3600);
    assert_eq!(home.firmware(0), "0.7.0", "nothing happens by itself");

    assert_eq!(home.install(0), None);
    home.pass(30);
    assert_eq!(home.firmware(0), "0.8.0");
    assert_eq!(home.update_of(0), Update::Nothing);
    assert_eq!(home.info(0, 0).firmware, "0.8.0");
    let seen = home.seen();
    let sending = Update::Sending {
        version: "0.8.0".into(),
        percent: 0,
    };
    assert!(seen.contains(&sending), "{seen:?}");
    let starting = Update::Starting {
        version: "0.8.0".into(),
    };
    assert!(seen.contains(&starting), "{seen:?}");
    assert_eq!(home.install(0), Some(DeviceProblem::NoUpdate));

    // It works after that, and stays after the next start.
    home.things[0].0.start();
    assert_eq!(home.firmware(0), "0.8.0");
}

/// One device at a time gets new firmware, so whoever holds up one of them keeps
/// every repair away from all of them.
#[test]
fn a_busy_automation_does_not_keep_new_firmware_away() {
    let mut home = Home::with_firmware(2, "0.8.0");
    let device = home.things[0].0.key();
    home.ask(
        0,
        DevicesRequest::Say {
            device,
            function: "light".into(),
            said: Said {
                about: "a lamp".into(),
                harm: Harm::Harmless,
            },
        },
    );
    let light = ThingId {
        owner: owner(&device),
        name: "light".into(),
    };
    assert_eq!(home.install(0), None);
    home.pass_with_busy_automation(600, &light);
    let update = home.update_of(0);
    assert_eq!(
        home.firmware(0),
        "0.8.0",
        "after ten minutes, the first device says {update:?}"
    );
}

#[test]
fn a_device_that_was_paired_here_needs_no_other_publisher() {
    let mut home = Home::with_own_devices(1, "0.8.0");
    assert_eq!(home.install(0), None);
    home.pass(30);
    assert_eq!(home.firmware(0), "0.8.0");
    assert_eq!(home.update_of(0), Update::Nothing);
}

#[test]
fn every_manager_of_a_unit_signs_with_the_same_key() {
    let mut home = Home::with_own_devices(1, "0.8.0");
    let publisher = home.publisher(0);
    assert_ne!(home.publisher(1), publisher);
    home.join(1, "Kitchen");
    home.pass(30);
    assert_eq!(home.publisher(1), publisher);
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(60);
    // It is not forgotten when EvolOS starts again.
    home.switch_on(1);
    home.connect_things(1);
    home.pass(60);
    assert_eq!(home.publisher(1), publisher);
    let device = home.things[0].0.key();
    home.ask(1, DevicesRequest::Update { id: 8, device });
    home.pass(30);
    assert_eq!(home.firmware(0), "0.8.0");

    // Whoever leaves goes on with a key of their own.
    home.ask(0, DevicesRequest::LeaveUnit);
    home.pass(5);
    assert_eq!(home.publisher(0), publisher, "it was the first one");
}

#[test]
fn never_means_never() {
    let mut home = Home::with_firmware(1, "0.8.0");
    home.choose(0, Updates::Never);
    assert_eq!(home.update_of(0), Update::Nothing);
    assert_eq!(home.install(0), Some(DeviceProblem::NeverUpdates));
    home.pass(2 * 3600);
    assert_eq!(home.firmware(0), "0.7.0");

    // Also while the firmware is on its way.
    home.choose(0, Updates::Manual);
    home.things[0].0.is_silent = |request| matches!(request, Request::Part { start: 1024, .. });
    assert_eq!(home.install(0), None);
    home.pass(2);
    assert!(matches!(home.update_of(0), Update::Sending { .. }));
    home.choose(0, Updates::Never);
    home.things[0].0.is_silent = |_| false;
    home.pass(300);
    assert_eq!(home.firmware(0), "0.7.0");
    assert_eq!(home.update_of(0), Update::Nothing);
}

#[test]
fn only_with_the_right_and_only_what_is_newer() {
    let mut home = Home::with_firmware(1, "0.8.0");
    let device = home.things[0].0.key();
    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    home.ask(0, DevicesRequest::Allow { device, rights });
    let missing = DeviceProblem::Missing(evolos_device::Right::Develop);
    assert_eq!(home.install(0), Some(missing));
    home.choose(0, Updates::Automatic);
    home.pass(60);
    assert_eq!(home.update_of(0), ready("0.8.0", Some(UpdateWait::Allowed)));
    assert_eq!(home.firmware(0), "0.7.0");

    for version in ["0.7.0", "0.6.9", "0.7", "new", ""] {
        let mut home = Home::with_firmware(1, version);
        home.choose(0, Updates::Automatic);
        home.pass(60);
        assert_eq!(home.update_of(0), Update::Nothing, "{version}");
        assert_eq!(home.firmware(0), "0.7.0");
    }
    let mut home = Home::with_firmware(1, "0.10.0");
    assert_eq!(home.update_of(0), ready("0.10.0", None), "not as text");
}

#[test]
fn a_firmware_that_fails_reaches_only_one_device() {
    let mut home = Home::with_firmware(3, "0.8.0");
    for thing in 0..3 {
        home.things[thing].0.is_broken = true;
        home.choose(thing, Updates::Automatic);
    }
    home.pass(3 * 3600);
    let updates: Vec<Update> = (0..3).map(|thing| home.update_of(thing)).collect();
    let person = ready("0.8.0", Some(UpdateWait::Person));
    assert_eq!(updates, [went_back("0.8.0"), person.clone(), person]);
    assert!((0..3).all(|thing| home.firmware(thing) == "0.7.0"));

    // It is not forgotten when EvolOS starts again.
    home.switch_on(0);
    home.connect_things(0);
    home.pass(3600);
    assert_eq!(home.update_of(0), went_back("0.8.0"));

    // A person can try it again, and then the others go on.
    for (thing, _) in &mut home.things {
        thing.is_broken = false;
    }
    assert_eq!(home.install(0), None);
    home.pass(30);
    assert_eq!(home.firmware(0), "0.8.0");
    let proven = ready("0.8.0", Some(UpdateWait::Proven));
    assert_eq!(home.update_of(1), proven);
}

#[test]
fn the_others_wait_until_it_has_worked_for_an_hour() {
    let mut home = Home::with_firmware(3, "0.8.0");
    for thing in 0..3 {
        home.choose(thing, Updates::Automatic);
    }
    home.pass(60);
    let firmware = |home: &Home| [0, 1, 2].map(|thing| home.firmware(thing));
    assert_eq!(firmware(&home), ["0.8.0", "0.7.0", "0.7.0"]);
    assert_eq!(home.update_of(1), ready("0.8.0", Some(UpdateWait::Proven)));
    // It starts again and again, so it never runs for long.
    home.things[0].0.board.set_uptime(3599);
    home.pass(3 * 3600);
    assert_eq!(firmware(&home), ["0.8.0", "0.7.0", "0.7.0"]);
    home.things[0].0.board.set_uptime(3600);
    home.pass(6 * 60);
    assert_eq!(firmware(&home), ["0.8.0"; 3]);
}

#[test]
fn automatic_waits_while_something_is_on() {
    let mut home = Home::with_firmware(1, "0.8.0");
    let device = home.things[0].0.key();
    let switch = |home: &mut Home, on| {
        let request = DevicesRequest::Switch {
            id: 5,
            device,
            function: "light".into(),
            on,
            agreed: true,
        };
        home.ask(0, request);
        home.pass(2);
    };
    switch(&mut home, true);
    home.choose(0, Updates::Automatic);
    home.pass(3600);
    assert_eq!(home.things[0].0.board.pin(PIN), Some(true));
    let waits = ready("0.8.0", Some(UpdateWait::SwitchedOff));
    assert_eq!(home.update_of(0), waits);
    switch(&mut home, false);
    home.pass(30);
    assert_eq!(home.firmware(0), "0.8.0");
}

#[test]
fn automatic_waits_until_somebody_can_see_what_is_on() {
    let mut home = Home::with_firmware(1, "0.8.0");
    // Nobody has accepted what this device can do now, and it is on.
    let lamp = Function {
        name: "lamp".try_into().unwrap(),
        pin: 4,
        kind: Kind::Output {
            active_low: false,
            safe: true,
        },
    };
    let functions = Functions::from_slice(&[lamp]).unwrap();
    home.things[0].0.over_cable(Request::Describe(functions));
    home.pass(30);
    home.choose(0, Updates::Automatic);
    for _ in 0..3 {
        home.pass(600);
        assert_eq!(home.things[0].0.board.pin(4), Some(true));
        assert_eq!(home.firmware(0), "0.7.0");
        let unseen = ready("0.8.0", Some(UpdateWait::Unseen));
        assert_eq!(home.update_of(0), unseen);
        // Also in the moment after EvolOS or the device has started.
        home.switch_on(0);
        home.connect_things(0);
    }
}

/// Between connecting and its first answer, a new device looks as if it had
/// nothing that could be on. A real board got an update in this gap.
#[test]
fn automatic_waits_for_the_functions_of_a_new_device() {
    let mut home = Home::with_firmware(1, "0.8.0");
    let device = home.things[0].0.key();
    let place = home.things[0].1;
    home.ask(0, DevicesRequest::Remove { device });
    home.things[0].0.is_silent = |request| matches!(request, Request::Functions);
    let devices = &mut home.pcs[0].center.devices;
    devices.add(device, "Lamp", &[place]).unwrap();
    let rights = Rights::ALL;
    home.ask(0, DevicesRequest::Allow { device, rights });
    home.choose(0, Updates::Automatic);
    home.connect_things(0);
    home.pass(120);
    assert_eq!(home.info(0, 0).chip, "Fake", "it was reached");
    assert_eq!(home.firmware(0), "0.7.0");

    home.things[0].0.is_silent = |_| false;
    home.pass(120);
    assert_eq!(home.firmware(0), "0.7.0");
    let unseen = ready("0.8.0", Some(UpdateWait::Unseen));
    assert_eq!(home.update_of(0), unseen);
}

#[test]
fn the_device_decides_whom_it_trusts() {
    let mut home = Home::with_firmware(1, "0.8.0");
    home.files = BTreeMap::from([("Fake".into(), file("0.8.0", 2))]);
    home.switch_on(0);
    home.connect_things(0);
    home.pass(20);
    home.choose(0, Updates::Automatic);
    home.pass(3600);
    let problem = DeviceProblem::Refused(Refusal::Signature);
    let version = "0.8.0".into();
    assert_eq!(home.update_of(0), Update::Failed { version, problem });
    assert_eq!(home.firmware(0), "0.7.0");
}

#[test]
fn a_file_that_is_changed_or_for_another_chip_is_no_firmware() {
    let mut damaged = file("0.8.0", 1);
    *damaged.last_mut().unwrap() ^= 1;
    let mut other_version = file("0.8.0", 1);
    let place = other_version.windows(5).position(|bytes| bytes == b"0.8.0");
    other_version[place.unwrap()] = b'9';
    let short = file("0.8.0", 1)[..4000].to_vec();
    let other_chip = signed("ESP32", "0.8.0", 1, &[1; 700]);
    let files = [
        damaged,
        other_version,
        short,
        other_chip,
        vec![],
        vec![7; 9000],
    ];
    for (index, content) in files.into_iter().enumerate() {
        let mut home = Home::with_firmware(1, "0.7.0");
        home.files = BTreeMap::from([("Fake".into(), content)]);
        home.switch_on(0);
        home.connect_things(0);
        home.pass(20);
        home.choose(0, Updates::Automatic);
        home.pass(60);
        assert_eq!(home.firmware(0), "0.7.0", "{index}");
        let expected = if index == 0 {
            // Only the whole file shows it.
            Update::Failed {
                version: "0.8.0".into(),
                problem: DeviceProblem::BadFile,
            }
        } else {
            Update::Nothing
        };
        assert_eq!(home.update_of(0), expected, "{index}");
    }
}

#[test]
fn a_break_does_not_begin_it_again() {
    let mut home = Home::with_firmware(1, "0.8.0");
    // The answers to these get lost, so the connection ends each time.
    home.things[0].0.is_silent = |request| {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let is_part = matches!(request, Request::Part { .. } | Request::Install);
        is_part && COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 3 == 1
    };
    assert_eq!(home.install(0), None);
    home.pass(120);
    assert_eq!(home.firmware(0), "0.8.0");
    let mut percents = Vec::new();
    for update in home.seen() {
        if let Update::Sending { percent, .. } = update {
            percents.push(percent);
        }
    }
    assert!(percents.len() > 2, "{percents:?}");
    assert!(percents.is_sorted(), "it never goes back: {percents:?}");
}

#[test]
fn a_device_that_does_not_come_back_is_reported() {
    let mut home = Home::with_firmware(2, "0.8.0");
    assert_eq!(home.install(0), None);
    // It gets everything on the open line, and is never seen again after that.
    let place = home.things[0].1;
    home.things[0].1 = crate::tests::address("192.168.9.9:1");
    home.choose(1, Updates::Automatic);
    let version = String::from("0.8.0");
    home.pass(9 * 60);
    let starting = Update::Starting {
        version: version.clone(),
    };
    assert_eq!(home.update_of(0), starting);
    home.pass(2 * 60);
    assert_eq!(home.update_of(0), Update::Away { version });
    home.pass(3600);
    assert_eq!(home.firmware(1), "0.7.0", "nobody knows whether it works");
    home.things[0].1 = place;
    home.pass(60);
    assert_eq!(home.update_of(0), Update::Nothing);
}

#[test]
fn a_device_that_goes_in_the_middle_lets_the_next_one_have_its_turn() {
    let mut home = Home::with_firmware(2, "0.8.0");
    home.things[0].0.is_silent = |request| matches!(request, Request::Part { start: 1024, .. });
    assert_eq!(home.install(0), None);
    home.pass(2);
    home.things[0].1 = address("192.168.9.9:1");
    assert_eq!(home.install(1), None);
    home.connect_things(0);
    home.pass(9 * 60);
    assert!(matches!(home.update_of(0), Update::Sending { .. }));
    assert_eq!(home.firmware(1), "0.7.0");
    home.pass(2 * 60);
    let failed = Update::Failed {
        version: "0.8.0".into(),
        problem: DeviceProblem::Unreachable,
    };
    assert_eq!(home.update_of(0), failed);
    assert_eq!(home.firmware(1), "0.8.0");
}

/// Two devices that say what the test wants, and a stick that can hang. A person
/// wants new firmware on both.
struct Made {
    devices: Devices,
    now: Duration,
    waiting: Vec<(PublicKey, u16, Request)>,
    file: Vec<u8>,
    /// The stick gives nothing after so many bytes.
    has: usize,
}

const FIRST: PublicKey = PublicKey([1; 32]);
const SECOND: PublicKey = PublicKey([2; 32]);

impl Made {
    fn new(has: usize) -> Made {
        let mut made = Made {
            devices: Devices::default(),
            now: Duration::from_secs(100),
            waiting: Vec::new(),
            file: file("0.8.0", 1),
            has,
        };
        let address = address("192.168.1.40:48630");
        for (device, name) in [(FIRST, "one"), (SECOND, "two")] {
            made.devices.add(device, name, &[address]).unwrap();
            let rights = Rights::ALL;
            made.input(Input::Chat(DevicesRequest::Allow { device, rights }));
            made.input(Input::Connected { device, address });
        }
        made.pass(60);
        for device in [FIRST, SECOND] {
            made.input(Input::Chat(DevicesRequest::Update { id: 1, device }));
        }
        made.pass(4);
        assert!(made.devices.updating.has_turn(FIRST));
        made
    }

    fn input(&mut self, input: Input) {
        let outputs = self.devices.handle(input, self.now);
        self.follow(outputs);
    }

    fn follow(&mut self, outputs: Vec<Output>) {
        for output in outputs {
            if let Output::Send {
                device,
                number,
                request,
            } = output
            {
                self.waiting.push((device, number, *request));
            }
        }
    }

    fn pass(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        while self.now < end {
            self.now += Duration::from_secs(1);
            for (device, number, request) in std::mem::take(&mut self.waiting) {
                let reply = Box::new(made_up(&request));
                self.input(Input::Reply {
                    device,
                    number,
                    reply,
                });
            }
            self.read_file();
            self.input(Input::Nothing);
            let outputs = self.devices.go_on_updating(true, self.now);
            self.follow(outputs);
        }
    }

    fn read_file(&mut self) {
        while let Some(DeviceListRequest::Firmware { start, .. }) =
            self.devices.updating.next_request()
        {
            if start as usize >= self.has {
                return;
            }
            self.give_file(start);
        }
    }

    fn give_file(&mut self, start: u32) {
        let part = self.file[start as usize..].chunks(512).next().unwrap();
        let length = self.file.len() as u32;
        self.devices.file_arrived("Fake", start, length, part);
    }

    fn problem_of(&self, key: PublicKey) -> Option<DeviceProblem> {
        let device = self.devices.all.iter().find(|one| one.key == key).unwrap();
        let problem = device.not_installed.as_ref();
        problem.map(|(_, problem)| problem.clone())
    }
}

/// It takes one byte of the firmware at a time.
fn made_up(request: &Request) -> Reply {
    match request {
        Request::About => Reply::About(About {
            name: evolos_device::Name::new(),
            chip: "Fake".try_into().unwrap(),
            firmware: "0.7.0".try_into().unwrap(),
            id: [0; 6],
            uptime_seconds: 1,
            free_memory: 1,
            start: Start::Power,
            description: Kept::Nothing,
            update: LastUpdate::Fine,
        }),
        Request::Functions => Reply::Functions(Functions::new()),
        Request::Update(_) => Reply::Next(1),
        Request::Part { start, .. } => Reply::Next(start + 1),
        _ => Reply::Refused(Refusal::NotUnderstood),
    }
}

#[test]
fn a_device_that_takes_a_byte_at_a_time_does_not_hold_up_the_others() {
    let mut made = Made::new(usize::MAX);
    made.pass(50 * 60);
    assert!(made.devices.updating.has_turn(FIRST), "it goes on");
    made.pass(11 * 60);
    assert_eq!(made.problem_of(FIRST), Some(DeviceProblem::Unreachable));
    assert!(made.devices.updating.has_turn(SECOND));
}

#[test]
fn a_stick_that_hangs_does_not_hold_the_turn() {
    let mut made = Made::new(1024);
    made.pass(9 * 60);
    assert!(made.devices.updating.has_turn(FIRST));
    made.pass(2 * 60);
    assert_eq!(made.problem_of(FIRST), Some(DeviceProblem::BadFile));
    assert!(made.devices.updating.has_turn(SECOND));

    // The answer to the first device comes now, and says nothing for the second.
    made.has = usize::MAX;
    made.give_file(1024);
    made.pass(5);
    let mut all = made.devices.all.iter();
    let second = all.find(|one| one.key == SECOND).unwrap();
    assert!(second.sent_bytes() > 0);
    assert_eq!(made.problem_of(SECOND), None);
}

#[test]
fn all_managers_know_the_choice_and_only_the_active_one_sends() {
    let mut home = Home::with_firmware(2, "0.8.0");
    home.join(1, "Kitchen");
    home.choose(0, Updates::Never);
    home.choose(1, Updates::Automatic);
    home.pass(30);
    for (thing, updates) in [Updates::Never, Updates::Automatic].into_iter().enumerate() {
        assert_eq!(home.info(1, thing).updates, updates);
        assert_eq!(home.info(1, thing).update, Update::Nothing);
    }
    let device = home.things[0].0.key();
    home.split();
    home.ask(1, DevicesRequest::Update { id: 3, device });
    let problem = DeviceProblem::NotReached;
    let refused = DevicesEvent::Failed { id: 3, problem };
    assert!(home.pcs[1].events.contains(&refused));
    home.is_split = false;
    home.pass(60);
    assert_eq!(home.firmware(0), "0.7.0", "nothing waited for the line");

    // The other one takes over with the same choices.
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(60);
    assert!(home.pcs[1].center.devices.own_unit().is_some());
    assert_eq!(home.firmware(0), "0.7.0");
    assert_eq!(home.firmware(1), "0.8.0");
    assert_eq!(home.info(1, 0).updates, Updates::Never);

    // A person at the first one can still ask for it, and the choice counts for them too.
    home.ask(0, DevicesRequest::Update { id: 4, device });
    home.pass(1);
    let problem = DeviceProblem::NeverUpdates;
    let refused = DevicesEvent::Failed { id: 4, problem };
    assert!(home.pcs[0].events.contains(&refused));
    home.choose(0, Updates::Manual);
    home.ask(0, DevicesRequest::Update { id: 5, device });
    home.pass(60);
    assert!(home.pcs[0].events.contains(&DevicesEvent::Done { id: 5 }));
    assert_eq!(home.firmware(0), "0.8.0");
}

#[test]
fn the_list_stays_readable_for_an_older_evolos_without_a_choice() {
    let mut home = Home::with_firmware(1, "0.8.0");
    let first = |home: &Home| home.pcs[0].center.devices.save()[0];
    assert_eq!(first(&home), 3);
    home.choose(0, Updates::Automatic);
    assert_eq!(first(&home), 4);
    let list = home.pcs[0].center.devices.save();
    let (saved, unit) = SavedList::read(&list).unwrap();
    assert!(unit.is_some());
    assert_eq!(saved.updates.chosen[0].1, Updates::Automatic);
    for end in 1..list.len() {
        assert!(SavedList::read(&list[..end]).is_err(), "{end}");
    }
    home.choose(0, Updates::Manual);
    assert_eq!(first(&home), 3);
}

#[test]
fn without_a_stick_nothing_waits_for_ever() {
    let mut center = Center::new(|_| false);
    assert_eq!(center.loaded(&[], true), Ok(true));
    center.firmware("Fake", 0, 10, &[1; 10]);
    assert_eq!(center.next_save(), None, "nobody asked");
}
