//! The cell itself: `src/main.rs` on a small kernel in memory. The other ends of
//! all channels are here. Time passes only while the cell sleeps, and it wakes
//! up only for a message or when its limit is over.
#![cfg(test)]

extern crate alloc;

use std::{
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
    time::Duration,
};

use evolos_device::{Function, Kind, Owner, PublicKey, Publisher, Request, Rights};
use evolos_devices::Devices;
use evolos_fake_device::{FakeDevice, Place, firmware_file, publisher};
use evolos_secure::Identity;
use kernel::kernel;

// `src/main.rs` finds these in place of the real ones.
extern crate evolos_cell as real_cell;
extern crate evolos_protocol as real_protocol;
extern crate self as evolos_cell;
extern crate self as evolos_protocol;

pub use kernel::{Handle, log_line, now, wait};
pub use link::{Link, ROUND};
pub use real_cell::api;
pub use real_protocol::*;

#[allow(dead_code, unused_attributes)]
#[path = "../../../services/devices/src/main.rs"]
mod cell;
// Cells that need memory are in `tests/arriving`.
#[allow(dead_code)]
mod kernel;
/// The real one, on the channels of the small kernel.
#[allow(dead_code)]
#[path = "../../../sdk/protocol/src/link.rs"]
mod link;
mod moving;
mod session;
mod wifi;

#[macro_export]
macro_rules! main {
    ($main:path, heap: $bytes:expr) => {
        pub fn start() {
            $main()
        }
    };
}

#[macro_export]
macro_rules! log {
    ($($part:tt)*) => { $crate::log_line(format!($($part)*)) };
}

const PIN: u8 = 8;
const PLACE: &str = "192.168.1.40:48630";

/// A light, and others that Automation does not switch.
fn outputs(others: u8) -> Vec<Function> {
    let names = (0..others).map(|at| (format!("fan {at}"), PIN + 1 + at));
    let all = [("light".into(), PIN)].into_iter().chain(names);
    let all = all.map(|(name, pin)| Function {
        name: name.as_str().try_into().unwrap(),
        pin,
        kind: Kind::Output {
            active_low: false,
            safe: false,
        },
    });
    all.collect()
}

/// The cell, and everybody who talks to it.
struct Machine {
    cell: kernel::Cell,
    manager: Link<FromManager, ToManager>,
    chat: Option<Link<DevicesRequest, DevicesEvent>>,
    storage: Option<Link<DeviceListEvent, DeviceListRequest>>,
    network: Option<Link<ConnectionEvent, DeviceConnectionRequest>>,
    control: Option<Link<ControlRequest, ControlEvent>>,
    device: FakeDevice,
    sockets: BTreeMap<u32, Place>,
    /// What arrived in the chat, and at Automation.
    told: Vec<DevicesEvent>,
    heard: Vec<ControlEvent>,
    /// Automation does not read any more.
    is_stuck: bool,
    light: Option<ThingId>,
    /// Wishes of [`Machine::live`] without an answer.
    open: usize,
    /// Firmware on the stick.
    file: Vec<u8>,
    /// What the stick got for Automation, in parts, and whether one is the last.
    kept: Vec<(Vec<u8>, bool)>,
    /// All lists that the stick got, one behind the other.
    saved: Vec<u8>,
    /// What is plugged in, and the cell `keys`.
    desk: Option<wifi::Desk>,
}

impl Machine {
    /// With one device that has a light, and everybody is connected.
    fn new(harm: Harm) -> Machine {
        Machine::with_others(harm, 0)
    }

    fn with_others(harm: Harm, others: u8) -> Machine {
        let functions = outputs(others);
        let mut machine = Machine::empty(functions.clone(), Machine::list);
        machine.network = Some(machine.connect(Service::DeviceConnections));
        machine.pass(1);
        let device = machine.device.key();
        machine.ask(&DevicesRequest::Allow {
            device,
            rights: Rights::ALL,
        });
        machine.ask(&DevicesRequest::Accept { device, functions });
        machine.ask(&DevicesRequest::Say {
            device,
            function: "light".into(),
            said: Said {
                about: "a lamp".into(),
                harm,
            },
        });
        machine.pass(1);
        machine.control = Some(machine.connect(Service::Control));
        machine.pass(1);
        assert!(machine.heard.contains(&ControlEvent::Complete));
        machine.light = machine.heard.iter().find_map(|event| match event {
            ControlEvent::Thing(thing) => Some(thing.id.clone()),
            _ => None,
        });
        machine.told.clear();
        machine.heard.clear();
        machine
    }

    /// Its list has arrived, and the chat is there.
    fn empty(functions: Vec<Function>, list: impl FnOnce(&mut Machine) -> Vec<u8>) -> Machine {
        let mut machine = Machine::without_list(&functions);
        let list = list(&mut machine);
        machine.give_list(&list);
        machine.chat = Some(machine.connect(Service::Devices));
        machine
    }

    /// Only the cell and a device.
    fn without_list(functions: &[Function]) -> Machine {
        kernel::boot();
        let (cell, manager) = kernel::Cell::start(cell::start);
        Machine {
            cell,
            manager: Link::new(manager),
            chat: None,
            storage: None,
            network: None,
            control: None,
            device: FakeDevice::new(functions),
            sockets: BTreeMap::new(),
            told: Vec::new(),
            heard: Vec::new(),
            is_stuck: false,
            light: None,
            open: 0,
            file: firmware_file("0.8.0", 1),
            kept: Vec::new(),
            saved: Vec::new(),
            desk: None,
        }
    }

    /// The stick is there and says what it has.
    fn give_list(&mut self, list: &[u8]) {
        self.storage = Some(self.connect(Service::DeviceList));
        let storage = self.storage.as_mut().unwrap();
        for part in list.chunks(MAX_TEXT) {
            let data = part.into();
            let last = part.as_ptr_range().end == list.as_ptr_range().end;
            storage
                .send(&DeviceListEvent::Content { data, last })
                .unwrap();
        }
        // It comes after the list, and there is nothing in it yet.
        let (data, last) = (Vec::new(), true);
        let nothing = DeviceListEvent::Automation { data, last };
        storage.send(&nothing).unwrap();
    }

    /// As on a stick, with the key that the device accepts.
    fn list(&mut self) -> Vec<u8> {
        let mut devices = Devices::default();
        devices.set_private_key([7; 32]);
        let me = Identity::from_private([7; 32]);
        self.device.over_cable(Request::AddOwner(Owner {
            key: PublicKey(*me.public()),
            name: "EvolOS".try_into().unwrap(),
            rights: Rights::ALL,
        }));
        self.device.over_cable(Request::Trust(Publisher {
            key: publisher(1),
            name: "somebody".try_into().unwrap(),
        }));
        let place: SocketAddr = PLACE.parse().unwrap();
        devices.add(self.device.key(), "Hall", &[place]).unwrap();
        devices.save()
    }

    fn connect<Out, In>(&mut self, service: Service) -> Link<Out, In>
    where
        Out: serde::Serialize,
        In: serde::de::DeserializeOwned,
    {
        let (here, there) = Handle::channel();
        let version = VERSION;
        let message = FromManager::Connect { service, version };
        self.manager
            .give(&message, there, api::Rights::ALL)
            .unwrap();
        Link::new(here)
    }

    fn turn(&mut self) {
        self.cell.turn();
    }

    /// Everybody else reads what there is. Returns whether there was anything.
    fn answer(&mut self) -> bool {
        let mut is_new = self.desk.as_mut().is_some_and(wifi::Desk::answer);
        while let Some(chat) = &mut self.chat
            && let Ok(Some((event, _))) = chat.receive()
        {
            is_new = true;
            self.told.push(event);
        }
        while let Some(control) = self.control.as_mut().filter(|_| !self.is_stuck)
            && let Ok(Some((event, _))) = control.receive()
        {
            is_new = true;
            self.heard.push(event);
        }
        while let Some(storage) = &mut self.storage
            && let Ok(Some((request, _))) = storage.receive()
        {
            is_new = true;
            if let DeviceListRequest::SaveAutomation { data, last } = &request {
                self.kept.push((data.clone(), *last));
            }
            if let DeviceListRequest::Save { data, .. } = &request {
                self.saved.extend(data);
            }
            if let DeviceListRequest::ConfirmAutomation(number) = request {
                let confirmed = DeviceListEvent::AutomationConfirmed(number);
                storage.send(&confirmed).unwrap();
            }
            if let DeviceListRequest::Firmware { chip, start } = request {
                let rest = self.file.get(start as usize..).unwrap_or_default();
                let part = DeviceListEvent::Firmware {
                    chip,
                    start,
                    length: self.file.len() as u32,
                    data: rest[..rest.len().min(512)].into(),
                };
                storage.send(&part).unwrap();
            }
        }
        while let Some(network) = &mut self.network
            && let Ok(Some((request, _))) = network.receive()
        {
            is_new = true;
            let event = match request {
                DeviceConnectionRequest::Open { id, .. } => {
                    self.sockets.insert(id, Place::default());
                    ConnectionEvent::Opened { id }
                }
                DeviceConnectionRequest::Send { id, data } => {
                    let place = self.sockets.get_mut(&id).unwrap();
                    let answer = self.device.arrived(place, &data);
                    if self.device.start_if_wanted() {
                        // It takes all connections along.
                        self.sockets.clear();
                        network.send(&ConnectionEvent::Closed { id }).unwrap();
                        continue;
                    }
                    match answer {
                        Some(data) if data.is_empty() => continue,
                        Some(data) => ConnectionEvent::Data { id, data },
                        None => ConnectionEvent::Closed { id },
                    }
                }
                DeviceConnectionRequest::Close { .. } => continue,
            };
            network.send(&event).unwrap();
        }
        is_new
    }

    /// Everybody does what there is to do, without any time passing.
    fn settle(&mut self) {
        for _ in 0..1000 {
            self.turn();
            if !self.answer() {
                return;
            }
        }
        panic!("it never rests");
    }

    fn pass(&mut self, seconds: u64) {
        let end = now() + Duration::from_secs(seconds);
        let mut naps = 0;
        loop {
            self.settle();
            let next = self.cell.until.unwrap_or(end).min(end);
            kernel(|kernel| kernel.now = kernel.now.max(next));
            if next == end {
                return self.settle();
            }
            naps += 1;
            assert!(naps < 3000 * (seconds + 1), "it never rests");
        }
    }

    fn ask(&mut self, request: &DevicesRequest) {
        self.chat.as_mut().unwrap().send(request).unwrap();
        self.settle();
    }

    fn wish(&mut self, id: u32, on: bool) {
        let thing = self.light.clone().unwrap();
        let request = ControlRequest::Switch { id, thing, on };
        self.control.as_mut().unwrap().send(&request).unwrap();
        self.settle();
    }

    /// Each answer takes a moment, as in a Wi-Fi. An Automation without rest wants
    /// the next thing as soon as it has an answer. Returns how often it switched.
    fn live(&mut self, seconds: u64, is_restless: bool) -> u32 {
        let end = now() + Duration::from_secs(seconds);
        let mut switched = 0;
        while now() < end {
            kernel(|kernel| kernel.now += Duration::from_millis(100));
            self.turn();
            self.answer();
            for event in std::mem::take(&mut self.heard) {
                match event {
                    ControlEvent::Switched { .. } => switched += 1,
                    ControlEvent::Failed { .. } => {}
                    _ => continue,
                }
                self.open -= 1;
            }
            while is_restless && self.open < MAX_WISHES {
                self.open += 1;
                let thing = self.light.clone().unwrap();
                let request = ControlRequest::Switch {
                    id: 9,
                    thing,
                    on: false,
                };
                self.control.as_mut().unwrap().send(&request).unwrap();
            }
        }
        switched
    }

    /// The last state of each output on the page of the device.
    fn states(&self) -> BTreeMap<u8, Option<bool>> {
        let states = self.told.iter().filter_map(|event| match event {
            DevicesEvent::Function {
                index, function, ..
            } => Some((*index, function.on)),
            _ => None,
        });
        states.collect()
    }

    fn is_on(&self) -> bool {
        self.device.board.pin(PIN) == Some(true)
    }

    /// The last thing that the chat heard about a question.
    fn has_question(&self) -> Option<bool> {
        let mut told = self.told.iter().rev();
        told.find_map(|event| match event {
            DevicesEvent::Question(question) => Some(question.is_some()),
            _ => None,
        })
    }
}

#[test]
fn a_wish_of_automation_goes_the_whole_way() {
    let mut machine = Machine::new(Harm::Harmless);
    machine.wish(1, true);
    assert!(machine.is_on());
    let switched = ControlEvent::Switched { id: 1, on: true };
    assert_eq!(machine.heard.last(), Some(&switched));

    let mut machine = Machine::new(Harm::Possible);
    machine.wish(1, true);
    assert_eq!(machine.heard, [ControlEvent::Waiting { id: 1 }]);
    let number = machine.told.iter().find_map(|event| match event {
        DevicesEvent::Question(Some(question)) => Some(question.number),
        _ => None,
    });
    let number = number.unwrap();
    assert!(!machine.is_on());
    let agreed = true;
    machine.ask(&DevicesRequest::Answer { number, agreed });
    assert!(machine.is_on());
    assert_eq!(machine.has_question(), Some(false));
    assert_eq!(machine.heard.last(), Some(&switched));
}

/// Automation starts again, and hears what it wanted to keep before any thing.
#[test]
fn what_automation_keeps_reaches_the_stick_and_comes_back() {
    let mut machine = Machine::new(Harm::Harmless);
    let state = [&[1], &[7; 2000][..]].concat();
    let parts = state.chunks(MAX_TEXT);
    let count = parts.len();
    for (at, part) in (1..).zip(parts) {
        let (data, last) = (part.into(), at == count);
        let keep = ControlRequest::Keep {
            data,
            last,
            at_once: false,
        };
        machine.control.as_mut().unwrap().send(&keep).unwrap();
    }
    machine.settle();
    let lasts: Vec<bool> = machine.kept.iter().map(|(_, last)| *last).collect();
    assert_eq!(lasts, [false, false, true]);
    let kept: Vec<u8> = machine.kept.drain(..).flat_map(|(data, _)| data).collect();
    assert!(kept.windows(state.len()).any(|part| part == state));
    let is_kept = ControlEvent::Kept(Ok(()));
    assert_eq!(core::mem::take(&mut machine.heard), [is_kept]);

    machine.control = Some(machine.connect(Service::Control));
    machine.pass(1);
    let mut heard = machine.heard.iter();
    assert_eq!(heard.next(), Some(&ControlEvent::Active(true)));
    let mut again = Vec::new();
    let next = heard.find(|event| match event {
        ControlEvent::State { data, .. } => {
            again.extend_from_slice(data);
            false
        }
        _ => true,
    });
    assert_eq!(again, state);
    assert!(matches!(next, Some(ControlEvent::Device(_))));
    // What the device does by itself comes right before how its light is.
    let Some(ControlEvent::Rule {
        output,
        rule,
        waits,
    }) = heard.next()
    else {
        panic!("{:?}", machine.heard);
    };
    assert_eq!((rule, waits), (&None, &false));
    let thing = heard.next();
    assert!(matches!(thing, Some(ControlEvent::Thing(thing)) if thing.id == *output));
    assert!(!machine.is_on(), "nothing is switched");
    machine.pass(20);
    assert_eq!(machine.kept, [], "nothing is new");
}

/// An Automation that hangs costs less and less, and holds up nobody.
#[test]
fn an_automation_that_hangs_lets_the_cell_sleep() {
    let mut machine = Machine::new(Harm::Harmless);
    machine.is_stuck = true;
    let device = machine.device.key();
    for number in 0..200 {
        let name = format!("Hall {number}");
        machine.ask(&DevicesRequest::Rename { device, name });
    }
    machine.pass(20);
    let before = now();
    let mut naps = 0;
    while now() < before + Duration::from_secs(60) {
        let next = machine.cell.until.unwrap();
        kernel(|kernel| kernel.now = kernel.now.max(next));
        machine.settle();
        naps += 1;
    }
    assert!(naps < 100, "{naps} times awake in a minute");
    machine.is_stuck = false;
    machine.heard.clear();
    machine.pass(2);
    let last = machine.heard.iter().rev().find_map(|event| match event {
        ControlEvent::Thing(thing) => Some(&thing.device[..]),
        _ => None,
    });
    assert_eq!(last, Some("Hall 199"));
    assert!(machine.heard.len() < 40, "only the newest state");
}

/// Automation reads nothing, asks for something that needs a person, and ends.
#[test]
fn a_question_goes_with_an_automation_that_did_not_read() {
    let mut machine = Machine::new(Harm::Possible);
    machine.is_stuck = true;
    let device = machine.device.key();
    for number in 0..40 {
        let name = format!("Hall {number}");
        machine.ask(&DevicesRequest::Rename { device, name });
    }
    machine.wish(1, true);
    assert_eq!(machine.has_question(), Some(true));
    machine.control = None;
    machine.pass(3);
    let log = kernel(|kernel| kernel.log.clone());
    assert!(log.iter().any(|line| line == "automation: gone"));
    assert_eq!(
        machine.has_question(),
        Some(false),
        "the card is still open"
    );
}

/// Automation wants the next thing as soon as it has an answer. The light is
/// harmless, so nobody is asked.
#[test]
fn an_automation_without_rest_does_not_keep_new_firmware_away() {
    for is_restless in [false, true] {
        let mut machine = Machine::new(Harm::Harmless);
        let device = machine.device.key();
        let mut switched = machine.live(1, is_restless);
        let update = DevicesRequest::Update { id: 8, device };
        machine.chat.as_mut().unwrap().send(&update).unwrap();
        switched += machine.live(120, is_restless);
        let mut told = machine.told.iter().rev();
        let update = told.find_map(|event| match event {
            DevicesEvent::Device(info) => Some(&info.update),
            _ => None,
        });
        assert_eq!(
            machine.device.board.firmware(),
            "0.8.0",
            "restless: {is_restless}, switched {switched} times, {update:?}"
        );
    }
}

/// The device connects again while its page is open, and Automation never rests.
#[test]
fn an_automation_without_rest_does_not_keep_the_news_away() {
    const OTHERS: u8 = 12;
    let mut machine = Machine::with_others(Harm::Harmless, OTHERS);
    let device = machine.device.key();
    machine.ask(&DevicesRequest::Watch(Some(device)));
    machine.live(1, true);
    machine.sockets.clear();
    machine.told.clear();
    machine.network = Some(machine.connect(Service::DeviceConnections));
    let switched = machine.live(12, true);
    assert!(switched > 20, "it goes on as well: {switched}");
    let all_off: BTreeMap<u8, Option<bool>> = (0..=OTHERS).map(|at| (at, Some(false))).collect();
    assert_eq!(machine.states(), all_off, "what EvolOS asks first");

    // Somebody else switches the last one.
    let name = format!("fan {}", OTHERS - 1);
    let name = name.as_str().try_into().unwrap();
    let on = true;
    machine.device.over_cable(Request::Switch { name, on });
    machine.told.clear();
    machine.live(20, true);
    assert_eq!(machine.states().get(&OTHERS), Some(&Some(true)));
    let is_page = |event: &&DevicesEvent| matches!(event, DevicesEvent::Details { .. });
    let rounds = machine.told.iter().filter(is_page).count();
    assert!(rounds >= 2, "the open page changed {rounds} times");
}
