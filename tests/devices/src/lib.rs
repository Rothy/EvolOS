//! The cell itself: `src/main.rs` on a small kernel in memory. The other ends of
//! all channels are here. Time passes only while the cell sleeps, and it wakes
//! up only for a message or when its limit is over.
#![cfg(test)]

extern crate alloc;

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    net::SocketAddr,
    panic::resume_unwind,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use evolos_device::{Function, Kind, Owner, PublicKey, Publisher, Request, Rights};
use evolos_devices::Devices;
use evolos_fake_device::{FakeDevice, Place, firmware_file, publisher};
use evolos_secure::Identity;

// `src/main.rs` finds these in place of the real ones.
extern crate evolos_cell as real_cell;
extern crate evolos_protocol as real_protocol;
extern crate self as evolos_cell;
extern crate self as evolos_protocol;

pub use link::{Link, ROUND};
pub use real_cell::api;
pub use real_protocol::*;

#[allow(dead_code, unused_attributes)]
#[path = "../../../services/devices/src/main.rs"]
mod cell;
/// The real one, on the channels below.
#[allow(dead_code)]
#[path = "../../../sdk/protocol/src/link.rs"]
mod link;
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

type Message = (Vec<u8>, Option<Handle>);

#[derive(Default)]
struct Kernel {
    now: Duration,
    log: Vec<String>,
    count: u32,
    /// What waits for the owner of this handle.
    queues: BTreeMap<u32, VecDeque<Message>>,
}

/// How the cell says for how long it sleeps, and hears that something is new.
struct Turns {
    sleeps: mpsc::Sender<Option<Duration>>,
    wakes: mpsc::Receiver<()>,
}

thread_local! {
    static KERNEL: RefCell<Arc<Mutex<Kernel>>> = RefCell::default();
    static TURNS: RefCell<Option<Turns>> = RefCell::default();
}

fn kernel<T>(step: impl FnOnce(&mut Kernel) -> T) -> T {
    let kernel = KERNEL.with_borrow(Arc::clone);
    step(&mut kernel.lock().unwrap())
}

/// The numbers of both ends of a channel differ only in the last bit.
#[derive(Debug, PartialEq, Eq)]
pub struct Handle(u32);

impl Handle {
    pub fn given(number: u32) -> Handle {
        assert_eq!(number, MANAGER);
        Handle(0)
    }

    fn channel() -> (Handle, Handle) {
        kernel(|kernel| {
            let first = kernel.count * 2;
            kernel.count += 1;
            for end in [first, first + 1] {
                kernel.queues.insert(end, VecDeque::new());
            }
            (Handle(first), Handle(first + 1))
        })
    }

    fn is_ready(&self) -> bool {
        kernel(|kernel| {
            let is_open = kernel.queues.contains_key(&(self.0 ^ 1));
            !kernel.queues[&self.0].is_empty() || !is_open
        })
    }

    pub fn offer(
        &self,
        message: &[u8],
        moved: &mut Option<(Handle, api::Rights)>,
    ) -> Result<(), api::Error> {
        assert!(message.len() <= api::MAX_MESSAGE);
        kernel(|kernel| {
            let queue = kernel.queues.get_mut(&(self.0 ^ 1));
            let queue = queue.ok_or(api::Error::Closed)?;
            if queue.len() >= api::MAX_QUEUE {
                return Err(api::Error::Full);
            }
            let handle = moved.take().map(|(handle, _)| handle);
            queue.push_back((message.into(), handle));
            Ok(())
        })
    }

    pub fn receive(&self) -> Result<Option<Message>, api::Error> {
        kernel(|kernel| {
            let next = kernel.queues.get_mut(&self.0).unwrap().pop_front();
            if next.is_none() && !kernel.queues.contains_key(&(self.0 ^ 1)) {
                return Err(api::Error::Closed);
            }
            Ok(next)
        })
    }

    /// # Safety
    /// None is needed, it only looks like the real one.
    pub unsafe fn map_constant(&self) -> Result<&'static [u8], api::Error> {
        unreachable!("no test gives the cell a file")
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // The handles in the messages close too, but not inside of the lock.
        let kernel = KERNEL.try_with(|kernel| kernel.borrow().clone());
        let queue = kernel.map(|kernel| kernel.lock().unwrap().queues.remove(&self.0));
        drop(queue);
    }
}

pub fn now() -> Duration {
    kernel(|kernel| kernel.now)
}

pub fn log_line(line: String) {
    kernel(|kernel| kernel.log.push(line));
}

pub fn wait(handles: &[&Handle], limit: Option<Duration>) -> Result<usize, api::Error> {
    assert!(handles.len() <= api::MAX_WAIT);
    let end = limit.map(|limit| now() + limit);
    TURNS.with_borrow(|turns| {
        let turns = turns.as_ref().expect("only the cell waits");
        loop {
            if let Some(at) = handles.iter().position(|handle| handle.is_ready()) {
                return Ok(at);
            }
            if end.is_some_and(|end| now() >= end) {
                return Err(api::Error::TimedOut);
            }
            let is_over = turns.sleeps.send(end).is_err() || turns.wakes.recv().is_err();
            if is_over {
                // The test has ended.
                resume_unwind(Box::new(()));
            }
        }
    })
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
    cell: Option<JoinHandle<()>>,
    sleeps: mpsc::Receiver<Option<Duration>>,
    wakes: mpsc::Sender<()>,
    /// Until when the cell sleeps now.
    until: Option<Duration>,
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
        let shared = Arc::<Mutex<Kernel>>::default();
        KERNEL.set(shared.clone());
        let (here, there) = Handle::channel();
        // The cell finds its own end under its number.
        assert_eq!(here.0, 0);
        std::mem::forget(here);
        let (sleeps, sleeps_here) = mpsc::channel();
        let (wakes_here, wakes) = mpsc::channel();
        let mut machine = Machine {
            cell: None,
            sleeps: sleeps_here,
            wakes: wakes_here,
            until: None,
            manager: Link::new(there),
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
        };
        machine.cell = Some(thread::spawn(move || {
            KERNEL.set(shared);
            TURNS.set(Some(Turns { sleeps, wakes }));
            cell::start();
        }));
        machine.sleeps();
        machine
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

    /// Until the cell sleeps.
    fn sleeps(&mut self) {
        match self.sleeps.recv_timeout(Duration::from_secs(20)) {
            Ok(until) => self.until = until,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("the cell never sleeps"),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let ended = self.cell.take().unwrap().join();
                resume_unwind(ended.unwrap_err());
            }
        }
    }

    fn turn(&mut self) {
        self.wakes.send(()).unwrap();
        self.sleeps();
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
            let next = self.until.unwrap_or(end).min(end);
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

impl Drop for Machine {
    fn drop(&mut self) {
        let (nobody, _) = mpsc::channel();
        self.wakes = nobody;
        if let Some(cell) = self.cell.take() {
            let _ = cell.join();
        }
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
    assert!(matches!(next, Some(ControlEvent::Thing(_))));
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
        let next = machine.until.unwrap();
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
