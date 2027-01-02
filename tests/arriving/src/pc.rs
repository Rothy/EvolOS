//! One computer with EvolOS: the chat in front of the cells, and what is around them.

use std::{collections::BTreeMap, time::Duration};

use evolos_chat::app::{App, Effect};
use evolos_elements::paint::Shape;
use evolos_manager::manifest::CONNECTIONS;
use evolos_setup::Effect as Request;
use evolos_wifi::fake::{Air, OWN};

use crate::{
    AutomationEvent, AutomationRequest, CellInfo, CellState, ConnectionEvent,
    DeviceConnectionRequest, DeviceListEvent, DeviceListRequest, DevicesEvent, DevicesRequest,
    FromManager, Handle, Key, KeyFileEvent, KeyFileRequest, KeysEvent, KeysRequest, Link, MAX_TEXT,
    ModelEvent, RadioEvent, RadioRequest, Saving, Seed, SerialEvent, SerialRequest, Service,
    ToManager, UnitConnectionEvent, UnitConnectionRequest, VERSION, WifiEvent, WifiRequest,
    WifiState, WindowEvent, api::Rights, kernel::Cell, keys, now, sensor::Sensor,
};

/// Of the screen.
const SIZE: (u32, u32) = (1280, 800);
/// The cells that run here as they are, by their names in the list of the manager.
const PROGRAMS: [(&str, fn()); 4] = [
    ("devices", crate::devices::start),
    ("keys", crate::keys_cell::start),
    ("wifi", crate::wifi_cell::start),
    ("automate", crate::automate::start),
];
/// What is played or real here. Everything else in the list is not there.
const SERVICES: [Service; 13] = [
    Service::Devices,
    Service::Keys,
    Service::Wifi,
    Service::Automation,
    Service::Control,
    Service::WifiKeys,
    Service::DeviceWifi,
    Service::KeyFile,
    Service::DeviceList,
    Service::Serial,
    Service::Radio,
    Service::DeviceConnections,
    Service::UnitConnections,
];

/// What stays without power. Nothing of it is encrypted except the keys.
#[derive(Clone, Default)]
pub struct Stick {
    pub keys: Option<Vec<u8>>,
    pub devices: Vec<u8>,
    pub automation: Vec<u8>,
    pub unit: Vec<u8>,
}

/// Parts of files that are being written.
#[derive(Default)]
struct Parts {
    keys: Vec<u8>,
    devices: Vec<u8>,
    automation: Vec<u8>,
    unit: Vec<u8>,
}

struct Running {
    cell: Cell,
    manager: Link<FromManager, ToManager>,
}

pub struct Pc {
    pub app: App,
    pub stick: Stick,
    pub air: Option<Air>,
    /// Whose end of which channel this is.
    pub channels: BTreeMap<u32, (Service, &'static str)>,
    /// What the chat was told, as anybody could print it.
    pub told: Vec<String>,
    /// What the cell `devices` told the chat.
    pub heard: Vec<DevicesEvent>,
    /// What the chat wants from the model, a view or the manager of the cells.
    pub wanted: Vec<String>,
    pub devices: Link<DevicesRequest, DevicesEvent>,
    /// The chat reads nothing and says nothing any more.
    pub hangs: bool,
    parts: Parts,
    began: Duration,
    has_news: bool,
    is_in_wifi: bool,
    cells: BTreeMap<&'static str, Running>,
    keys: Link<KeysRequest, KeysEvent>,
    wifi: Link<WifiRequest, WifiEvent>,
    pub automation: Link<AutomationRequest, AutomationEvent>,
    key_file: Link<KeyFileEvent, KeyFileRequest>,
    list: Link<DeviceListEvent, DeviceListRequest>,
    pub usb: Link<SerialEvent, SerialRequest>,
    radio: Link<RadioEvent, RadioRequest>,
    network: Link<ConnectionEvent, DeviceConnectionRequest>,
    pub units: Link<UnitConnectionEvent, UnitConnectionRequest>,
}

fn take(ends: &mut Vec<(Service, Handle)>, service: Service) -> Handle {
    let place = ends.iter().position(|(one, _)| *one == service);
    let place = place.unwrap_or_else(|| panic!("{service:?} is not in the list of the manager"));
    ends.remove(place).1
}

/// Reads one message, if there is one.
macro_rules! next {
    ($link:expr) => {
        $link.receive().expect("the cell runs").map(|(it, _)| it)
    };
}

impl Running {
    fn start(program: fn()) -> Running {
        let (cell, manager) = Cell::start(program);
        let mut manager = Link::new(manager);
        let seed = FromManager::Random(Some(Seed([7; 32])));
        manager.send(&seed).unwrap();
        let seconds = 1_800_000_000;
        manager.send(&FromManager::Date { seconds }).unwrap();
        Running { cell, manager }
    }
}

/// As the manager does it, with all channels of one cell or of everybody. Returns the ends
/// that belong to somebody who is played here.
fn connect(
    cells: &mut BTreeMap<&'static str, Running>,
    channels: &mut BTreeMap<u32, (Service, &'static str)>,
    only: Option<&str>,
) -> Vec<(Service, Handle)> {
    let mut ends: Vec<(Service, Handle)> = Vec::new();
    for connection in CONNECTIONS {
        let service = connection.service;
        let is_wanted = only.is_none_or(|cell| connection.cells.contains(&cell));
        if !is_wanted || !SERVICES.contains(&service) || ends.iter().any(|(one, _)| *one == service)
        {
            continue;
        }
        let (here, there) = Handle::channel();
        for (cell, end) in connection.cells.into_iter().zip([here, there]) {
            channels.insert(end.end(), (service, cell));
            match cells.get_mut(cell) {
                Some(running) => {
                    let version = VERSION;
                    let message = FromManager::Connect { service, version };
                    let given = running.manager.give(&message, end, Rights::ALL);
                    given.unwrap();
                }
                None => ends.push((service, end)),
            }
        }
    }
    ends
}

impl Pc {
    /// Its power comes on. Nothing of what it knew is left, except on its stick.
    pub fn start(stick: Stick, air: Option<Air>) -> Pc {
        let programs = PROGRAMS.into_iter();
        let mut cells = programs
            .map(|(name, program)| (name, Running::start(program)))
            .collect();
        let mut channels = BTreeMap::new();
        let mut ends = connect(&mut cells, &mut channels, None);
        let mut pc = Pc {
            app: App::at_start(),
            air,
            channels,
            told: Vec::new(),
            heard: Vec::new(),
            wanted: Vec::new(),
            hangs: false,
            parts: Parts::default(),
            began: now(),
            has_news: true,
            is_in_wifi: false,
            cells,
            devices: Link::new(take(&mut ends, Service::Devices)),
            keys: Link::new(take(&mut ends, Service::Keys)),
            wifi: Link::new(take(&mut ends, Service::Wifi)),
            automation: Link::new(take(&mut ends, Service::Automation)),
            key_file: Link::new(take(&mut ends, Service::KeyFile)),
            list: Link::new(take(&mut ends, Service::DeviceList)),
            usb: Link::new(take(&mut ends, Service::Serial)),
            radio: Link::new(take(&mut ends, Service::Radio)),
            network: Link::new(take(&mut ends, Service::DeviceConnections)),
            units: Link::new(take(&mut ends, Service::UnitConnections)),
            stick,
        };
        pc.open_window();
        pc.read_stick();
        if pc.air.is_some() {
            pc.radio.send(&RadioEvent::Card { address: OWN }).unwrap();
        }
        pc
    }

    /// As `src/main.rs` of the chat does it with its channels.
    fn open_window(&mut self) {
        let (width, height) = SIZE;
        let app = &mut self.app;
        app.window(WindowEvent::Surface { width, height });
        for (index, name) in ["display", "chat", "model"].into_iter().enumerate() {
            let cell = CellInfo {
                name: name.into(),
                state: CellState::Running,
                restarts: 0,
                rights: "none".into(),
                talks_to: "none".into(),
            };
            let index = index as u8;
            app.manager(FromManager::Cell { index, cell });
        }
        app.model_connected();
        app.model(ModelEvent::Ready {
            name: "Test".into(),
            chat: 0,
            left: 100,
        });
        app.keys_lost();
        app.wifi_lost();
        app.devices_lost();
        app.devices_connected();
        app.automation_connected();
    }

    /// The cell `keys` crashes, and the manager starts it again. Its file is closed then.
    pub fn crash_keys(&mut self) {
        self.cells.remove("keys");
        let keys = Running::start(crate::keys_cell::start);
        self.cells.insert("keys", keys);
        let mut ends = connect(&mut self.cells, &mut self.channels, Some("keys"));
        self.keys = Link::new(take(&mut ends, Service::Keys));
        self.key_file = Link::new(take(&mut ends, Service::KeyFile));
        self.parts.keys.clear();
        self.app.keys_lost();
        self.read_keys();
    }

    fn read_stick(&mut self) {
        self.read_keys();
        self.read_lists();
    }

    fn read_keys(&mut self) {
        match &self.stick.keys {
            Some(file) => {
                for (data, last) in parts(file) {
                    let part = KeyFileEvent::Content { data, last };
                    self.key_file.send(&part).unwrap();
                }
            }
            None => self.key_file.send(&KeyFileEvent::Missing).unwrap(),
        }
    }

    fn read_lists(&mut self) {
        for (data, last) in parts(&self.stick.devices) {
            let part = DeviceListEvent::Content { data, last };
            self.list.send(&part).unwrap();
        }
        for (data, last) in parts(&self.stick.automation) {
            let part = DeviceListEvent::Automation { data, last };
            self.list.send(&part).unwrap();
        }
        for (data, last) in parts(&self.stick.unit) {
            let part = DeviceListEvent::Unit { data, last };
            self.list.send(&part).unwrap();
        }
    }

    /// When a cell wants to go on by itself.
    pub fn until(&self) -> Option<Duration> {
        let cells = self.cells.values();
        cells.filter_map(|running| running.cell.until).min()
    }

    /// Each cell and everybody around them does what there is to do. Returns whether there
    /// was anything.
    pub fn turn(&mut self, at: usize, sensors: &mut [Sensor]) -> bool {
        let mut is_new = false;
        for running in self.cells.values_mut() {
            running.manager.flush().unwrap();
            is_new |= running.cell.turn();
            while next!(running.manager).is_some() {}
        }
        is_new |= self.serve_keys_file();
        is_new |= self.serve_list();
        is_new |= self.serve_radio();
        is_new |= self.serve_usb(at, sensors);
        is_new |= self.serve_network(at, sensors);
        is_new | self.serve_chat()
    }

    /// Time has passed, so the screen can be another one.
    pub fn wake_chat(&mut self) {
        self.has_news = true;
    }

    fn serve_keys_file(&mut self) -> bool {
        self.key_file.flush().unwrap();
        let mut is_new = false;
        while let Some(request) = next!(self.key_file) {
            is_new = true;
            if let KeyFileRequest::Save { data, last, .. } = request {
                self.parts.keys.extend(data);
                if last {
                    self.stick.keys = Some(core::mem::take(&mut self.parts.keys));
                    self.key_file.send(&KeyFileEvent::Saved(true)).unwrap();
                }
            }
        }
        is_new
    }

    fn serve_list(&mut self) -> bool {
        self.list.flush().unwrap();
        let mut is_new = false;
        while let Some(request) = next!(self.list) {
            is_new = true;
            let (parts, stick) = (&mut self.parts, &mut self.stick);
            let (part, file, data, last, saved) = match request {
                DeviceListRequest::Save { data, last } => {
                    let saved = DeviceListEvent::Saving(Saving::Done);
                    (&mut parts.devices, &mut stick.devices, data, last, saved)
                }
                DeviceListRequest::SaveAutomation { data, last } => {
                    let saved = DeviceListEvent::SavingAutomation(Saving::Done);
                    let file = &mut stick.automation;
                    (&mut parts.automation, file, data, last, saved)
                }
                DeviceListRequest::SaveUnit { data, last } => {
                    let saved = DeviceListEvent::SavingUnit(Saving::Done);
                    (&mut parts.unit, &mut stick.unit, data, last, saved)
                }
                DeviceListRequest::ConfirmAutomation(number) => {
                    let confirmed = DeviceListEvent::AutomationConfirmed(number);
                    self.list.send(&confirmed).unwrap();
                    continue;
                }
                DeviceListRequest::Firmware { chip, start } => {
                    let (length, data) = (0, Vec::new());
                    let nothing = DeviceListEvent::Firmware {
                        chip,
                        start,
                        length,
                        data,
                    };
                    self.list.send(&nothing).unwrap();
                    continue;
                }
            };
            part.extend(data);
            if last {
                *file = core::mem::take(part);
                self.list.send(&saved).unwrap();
            }
        }
        is_new
    }

    fn serve_radio(&mut self) -> bool {
        self.radio.flush().unwrap();
        let mut is_new = false;
        while let Some(request) = next!(self.radio) {
            is_new = true;
            for event in self
                .air
                .iter_mut()
                .flat_map(|air| air.answer(request.clone()))
            {
                self.radio.send(&event).unwrap();
            }
        }
        is_new
    }

    fn serve_usb(&mut self, at: usize, sensors: &mut [Sensor]) -> bool {
        self.usb.flush().unwrap();
        let mut is_new = false;
        while let Some(request) = next!(self.usb) {
            is_new = true;
            let (SerialRequest::Open { port, .. }
            | SerialRequest::Close { port }
            | SerialRequest::Write { port, .. }
            | SerialRequest::SetLines { port, .. }) = request;
            let mut sensors = sensors.iter_mut();
            // It can be gone by now.
            let Some(sensor) = sensors.find(|one| one.cable == Some((at, port))) else {
                continue;
            };
            match request {
                SerialRequest::Open { port, .. } => {
                    sensor.is_open = true;
                    self.usb.send(&SerialEvent::Opened { port }).unwrap();
                }
                SerialRequest::Close { .. } => sensor.is_open = false,
                SerialRequest::Write { port, bytes } => {
                    assert!(sensor.is_open);
                    self.usb.send(&SerialEvent::Written { port }).unwrap();
                    let answer = sensor.device.arrived_by_cable(&bytes);
                    for part in answer.chunks(MAX_TEXT) {
                        let bytes = part.into();
                        self.usb.send(&SerialEvent::Data { port, bytes }).unwrap();
                    }
                }
                SerialRequest::SetLines { .. } => panic!("the device must not start again"),
            }
        }
        is_new
    }

    /// The lines to the devices.
    fn serve_network(&mut self, at: usize, sensors: &mut [Sensor]) -> bool {
        self.network.flush().unwrap();
        let mut is_new = false;
        for sensor in &mut *sensors {
            for (_, id) in sensor.ended.extract_if(.., |(pc, _)| *pc == at) {
                is_new = true;
                self.network.send(&ConnectionEvent::Closed { id }).unwrap();
            }
        }
        while let Some(request) = next!(self.network) {
            is_new = true;
            let mut sensors = sensors.iter_mut();
            let event = match request {
                DeviceConnectionRequest::Open { id, to } => {
                    let found = sensors.find(|one| one.is_at(to.ip()));
                    match found {
                        Some(sensor) => {
                            sensor.lines.insert((at, id), Default::default());
                            ConnectionEvent::Opened { id }
                        }
                        None => ConnectionEvent::Closed { id },
                    }
                }
                DeviceConnectionRequest::Send { id, data } => {
                    let line = (at, id);
                    let found = sensors.find(|one| one.lines.contains_key(&line));
                    let answer = found.and_then(|sensor| {
                        let place = sensor.lines.get_mut(&line)?;
                        let answer = sensor.device.arrived(place, &data);
                        if answer.is_none() {
                            sensor.lines.remove(&line);
                        }
                        answer
                    });
                    match answer {
                        Some(data) if data.is_empty() => continue,
                        Some(data) => ConnectionEvent::Data { id, data },
                        None => ConnectionEvent::Closed { id },
                    }
                }
                DeviceConnectionRequest::Close { id } => {
                    sensors.for_each(|one| _ = one.lines.remove(&(at, id)));
                    continue;
                }
            };
            self.network.send(&event).unwrap();
        }
        is_new
    }

    /// In the order of `src/main.rs` of the chat.
    fn serve_chat(&mut self) -> bool {
        if self.hangs {
            return false;
        }
        let time = now() - self.began;
        let told = self.told.len();
        self.app.tick(time);
        self.wifi.flush().unwrap();
        while let Some(event) = next!(self.wifi) {
            self.told.push(quiet(&event));
            if let WifiEvent::State { state, .. } = &event {
                self.is_in_wifi = matches!(state, WifiState::Joined { .. });
            }
            self.app.wifi(event);
        }
        self.keys.flush().unwrap();
        while let Some(event) = next!(self.keys) {
            self.told.push(format!("{event:?}"));
            self.app.keys(event);
        }
        self.devices.flush().unwrap();
        while let Some(event) = next!(self.devices) {
            self.told.push(format!("{event:?}"));
            self.heard.push(event.clone());
            self.app.device(event);
        }
        self.automation.flush().unwrap();
        while let Some(event) = next!(self.automation) {
            self.told.push(format!("{event:?}"));
            self.app.automation(event);
        }
        let mut is_new = self.told.len() > told || core::mem::take(&mut self.has_news);
        is_new |= self.apply_effects();
        if is_new {
            self.app.tick(time);
            self.app.view();
            self.app.scene_now();
            // The display copies it at once.
            self.app.window(WindowEvent::Shown);
            self.app.card_is_shown();
            self.apply_effects();
        }
        is_new
    }

    fn apply_effects(&mut self) -> bool {
        let effects = self.app.take_effects();
        let is_new = !effects.is_empty();
        for effect in effects {
            match effect {
                Effect::Devices(request) => self.devices.send(&request).unwrap(),
                Effect::Automation(request) => self.automation.send(&request).unwrap(),
                Effect::Setup(Request::Keys(request)) => self.keys.send(&request).unwrap(),
                Effect::Setup(Request::Wifi(request)) => self.wifi.send(&request).unwrap(),
                Effect::Model(request) => self.wanted.push(format!("{request:?}")),
                Effect::Views(request) => self.wanted.push(format!("{request:?}")),
                Effect::Manager(request) => self.wanted.push(format!("{request:?}")),
                Effect::Setup(Request::Settings(request)) => {
                    self.wanted.push(format!("{request:?}"));
                }
                _ => {}
            }
        }
        is_new
    }
}

/// The list of networks and the state of the card have names in them, and the chat shows
/// them. What the log says of it is in `src/main.rs` of `wifi`.
fn quiet(event: &WifiEvent) -> String {
    match event {
        WifiEvent::State { .. } => "State".into(),
        WifiEvent::Networks { .. } => "Networks".into(),
    }
}

/// What the person does and sees.
impl Pc {
    pub fn is_in_wifi(&self) -> bool {
        self.is_in_wifi
    }

    pub fn key(&mut self, usage: u8, shift: bool) {
        self.app.view();
        self.app.window(WindowEvent::Key(Key {
            usage,
            shift,
            ..Key::default()
        }));
        self.app.view();
        self.has_news = true;
    }

    /// On a keyboard for English.
    pub fn letter(&mut self, letter: char) {
        let usage = match letter {
            ':' => return self.key(0x33, true),
            ' ' => keys::SPACE,
            '\n' => keys::ENTER,
            '0' => keys::A + 35,
            '1'..='9' => keys::A + 26 + (letter as u8 - b'1'),
            letter => keys::A + (letter.to_ascii_lowercase() as u8 - b'a'),
        };
        self.key(usage, letter.is_ascii_uppercase());
    }

    /// All words on the screen, without the ends of the lines.
    pub fn sees(&mut self) -> String {
        let items = self.app.view().into_iter();
        let texts = items.filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some(text.trim().to_owned()),
            _ => None,
        });
        texts.collect::<Vec<_>>().join(" ")
    }

    /// Where the last text on the screen is that says exactly this.
    pub fn place_of(&mut self, text: &str) -> Option<(u32, u32)> {
        let items = self.app.view().into_iter();
        let places = items.filter_map(|item| match item.shape {
            Shape::Text {
                x,
                baseline,
                text: one,
                ..
            } if one.trim() == text => Some((x as u32 + 4, baseline as u32 - 4)),
            _ => None,
        });
        places.last()
    }

    pub fn click(&mut self, text: &str) {
        let place = self.place_of(text);
        let (x, y) = place.unwrap_or_else(|| panic!("{text:?} is not in: {}", self.sees()));
        for pressed in [false, true, false] {
            self.app.window(WindowEvent::Pointer { x, y, pressed });
        }
        self.has_news = true;
    }
}

/// An empty file is one part.
fn parts(file: &[u8]) -> Vec<(Vec<u8>, bool)> {
    let count = file.len().div_ceil(MAX_TEXT).max(1);
    let part = |at: usize| file.chunks(MAX_TEXT).nth(at).unwrap_or_default().to_vec();
    (0..count).map(|at| (part(at), at + 1 == count)).collect()
}
