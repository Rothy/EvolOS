//! What waits while a device gets new firmware of a usual size. Each answer takes
//! a tenth of a second, as in a Wi-Fi.

use std::time::Duration;

use evolos_device::{
    About, Function, Kept, Kind, LastUpdate, PART, Permits, PublicKey, Pull, Refusal, Reply,
    Request, Rights, Start, Targets,
};
use evolos_fake_device::signed;
use evolos_protocol::{
    DeviceListRequest, DeviceThing, DevicesEvent, DevicesRequest, Introduction, Update, Updates,
};

use crate::{
    Devices, Input, Output,
    saved::SavedState,
    tests::{address, output},
};

/// As the one that ADR 0028 measured.
const SIZE: usize = 662 * 1024;
const TICK: Duration = Duration::from_millis(100);
/// How often the lines ask for the news.
const PULSE: u32 = 100;
const BUTTON: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);

/// Two devices that do what they are told. The second one gets the firmware.
struct Made {
    devices: Devices,
    now: Duration,
    ticks: u32,
    /// How many ticks each answer takes.
    delay: u32,
    /// With the tick of the answer.
    waiting: Vec<(u32, PublicKey, u16, Request)>,
    /// What the second device was asked, without the parts of the firmware.
    asked: Vec<Request>,
    file: Vec<u8>,
    /// The window contact of the second device.
    is_open: bool,
    permits: Permits,
    targets: Targets,
    events: Vec<DevicesEvent>,
}

fn functions(device: PublicKey) -> Vec<Function> {
    if device == BUTTON {
        return vec![output("led", 8)];
    }
    let window = Function {
        name: "window".try_into().unwrap(),
        pin: 9,
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    };
    vec![output("heater", 8), window]
}

impl Made {
    fn new() -> Made {
        let mut made = Made {
            devices: Devices::default(),
            now: Duration::from_secs(100),
            ticks: 0,
            delay: 1,
            waiting: Vec::new(),
            asked: Vec::new(),
            file: signed("Fake", "0.8.0", 1, &vec![3; SIZE]),
            is_open: false,
            permits: Permits::new(),
            targets: Targets::new(),
            events: Vec::new(),
        };
        for (at, device) in [BUTTON, KITCHEN].into_iter().enumerate() {
            let address = address(&format!("192.168.1.{}:48630", 40 + at));
            let name = format!("Device {at}");
            made.devices.add(device, &name, &[address]).unwrap();
            made.devices.know(device, &functions(device), "");
            let rights = Rights::ALL;
            made.chat(DevicesRequest::Allow { device, rights });
            made.input(Input::Connected { device, address });
        }
        made.pass(20);
        made
    }

    fn chat(&mut self, request: DevicesRequest) {
        self.input(Input::Chat(request));
    }

    fn input(&mut self, input: Input) {
        let outputs = self.devices.handle(input, self.now);
        self.follow(outputs);
    }

    fn follow(&mut self, outputs: Vec<Output>) {
        for output in outputs {
            match output {
                Output::Send {
                    device,
                    number,
                    request,
                } => {
                    let due = self.ticks + self.delay;
                    self.waiting.push((due, device, number, *request));
                }
                Output::Chat(event) => self.events.push(event),
                _ => {}
            }
        }
    }

    fn pass(&mut self, seconds: u32) {
        for _ in 0..seconds * 10 {
            self.now += TICK;
            self.ticks += 1;
            let ticks = self.ticks;
            let due = self.waiting.extract_if(.., |(due, ..)| *due <= ticks);
            for (_, device, number, request) in due.collect::<Vec<_>>() {
                let reply = Box::new(self.answer(device, request));
                self.input(Input::Reply {
                    device,
                    number,
                    reply,
                });
            }
            if self.ticks.is_multiple_of(PULSE) {
                self.input(Input::Look(BUTTON));
                self.input(Input::Look(KITCHEN));
            }
            while let Some(DeviceListRequest::Firmware { chip, start }) =
                self.devices.updating.next_request()
            {
                let part = self.file[start as usize..].chunks(PART).next().unwrap();
                let length = self.file.len() as u32;
                self.devices.file_arrived(&chip, start, length, part);
            }
            self.input(Input::Nothing);
            let mut outputs = self.devices.go_on_updating(true, self.now);
            outputs.extend(self.devices.go_on_introducing(true, self.now));
            self.follow(outputs);
        }
    }

    fn answer(&mut self, device: PublicKey, request: Request) -> Reply {
        if device == KITCHEN && !matches!(request, Request::Part { .. }) {
            self.asked.push(request.clone());
        }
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
            Request::Functions => Reply::Functions(functions(device).into_iter().collect()),
            Request::Read { name } => Reply::State {
                on: &*name == "window" && self.is_open,
            },
            Request::Update(_) => Reply::Next(0),
            Request::Part { start, data } => Reply::Next(start + data.len() as u32),
            Request::Install => Reply::Installing,
            Request::Permits => Reply::Permits(self.permits.clone()),
            Request::Permit(permit) => {
                self.permits.push(permit).unwrap();
                Reply::Permits(self.permits.clone())
            }
            Request::Forbid(permit) => {
                self.permits.retain(|one| *one != permit);
                Reply::Permits(self.permits.clone())
            }
            Request::Targets => Reply::Targets(self.targets.clone()),
            Request::SetTarget(target) => {
                self.targets.push(target).unwrap();
                Reply::Targets(self.targets.clone())
            }
            _ => Reply::Refused(Refusal::NotUnderstood),
        }
    }

    fn install(&mut self) {
        let device = KITCHEN;
        self.chat(DevicesRequest::Update { id: 1, device });
        self.pass(5);
        assert!(self.is_sending());
    }

    fn what() -> Introduction {
        Introduction {
            asks: BUTTON,
            name: "warm".into(),
            acts: KITCHEN,
            function: "heater".into(),
        }
    }

    /// The first device may use the heater of the second one.
    fn introduced() -> Made {
        let mut made = Made::new();
        let introduction = Made::what();
        made.chat(DevicesRequest::Introduce {
            id: 2,
            introduction,
        });
        made.pass(5);
        assert!(made.events.contains(&DevicesEvent::Done { id: 2 }));
        assert_eq!(made.permits.len(), 1);
        made
    }

    fn lose(&mut self, lost: PublicKey) {
        self.input(Input::Lost(lost));
        self.waiting.retain(|(_, device, ..)| *device != lost);
    }

    /// While the first device is away.
    fn end(&mut self) {
        self.lose(BUTTON);
        self.asked.clear();
        let introduction = Made::what();
        self.chat(DevicesRequest::EndIntroduction {
            id: 3,
            introduction,
        });
    }

    fn count(&self, is_it: fn(&Request) -> bool) -> usize {
        self.asked.iter().filter(|request| is_it(request)).count()
    }

    fn update(&self) -> &Update {
        let mut all = self.devices.all.iter();
        &all.find(|device| device.key == KITCHEN).unwrap().update
    }

    /// It has to be so also at the end of a test, or that shows nothing.
    fn is_sending(&self) -> bool {
        let mut all = self.devices.all.iter();
        let device = all.find(|device| device.key == KITCHEN).unwrap();
        device.is_connected() && matches!(device.update, Update::Sending { .. })
    }

    /// What Automation gets to know.
    fn window(&self) -> DeviceThing {
        let mut all = self.devices.all.iter();
        let device = all.find(|device| device.key == KITCHEN).unwrap();
        let things = device.things(true);
        let mut things = things.into_iter();
        things.find(|thing| thing.id.name == "window").unwrap()
    }
}

/// `measured` is `None` only if a state is measured all the time. A state from
/// before the update must say how old it is, or be measured again.
#[test]
fn a_state_from_before_an_update_does_not_look_new() {
    let mut made = Made::new();
    assert_eq!(made.window().on, Some(false));
    made.is_open = true;
    made.pass(20);
    assert_eq!(
        made.window().on,
        Some(true),
        "without an update, it is seen"
    );

    made.install();
    let changed = made.now;
    made.is_open = false;
    made.pass(90);
    assert!(made.is_sending());
    let window = made.window();
    assert!(
        window.on != Some(true) || window.measured.is_some(),
        "closed for {:?}, and still: {window:?}",
        made.now - changed
    );
}

/// The first device is away, for example because it is broken. The other one is
/// reached the whole time, so it can hear at once that the use is over.
#[test]
fn an_end_does_not_wait_for_an_update() {
    let mut made = Made::introduced();
    made.install();
    made.end();
    made.pass(90);
    assert!(made.is_sending());
    assert_eq!(
        made.permits.len(),
        0,
        "90 s after the end, the first device may still switch the heater"
    );
}

/// The device that is reached knows of the end, the other one does not.
const HEARD: SavedState = SavedState::Ending {
    asks: true,
    acts: false,
};
const FORBID: fn(&Request) -> bool = |request| matches!(request, Request::Forbid(_));

/// The device writes to its memory each time, so one answer has to be enough,
/// also if it comes after a slow part of the firmware.
#[test]
fn an_end_waits_for_a_slow_answer() {
    let mut made = Made::introduced();
    made.install();
    made.delay = 40;
    made.pass(5);
    made.end();
    made.pass(60);
    assert!(made.is_sending());
    assert_eq!(made.permits.len(), 0);
    assert_eq!(made.count(FORBID), 1);
    let left = made.devices.introducing.to_saved();
    assert_eq!(left[0].state, HEARD);
}

/// The device has everything and answers a moment longer before it starts again.
/// It can forget the permit there and not say so any more.
#[test]
fn an_end_arrives_around_the_restart() {
    for is_lost in [false, true] {
        let mut made = Made::introduced();
        made.install();
        while made.is_sending() {
            made.pass(1);
        }
        assert!(matches!(made.update(), Update::Starting { .. }));
        made.end();
        if is_lost {
            made.delay = 30;
            made.pass(1);
            let mut waiting = made.waiting.iter();
            assert!(waiting.any(|(.., request)| FORBID(request)));
            made.permits.clear();
        } else {
            made.pass(2);
            assert_eq!(made.permits.len(), 0, "before the restart");
        }
        made.lose(KITCHEN);
        made.delay = 1;
        made.pass(5);
        let address = address("192.168.1.41:48630");
        let device = KITCHEN;
        made.input(Input::Connected { device, address });
        made.pass(2);
        assert_eq!(made.permits.len(), 0);
        assert_eq!(made.count(FORBID), 1);
        let left = made.devices.introducing.to_saved();
        assert_eq!(left[0].state, HEARD);
        assert!(matches!(made.update(), Update::Starting { .. }));
    }
}

/// Only the end has no time. The rest is compared after the update.
#[test]
fn a_comparison_waits_for_an_update() {
    let mut made = Made::introduced();
    made.install();
    made.asked.clear();
    made.lose(KITCHEN);
    made.permits.clear();
    let address = address("192.168.1.41:48630");
    let device = KITCHEN;
    made.input(Input::Connected { device, address });
    made.pass(30);
    assert!(made.is_sending());
    let permits = |request: &Request| matches!(request, Request::Permits);
    assert_eq!(made.count(permits), 0);
    let state = |made: &Made| made.devices.introducing.to_saved()[0].state;
    assert_eq!(state(&made), SavedState::Known);
    let updates = Updates::Never;
    made.chat(DevicesRequest::Updates { device, updates });
    made.pass(2);
    assert_eq!(state(&made), SavedState::Lost);
}

/// As often as without an update. On a slow line, the update takes longer.
#[test]
fn an_update_leaves_one_round_of_questions_each_ten_seconds() {
    let mut made = Made::new();
    let count = |made: &mut Made| {
        made.pass(5);
        made.asked.clear();
        made.pass(60);
        let reads = made.count(|request| matches!(request, Request::Read { .. }));
        (reads, made.asked.len())
    };
    let before = count(&mut made);
    assert_eq!(before.0, 2 * 6, "both functions");
    made.install();
    assert_eq!(count(&mut made), before);
    assert!(made.is_sending());
}
