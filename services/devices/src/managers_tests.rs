//! Several EvolOS with the real encryption and a network in memory that can
//! fail, and somebody in it who wants to do harm.

mod small;

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    net::SocketAddr,
    time::Duration,
};

use evolos_device::PublicKey;
use evolos_fake_device::{FakeDevice, Place};
use evolos_protocol::{
    Announcement, ConnectionEvent, Contact, ControlEvent, ControlRequest, DeviceConnectionRequest,
    DeviceListRequest, DeviceProblem, DeviceWifiRequest, DevicesEvent, DevicesRequest,
    FIRST_ACCEPTED, JoinProblem, Joining, MAX_WISHES, ManagerInfo, PcState, Saving, ThingId,
    UNIT_PORT, UnitConnectionEvent, UnitConnectionRequest, UnitInfo, WifiName, move_devices,
};
use evolos_unit::{Follower, Part};

use crate::{
    Center, Effect,
    saved::SavedList,
    talk::{PART, WINDOW},
    tests::{address, load, output},
};
use small::SmallCells;

const STEP: Duration = Duration::from_millis(250);

pub(crate) struct Pc {
    pub center: Center,
    pub stick: Stick,
    pub is_on: bool,
    announced: Option<Announcement>,
    /// Others can call it, also if it announces nothing.
    pub listens: bool,
    /// Numbers of its lines, and who has the other end with which number.
    pub lines: BTreeMap<u32, (usize, u32)>,
    accepted: u32,
    pub events: Vec<DevicesEvent>,
    /// For the log.
    pub notes: Vec<&'static str>,
    pub log: Vec<String>,
    /// What its cell `keys` was asked.
    pub keys: Vec<DeviceWifiRequest>,
    /// What its chat says when it is asked how this computer is. `None`: it hangs, or
    /// there is none.
    pub says: Option<PcState>,
    /// Its chat takes what another manager shows it.
    pub reads: bool,
    /// How often it wanted to restart itself without its chat.
    pub restarts: usize,
    /// What its `UNIT.DAT` has, and what is still on the way there.
    pub unit_file: Vec<u8>,
    saving: Vec<u8>,
    /// What sessions need.
    pub small: SmallCells,
    /// Its clock started so much earlier than the one of the home.
    pub ahead: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum StickState {
    #[default]
    Works,
    /// The storage has tried a few times, and still does so now and then.
    Fails,
    /// It is slow, and nobody hears anything.
    Silent,
}

/// What the storage has for Automation, and what is on the stick.
#[derive(Default)]
pub(crate) struct Stick {
    pub state: StickState,
    pub written: Vec<u8>,
    pub writes: usize,
    parts: Vec<u8>,
    /// Not on the stick yet.
    content: Option<Vec<u8>>,
    has_told: bool,
    asked: Option<u32>,
}

impl Stick {
    fn request(&mut self, request: DeviceListRequest) {
        match request {
            DeviceListRequest::SaveAutomation { data, last } => {
                self.parts.extend(data);
                if last {
                    self.content = Some(core::mem::take(&mut self.parts));
                    self.has_told = false;
                }
            }
            DeviceListRequest::ConfirmAutomation(number) => {
                assert!(self.parts.is_empty(), "half a record");
                self.asked = Some(number);
            }
            _ => {}
        }
    }

    /// What the storage says now.
    fn work(&mut self) -> (Option<Saving>, Option<u32>) {
        let mut saving = None;
        match self.state {
            StickState::Works => {
                if let Some(content) = self.content.take() {
                    self.writes += usize::from(content != self.written);
                    self.written = content;
                    saving = Some(Saving::Done);
                }
            }
            StickState::Fails if self.content.is_some() && !self.has_told => {
                self.has_told = true;
                saving = Some(Saving::Fails);
            }
            StickState::Fails | StickState::Silent => {}
        }
        let is_there = self.content.is_none();
        (saving, self.asked.take_if(|_| is_there))
    }
}

pub(crate) type Lie = fn(&mut Vec<u8>);

/// How the bytes get from one manager to another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Wire {
    /// Each message at once, in two pieces.
    #[default]
    Cut,
    /// All that one step leads to, in one piece.
    Joined,
    /// Only [`Home::deliver`] brings them there.
    ByHand,
}

pub(crate) struct Home {
    pub pcs: Vec<Pc>,
    pub now: Duration,
    /// What has to happen next, and on which PC.
    waiting: VecDeque<(usize, Effect)>,
    is_following: bool,
    /// Everything that was sent, to look for secrets.
    sent: Vec<Vec<u8>>,
    /// Changes what is sent from this PC.
    pub lies: Option<(usize, Lie)>,
    /// The line breaks after so many more messages of this PC.
    pub breaks: Option<(usize, usize)>,
    /// The managers do not reach each other, but the devices.
    pub is_split: bool,
    pub wire: Wire,
    /// What this PC sends does not arrive for now, and its lines stay.
    pub stands: Option<usize>,
    /// Where bytes are on their way to: the PC, and the number that the line has there.
    pub on_way: BTreeMap<(usize, u32), Vec<u8>>,
    pub things: Vec<(FakeDevice, SocketAddr)>,
    /// Firmware on the stick of every PC, by the kind of chip.
    pub files: BTreeMap<String, Vec<u8>>,
    /// These got a message, so their cell wakes up.
    pub woken: BTreeSet<usize>,
    /// Of each PC to the devices, with the number of the line.
    sockets: BTreeMap<(usize, u32), (usize, Place)>,
}

/// Not random, but not the same twice, and the same in each run of a test. The four bytes
/// of a stamp have to be mixed well: two managers with the same one would never agree.
fn random(bytes: &mut [u8]) -> bool {
    thread_local! {
        // Clippy overlooks the `const` where the source of `std` is installed.
        #[allow(clippy::missing_const_for_thread_local)]
        static COUNT: Cell<u64> = const { Cell::new(7) };
    }
    for byte in bytes {
        // SplitMix64
        let count = COUNT.get();
        COUNT.set(count + 1);
        let mixed = count.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        *byte = (mixed ^ (mixed >> 31)) as u8;
    }
    true
}

fn place(pc: usize) -> SocketAddr {
    address(&format!("[fe80::{}]:{UNIT_PORT}", pc + 1))
}

fn pc(list: &[u8], record: &[u8], unit_file: &[u8]) -> Pc {
    let mut center = Center::new(random);
    load(&mut center, list, record);
    assert_eq!(center.unit_loaded(unit_file, true), Ok(true));
    Pc {
        center,
        stick: Stick {
            written: record.into(),
            ..Stick::default()
        },
        is_on: true,
        announced: None,
        listens: false,
        lines: BTreeMap::new(),
        accepted: FIRST_ACCEPTED,
        events: Vec::new(),
        notes: Vec::new(),
        log: Vec::new(),
        keys: Vec::new(),
        says: None,
        reads: true,
        restarts: 0,
        unit_file: unit_file.into(),
        saving: Vec::new(),
        small: SmallCells::default(),
        ahead: Duration::ZERO,
    }
}

impl Pc {
    fn can_be_called(&self) -> bool {
        self.announced.is_some() || self.listens
    }
}

impl Home {
    fn new(count: usize) -> Home {
        let mut home = Home {
            pcs: (0..count).map(|_| pc(&[], &[], &[])).collect(),
            now: Duration::ZERO,
            waiting: VecDeque::new(),
            is_following: false,
            sent: Vec::new(),
            lies: None,
            breaks: None,
            is_split: false,
            wire: Wire::Cut,
            stands: None,
            on_way: BTreeMap::new(),
            things: Vec::new(),
            files: BTreeMap::new(),
            woken: BTreeSet::new(),
            sockets: BTreeMap::new(),
        };
        for at in 0..count {
            home.start(at);
        }
        home
    }

    /// The first PC has a unit with these devices.
    pub fn with_unit(count: usize, devices: usize) -> Home {
        let mut home = Home::new(count);
        for at in 0..devices {
            let key = device(at);
            let places = [address(&format!("192.168.1.{}:48630", 10 + at % 200))];
            let name = format!("Lamp {at}");
            home.pcs[0].center.devices.add(key, &name, &places).unwrap();
        }
        home.ask(0, DevicesRequest::StartUnit("Our home".into()));
        home.pass(1);
        home
    }

    fn start(&mut self, at: usize) {
        let now = self.now_of(at);
        let effects = self.pcs[at].center.units_connected(now);
        self.follow(at, effects);
        let effects = self.pcs[at].center.chat_connected(now);
        self.follow(at, effects);
    }

    /// On the clock of this PC.
    pub fn now_of(&self, at: usize) -> Duration {
        self.now + self.pcs[at].ahead
    }

    /// What one PC sends arrives in the same order, whatever it leads to.
    pub fn follow(&mut self, at: usize, effects: Vec<Effect>) {
        self.waiting
            .extend(effects.into_iter().map(|effect| (at, effect)));
        if core::mem::replace(&mut self.is_following, true) {
            return;
        }
        while let Some((at, effect)) = self.next_effect() {
            match effect {
                Effect::Chat(DevicesEvent::AskState) => {
                    if let Some(state) = self.pcs[at].says.clone() {
                        self.ask(at, DevicesRequest::MyState(state));
                    }
                }
                Effect::Chat(event) => self.pcs[at].events.push(event),
                Effect::Note(note) => self.pcs[at].notes.push(note),
                Effect::Log(line) => self.pcs[at].log.push(line),
                Effect::Restart => self.pcs[at].restarts += 1,
                Effect::Units(request) => self.network(at, request),
                Effect::Network(request) => self.thing_network(at, request),
                Effect::Keys(request) => self.pcs[at].keys.push(request),
            }
        }
        self.is_following = false;
    }

    /// Sessions get what they need as soon as everything before it is done.
    fn next_effect(&mut self) -> Option<(usize, Effect)> {
        loop {
            if let Some(effect) = self.waiting.pop_front() {
                return Some(effect);
            }
            let is_by_hand = self.wire == Wire::ByHand;
            if !is_by_hand && let Some(&(to, line)) = self.arriving().first() {
                self.deliver(to, line, usize::MAX);
                continue;
            }
            for pc in self.pcs.iter_mut().filter(|pc| pc.is_on && pc.reads) {
                let shown = core::iter::from_fn(|| pc.center.next_shown());
                pc.events.extend(shown);
            }
            let mut all = self.pcs.iter_mut().enumerate();
            let (at, what) = all.find_map(|(at, pc)| Some((at, pc.center.next_remote()?)))?;
            self.for_remote(at, what);
        }
    }

    /// Where bytes are on their way to that can arrive now.
    pub fn arriving(&self) -> Vec<(usize, u32)> {
        let can_arrive = |(to, line): &(usize, u32)| {
            let from = self.pcs[*to].lines.get(line).map(|(from, _)| *from);
            from.is_some() && from != self.stands
        };
        self.on_way.keys().copied().filter(can_arrive).collect()
    }

    /// At most so many bytes arrive there, in one piece.
    pub fn deliver(&mut self, to: usize, line: u32, most: usize) {
        let mut data = self.on_way.remove(&(to, line)).unwrap_or_default();
        let rest = data.split_off(most.min(data.len()));
        if !rest.is_empty() {
            self.on_way.insert((to, line), rest);
        }
        self.line(to, ConnectionEvent::Data { id: line, data });
    }

    /// The chat of a PC that does not read by itself takes the next events that another
    /// manager shows it.
    pub fn take(&mut self, at: usize, most: usize) {
        let pc = &mut self.pcs[at];
        let shown = core::iter::from_fn(|| pc.center.next_shown());
        pc.events.extend(shown.take(most));
    }

    pub fn connect_things(&mut self, at: usize) {
        let now = self.now_of(at);
        let effects = self.pcs[at].center.network_connected(now);
        self.follow(at, effects);
    }

    fn thing_network(&mut self, at: usize, request: DeviceConnectionRequest) {
        let event = match request {
            DeviceConnectionRequest::Open { id, to } => {
                let Some(thing) = self.things.iter().position(|(_, place)| *place == to) else {
                    return;
                };
                self.sockets.insert((at, id), (thing, Place::default()));
                ConnectionEvent::Opened { id }
            }
            DeviceConnectionRequest::Send { id, data } => {
                let Some((thing, place)) = self.sockets.get_mut(&(at, id)) else {
                    return;
                };
                let thing = *thing;
                match self.things[thing].0.arrived(place, &data) {
                    Some(data) => {
                        self.restart_thing(at, thing, id, data);
                        return;
                    }
                    None => {
                        self.sockets.remove(&(at, id));
                        ConnectionEvent::Closed { id }
                    }
                }
            }
            DeviceConnectionRequest::Close { id } => {
                self.sockets.remove(&(at, id));
                return;
            }
        };
        self.woken.insert(at);
        let now = self.now_of(at);
        let effects = self.pcs[at].center.network(event, now);
        self.follow(at, effects);
    }

    /// Hands on the answer of a device, which can start again after it.
    fn restart_thing(&mut self, at: usize, thing: usize, id: u32, data: Vec<u8>) {
        let has_restarted = self.things[thing].0.start_if_wanted();
        let mut events = vec![(at, ConnectionEvent::Data { id, data })];
        if has_restarted {
            let gone = self.sockets.extract_if(.., |_, (of, _)| *of == thing);
            events.extend(gone.map(|((at, id), _)| (at, ConnectionEvent::Closed { id })));
        }
        for (at, event) in events {
            self.woken.insert(at);
            let now = self.now_of(at);
            let effects = self.pcs[at].center.network(event, now);
            self.follow(at, effects);
        }
    }

    /// Answers what the storage would. Returns whether it says something about what
    /// Automation has to remember.
    pub fn read_files(&mut self, at: usize) -> bool {
        while let Some(request) = self.pcs[at].center.next_save() {
            let (chip, start) = match request {
                DeviceListRequest::Firmware { chip, start } => (chip, start),
                DeviceListRequest::SaveUnit { data, last } => {
                    let pc = &mut self.pcs[at];
                    pc.saving.extend(data);
                    if last {
                        pc.unit_file = core::mem::take(&mut pc.saving);
                        pc.center.unit_saved(Saving::Done);
                    }
                    continue;
                }
                request => {
                    self.pcs[at].stick.request(request);
                    continue;
                }
            };
            let file = self.files.get(&chip).map_or(&[][..], Vec::as_slice);
            let rest = file.get(start as usize..).unwrap_or_default();
            let data = &rest[..rest.len().min(512)];
            let length = file.len() as u32;
            let center = &mut self.pcs[at].center;
            center.firmware(&chip, start, length, data);
        }
        let Pc { center, stick, .. } = &mut self.pcs[at];
        let (saving, confirmed) = stick.work();
        if let Some(saving) = saving {
            center.automation_saved(saving);
        }
        if let Some(number) = confirmed {
            center.automation_confirmed(number);
        }
        let is_new = saving.is_some() || confirmed.is_some();
        if is_new {
            self.woken.insert(at);
        }
        is_new
    }

    /// Cuts everything between the managers.
    pub fn split(&mut self) {
        self.is_split = true;
        for at in 0..self.pcs.len() {
            for id in self.pcs[at].lines.keys().copied().collect::<Vec<u32>>() {
                self.cut(at, id);
            }
        }
    }

    pub fn ask(&mut self, at: usize, request: DevicesRequest) {
        self.woken.insert(at);
        let now = self.now_of(at);
        let effects = self.pcs[at].center.chat(request, now);
        self.follow(at, effects);
    }

    fn tell(&mut self, at: usize, event: UnitConnectionEvent) {
        self.woken.insert(at);
        let now = self.now_of(at);
        let effects = self.pcs[at].center.units(event, now);
        self.follow(at, effects);
    }

    fn line(&mut self, at: usize, event: ConnectionEvent) {
        let ended = match event {
            ConnectionEvent::Closed { id } => Some(id),
            _ => None,
        };
        self.tell(at, UnitConnectionEvent::Connection(event));
        if let Some(id) = ended {
            self.small_line_ended(at, id);
        }
    }

    fn network(&mut self, at: usize, request: UnitConnectionRequest) {
        match request {
            UnitConnectionRequest::Announce(unit) => {
                self.pcs[at].announced = unit;
                self.close_if_deaf(at);
            }
            UnitConnectionRequest::Listen(listens) => {
                self.pcs[at].listens = listens;
                self.close_if_deaf(at);
            }
            UnitConnectionRequest::Find => {
                for other in (0..self.pcs.len()).filter(|other| *other != at) {
                    if let Some(unit) = self.pcs[other].announced.clone()
                        && self.pcs[other].is_on
                        && !self.is_split
                    {
                        let at_place = place(other);
                        self.tell(at, UnitConnectionEvent::Found { unit, at: at_place });
                    }
                }
                self.tell(at, UnitConnectionEvent::Searched);
            }
            UnitConnectionRequest::Open { id, to } => {
                let is_split = self.is_split;
                let other = (0..self.pcs.len()).find(|other| place(*other) == to);
                let other = other.filter(|other| {
                    let other = &self.pcs[*other];
                    other.is_on && other.can_be_called() && !is_split
                });
                let Some(other) = other else {
                    return self.line(at, ConnectionEvent::Closed { id });
                };
                let there = self.pcs[other].accepted;
                self.pcs[other].accepted += 1;
                self.pcs[at].lines.insert(id, (other, there));
                self.pcs[other].lines.insert(there, (at, id));
                let from = place(at).ip();
                self.tell(
                    other,
                    UnitConnectionEvent::CameFrom {
                        id: there,
                        at: from,
                    },
                );
                self.line(other, ConnectionEvent::Opened { id: there });
                self.line(at, ConnectionEvent::Opened { id });
            }
            UnitConnectionRequest::Send { id, mut data } => {
                assert!(data.len() <= evolos_protocol::MAX_TEXT);
                if let Some((who, lie)) = self.lies
                    && who == at
                {
                    lie(&mut data);
                }
                if let Some((who, count)) = &mut self.breaks
                    && *who == at
                {
                    if *count == 0 {
                        self.breaks = None;
                        return self.cut(at, id);
                    }
                    *count -= 1;
                }
                self.sent.push(data.clone());
                if let Some(&(other, there)) = self.pcs[at].lines.get(&id) {
                    let place = (other, there);
                    let has_others = self.on_way.contains_key(&place);
                    if self.wire != Wire::Cut || self.stands == Some(at) || has_others {
                        self.on_way.entry(place).or_default().extend(data);
                        return;
                    }
                    // Networks cut messages wherever they like.
                    let half = data.split_off(data.len() / 2);
                    for data in [data, half] {
                        self.line(other, ConnectionEvent::Data { id: there, data });
                    }
                }
            }
            UnitConnectionRequest::Close { id } => {
                self.pcs[at].small.forget(id);
                if let Some((other, there)) = self.pcs[at].lines.remove(&id) {
                    self.pcs[other].lines.remove(&there);
                    self.on_way.remove(&(at, id));
                    // What was said before still arrives, unless the way there stands still.
                    let data = self.on_way.remove(&(other, there));
                    if let Some(data) = data.filter(|_| self.stands != Some(at)) {
                        self.line(other, ConnectionEvent::Data { id: there, data });
                    }
                    self.line(other, ConnectionEvent::Closed { id: there });
                }
            }
            UnitConnectionRequest::Pass { id } => self.hand_over(at, id),
        }
    }

    /// What others opened ends when nobody can call it any more.
    fn close_if_deaf(&mut self, at: usize) {
        if self.pcs[at].can_be_called() {
            return;
        }
        let lines: Vec<u32> = self.pcs[at].lines.keys().copied().collect();
        let is_unit = |id: &u32| *id >= FIRST_ACCEPTED && !self.pcs[at].small.has_line(*id);
        let lines: Vec<u32> = lines.into_iter().filter(is_unit).collect();
        for id in lines {
            self.cut(at, id);
        }
    }

    /// The network ends a line for both.
    pub fn cut(&mut self, at: usize, id: u32) {
        if let Some((other, there)) = self.pcs[at].lines.remove(&id) {
            self.pcs[other].lines.remove(&there);
            self.on_way.remove(&(at, id));
            self.on_way.remove(&(other, there));
            self.line(other, ConnectionEvent::Closed { id: there });
            self.line(at, ConnectionEvent::Closed { id });
        }
    }

    pub fn pass(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        while self.now < end {
            self.now += STEP;
            for at in 0..self.pcs.len() {
                if self.pcs[at].is_on {
                    self.wake(at);
                }
            }
            self.go_on_desks();
        }
    }

    /// The cell of this PC wakes up once.
    pub fn wake(&mut self, at: usize) {
        let now = self.now_of(at);
        let effects = self.pcs[at].center.go_on(now);
        self.follow(at, effects);
        self.read_files(at);
    }

    /// A cell does not sleep while its desk has something to do.
    fn go_on_desks(&mut self) {
        for _ in 0..10_000 {
            let mut pcs = self.pcs.iter().enumerate();
            let is_due = |at: usize, pc: &Pc| pc.is_on && pc.center.is_desk_due(self.now_of(at));
            let Some((at, _)) = pcs.find(|(at, pc)| is_due(*at, pc)) else {
                return;
            };
            let now = self.now_of(at);
            let effects = self.pcs[at].center.go_on_desk(now);
            self.follow(at, effects);
        }
        panic!("a desk never sleeps");
    }

    /// Like [`Home::pass`] for the first PC, with an Automation that always wants to
    /// switch this again as soon as it has an answer. An answer of the device takes
    /// time, so there are at most 400 in a second.
    pub fn pass_with_busy_automation(&mut self, seconds: u64, thing: &ThingId) {
        let end = self.now + Duration::from_secs(seconds);
        let mut open = 0;
        let mut on = false;
        let mut waiting = VecDeque::from(self.pcs[0].center.control_connected());
        while self.now < end {
            self.now += STEP;
            waiting.extend(self.pcs[0].center.go_on(self.now));
            self.read_files(0);
            let mut answers = 0;
            while answers < 100 {
                let center = &mut self.pcs[0].center;
                while let Some(event) = center.next_control() {
                    let is_end = matches!(
                        event,
                        ControlEvent::Switched { .. } | ControlEvent::Failed { .. }
                    );
                    open -= usize::from(is_end);
                }
                while open < MAX_WISHES && center.hears_control() {
                    on = !on;
                    open += 1;
                    let thing = thing.clone();
                    let wish = ControlRequest::Switch { id: 1, thing, on };
                    waiting.extend(center.control(wish, self.now));
                }
                let Some(effect) = waiting.pop_front() else {
                    break;
                };
                let Effect::Network(DeviceConnectionRequest::Send { id, data }) = effect else {
                    self.follow(0, vec![effect]);
                    continue;
                };
                let Some((of, place)) = self.sockets.get_mut(&(0, id)) else {
                    continue;
                };
                answers += 1;
                let of = *of;
                if let Some(data) = self.things[of].0.arrived(place, &data) {
                    let has_restarted = self.things[of].0.start_if_wanted();
                    let event = ConnectionEvent::Data { id, data };
                    waiting.extend(self.pcs[0].center.network(event, self.now));
                    if has_restarted {
                        self.sockets.remove(&(0, id));
                        let event = ConnectionEvent::Closed { id };
                        waiting.extend(self.pcs[0].center.network(event, self.now));
                    }
                }
            }
        }
    }

    pub fn switch_off(&mut self, at: usize) {
        for id in self.pcs[at].lines.keys().copied().collect::<Vec<u32>>() {
            if let Some((other, there)) = self.pcs[at].lines.remove(&id) {
                self.pcs[other].lines.remove(&there);
                self.on_way.remove(&(at, id));
                self.on_way.remove(&(other, there));
                self.line(other, ConnectionEvent::Closed { id: there });
            }
        }
        self.pcs[at].is_on = false;
        self.pcs[at].small = SmallCells::default();
    }

    /// With what is on its stick.
    pub fn switch_on(&mut self, at: usize) {
        let list = self.pcs[at].center.devices.save();
        self.switch_on_with(at, &list);
    }

    pub fn switch_on_with(&mut self, at: usize, list: &[u8]) {
        let record = self.record(at);
        self.switch_on_from(at, list, &record);
    }

    /// What the stick has for Automation.
    pub fn record(&self, at: usize) -> Vec<u8> {
        let record = self.pcs[at].center.devices.seat().follower();
        record.map(Follower::write).unwrap_or_default()
    }

    /// With all files of its stick.
    pub fn switch_on_from(&mut self, at: usize, list: &[u8], record: &[u8]) {
        self.pcs[at] = Pc {
            ahead: self.pcs[at].ahead,
            ..pc(list, record, &self.pcs[at].unit_file)
        };
        self.start(at);
    }

    /// Its stick has the list, but nothing can be read or saved for Automation.
    pub fn switch_on_without_record(&mut self, at: usize) {
        let list = self.pcs[at].center.devices.save();
        let mut center = Center::new(random);
        assert_eq!(center.loaded(&list, true), Ok(true));
        center.automation_saved(Saving::Fails);
        self.pcs[at] = Pc {
            center,
            ..pc(&[], &[], &[])
        };
        self.start(at);
    }

    /// The device has no power any more, or moves to this address.
    pub fn move_thing(&mut self, thing: usize, to: Option<SocketAddr>) {
        let nowhere = SocketAddr::from(([0, 0, 0, 0], thing as u16));
        self.things[thing].1 = to.unwrap_or(nowhere);
        let gone = self.sockets.extract_if(.., |_, (of, _)| *of == thing);
        let gone: Vec<(usize, u32)> = gone.map(|(line, _)| line).collect();
        for (at, id) in gone {
            let event = ConnectionEvent::Closed { id };
            let now = self.now_of(at);
            let effects = self.pcs[at].center.network(event, now);
            self.follow(at, effects);
        }
    }

    fn joining(&mut self, at: usize) -> Vec<Joining> {
        let events = self.pcs[at]
            .events
            .extract_if(.., |event| matches!(event, DevicesEvent::Joining(_)));
        let joining = events.map(|event| match event {
            DevicesEvent::Joining(joining) => joining,
            _ => unreachable!(),
        });
        joining.collect()
    }

    fn unit(&mut self, at: usize) -> Option<UnitInfo> {
        match self.pcs[at].center.devices.show_unit() {
            DevicesEvent::Unit(unit) => unit,
            other => panic!("{other:?}"),
        }
    }

    pub fn manager(&mut self, at: usize, who: usize) -> Option<ManagerInfo> {
        let key = self.pcs[who].center.own_key().unwrap();
        let unit = self.unit(at)?;
        unit.managers.into_iter().find(|one| one.key == key)
    }

    fn id(&self) -> [u8; 16] {
        self.pcs[0].announced.as_ref().expect("a unit").id
    }

    /// Finds the unit and calls it. Returns the digits on both screens.
    fn meet(&mut self, who: usize, name: &str) -> (u32, u32) {
        self.ask(0, DevicesRequest::AllowJoin(name.into()));
        assert_eq!(self.joining(0), [Joining::Allowed]);
        self.ask(who, DevicesRequest::FindUnits);
        let id = self.id();
        self.ask(who, DevicesRequest::JoinUnit(id));
        let (there, here) = (self.joining(0), self.joining(who));
        let [Joining::Connecting, Joining::Digits(there)] = there[..] else {
            panic!("{there:?}");
        };
        let [Joining::Connecting, Joining::Digits(here)] = here[..] else {
            panic!("{here:?}");
        };
        (there, here)
    }

    pub fn join(&mut self, who: usize, name: &str) {
        let (there, here) = self.meet(who, name);
        assert_eq!(there, here);
        self.ask(0, DevicesRequest::SameDigits);
        self.ask(who, DevicesRequest::SameDigits);
        self.pass(1);
        assert_eq!(self.joining(0).last(), Some(&Joining::Joined));
        assert_eq!(self.joining(who).last(), Some(&Joining::Joined));
    }

    pub fn names(&self, at: usize) -> Vec<(PublicKey, String)> {
        self.pcs[at].center.devices.names()
    }

    fn assert_same(&self, who: usize) {
        assert_eq!(self.names(0), self.names(who));
        let version = |at: usize| self.pcs[at].center.devices.unit().cloned();
        assert!(version(0).is_some());
        assert_eq!(version(0), version(who));
    }
}

pub(crate) fn device(at: usize) -> PublicKey {
    let mut key = [9; 32];
    key[..8].copy_from_slice(&(at as u64 + 1).to_be_bytes());
    PublicKey(key)
}

#[test]
fn another_evolos_finds_the_unit_and_gets_everything() {
    let mut home = Home::with_unit(2, 3);
    home.ask(1, DevicesRequest::FindUnits);
    let id = home.id();
    let found = DevicesEvent::UnitFound {
        id,
        name: "Our home".into(),
    };
    let last = &home.pcs[1].events[home.pcs[1].events.len() - 2..];
    assert_eq!(last, [found, DevicesEvent::UnitsSearched]);

    home.join(1, "Kitchen");
    home.assert_same(1);
    let kitchen = home.manager(0, 1).unwrap();
    assert_eq!(kitchen.name, "Kitchen");
    assert!(!kitchen.is_active && !kitchen.is_me && kitchen.has_all);
    assert_eq!(kitchen.contact, Contact::Connected);
    assert!(home.unit(1).unwrap().is_passive());
    assert!(!home.unit(0).unwrap().is_passive());
    let first = home.manager(1, 0).unwrap();
    assert!(first.is_active && first.contact == Contact::Connected);
    // The chat there knows all of it.
    let events = &home.pcs[1].events;
    let shown = events.iter().filter(
        |event| matches!(event, DevicesEvent::Device(info) if info.name.starts_with("Lamp")),
    );
    assert!(shown.count() >= 3);
}

#[test]
fn every_change_arrives_at_the_passive_managers() {
    let mut home = Home::with_unit(3, 2);
    home.join(1, "Kitchen");
    home.join(2, "Office");
    home.assert_same(1);
    home.assert_same(2);
    let (device, name) = (device(0), "Desk".into());
    home.ask(0, DevicesRequest::Rename { device, name });
    home.ask(0, DevicesRequest::RenameUnit("House".into()));
    let folders = DevicesRequest::Folders(["room".into()].into());
    home.ask(0, folders);
    home.pass(1);
    for who in [1, 2] {
        home.assert_same(who);
        assert_eq!(home.unit(who).unwrap().name, "House");
        assert!(home.manager(0, who).unwrap().has_all);
        let folders = DevicesEvent::Folders(["room".into()].into());
        assert!(home.pcs[who].events.contains(&folders));
    }
    home.ask(0, DevicesRequest::Remove { device });
    home.pass(1);
    assert_eq!(home.names(1).len(), 1);
    assert!(home.pcs[1].events.contains(&DevicesEvent::Removed(device)));
}

/// More than the network cell keeps for one line, so it goes in steps.
#[test]
fn a_long_list_arrives_as_a_whole() {
    let mut home = Home::with_unit(2, 500);
    let about = "A lamp at the end of the long table";
    let functions = [output("light", 8), output("second", 9)];
    for at in 0..500 {
        let devices = &mut home.pcs[0].center.devices;
        devices.know(device(at), &functions, about);
    }
    let size = home.pcs[0].center.devices.save().len();
    assert!(size > 3 * WINDOW * PART / 2, "{size}");
    home.join(1, "Kitchen");
    home.assert_same(1);
    assert_eq!(home.names(1).len(), 500);
    let devices = |at: usize| {
        let (list, _) = SavedList::read(&home.pcs[at].center.devices.save()).unwrap();
        postcard::to_allocvec(&list.devices).unwrap()
    };
    assert!(devices(0) == devices(1), "every device is the same");
}

#[test]
fn a_manager_without_a_line_to_the_active_one_changes_nothing() {
    let mut home = Home::with_unit(2, 1);
    home.join(1, "Kitchen");
    home.split();
    home.pass(1);
    let before = home.pcs[1].center.devices.save();
    let first = home.pcs[0].center.devices.save();
    let device = device(0);
    home.pcs[1].events.clear();
    for request in [
        DevicesRequest::Remove { device },
        DevicesRequest::Rename {
            device,
            name: "Other".into(),
        },
        DevicesRequest::EndUnit,
        DevicesRequest::RenameUnit("Mine".into()),
        DevicesRequest::StartUnit("Mine".into()),
        DevicesRequest::AllowJoin("Friend".into()),
        DevicesRequest::RemoveManager(home.pcs[0].center.own_key().unwrap()),
        DevicesRequest::Folders(["room".into()].into()),
    ] {
        home.ask(1, request);
    }
    let not_taken = |event: &DevicesEvent| match event {
        DevicesEvent::NotTaken { device, problem } => {
            assert_eq!(*problem, DeviceProblem::NotReached);
            Some(*device)
        }
        _ => None,
    };
    let events = home.pcs[1].events.iter();
    let not_taken: Vec<_> = events.filter_map(not_taken).collect();
    let of_device = Some(device);
    assert_eq!(not_taken, [of_device, of_device, None, None, None]);
    let function = "light".into();
    home.ask(
        1,
        DevicesRequest::Read {
            id: 5,
            device,
            function,
        },
    );
    let failed = |id, problem| DevicesEvent::Failed { id, problem };
    let network = WifiName("Garage".into());
    home.ask(
        1,
        DevicesRequest::SetWifi {
            id: 6,
            place: None,
            network: Some(network.clone()),
        },
    );
    for request in move_devices(7, &network, &[device; 30]) {
        home.ask(1, request);
    }
    for (id, problem) in [
        (5, DeviceProblem::NotReached),
        (6, DeviceProblem::NotReached),
        // This needs a password, also with a line.
        (7, DeviceProblem::Passive),
    ] {
        let events = home.pcs[1].events.iter();
        let expected = failed(id, problem);
        assert_eq!(events.filter(|event| **event == expected).count(), 1);
    }
    home.pass(20);
    assert_eq!(home.pcs[1].center.devices.save(), before);
    // Nothing of it waited for the line.
    home.is_split = false;
    home.pass(60);
    assert_eq!(home.manager(1, 0).unwrap().contact, Contact::Connected);
    assert_eq!(home.pcs[0].center.devices.save(), first);
    assert_eq!(home.pcs[1].announced, None, "nobody can call it");
}

#[test]
fn both_find_each_other_again_after_a_restart() {
    let mut home = Home::with_unit(2, 2);
    home.join(1, "Kitchen");
    for who in [0, 1] {
        home.switch_off(who);
        let (device, name) = (device(1), format!("Lamp after {who}"));
        let contact = home.manager(1 - who, who).unwrap().contact;
        assert!(matches!(contact, Contact::Lost(_)));
        home.pass(120);
        if who == 1 {
            home.ask(0, DevicesRequest::Rename { device, name });
        }
        home.switch_on(who);
        home.pass(40);
        home.assert_same(1);
        assert!(home.manager(0, 1).unwrap().has_all);
        assert_eq!(home.manager(1, 0).unwrap().contact, Contact::Connected);
    }
    assert!(home.names(1)[1].1.contains("after 1"));
}

/// The active one lost its last changes and counts the same numbers again.
#[test]
fn an_active_manager_that_forgot_something_is_still_right() {
    let mut home = Home::with_unit(2, 1);
    home.join(1, "Kitchen");
    let old = home.pcs[0].center.devices.save();
    let device = device(0);
    let rename = |name: &str| DevicesRequest::Rename {
        device,
        name: name.into(),
    };
    home.ask(0, rename("Lost"));
    home.pass(1);
    assert_eq!(home.names(1)[0].1, "Lost");
    home.switch_off(0);
    home.pcs[0] = pc(&old, &[], &home.pcs[0].unit_file);
    home.start(0);
    home.ask(0, rename("Kept"));
    home.pass(40);
    assert_eq!(home.names(1)[0].1, "Kept");
    home.assert_same(1);
}

#[test]
fn nobody_joins_without_permission_and_it_counts_once() {
    let mut home = Home::with_unit(3, 1);
    let id = home.id();
    let refused = [
        Joining::Connecting,
        Joining::Failed(JoinProblem::NotAllowed),
    ];
    home.ask(1, DevicesRequest::FindUnits);
    home.ask(1, DevicesRequest::JoinUnit(id));
    assert_eq!(home.joining(1), refused);
    assert_eq!(home.joining(0), []);

    // Somebody else is faster, but has other digits, so the person says no.
    home.meet(2, "Kitchen");
    home.ask(1, DevicesRequest::FindUnits);
    home.ask(1, DevicesRequest::JoinUnit(id));
    assert_eq!(home.joining(1), refused);
    home.ask(0, DevicesRequest::StopJoining);
    assert_eq!(
        home.joining(2),
        [Joining::Failed(JoinProblem::Stopped)],
        "also after it says that the digits are the same"
    );
    home.ask(2, DevicesRequest::JoinUnit(id));
    assert_eq!(home.joining(2), refused);
    home.pass(1);
    assert_eq!(home.unit(0).unwrap().managers.len(), 1);
    assert_eq!(home.names(1), []);
    assert_eq!(home.names(2), []);
}

#[test]
fn both_people_have_to_agree() {
    // Only on the new one: nothing arrives there.
    let mut home = Home::with_unit(2, 1);
    home.meet(1, "Kitchen");
    home.ask(1, DevicesRequest::SameDigits);
    assert_eq!(home.joining(1), [Joining::OtherScreen]);
    home.pass(5);
    assert_eq!(home.unit(1), None);
    assert_eq!(home.unit(0).unwrap().managers.len(), 1);
    home.pass(200);
    assert_eq!(
        home.joining(0),
        [Joining::Failed(JoinProblem::TimedOut)],
        "nobody waits forever"
    );
    assert!(matches!(home.joining(1)[..], [Joining::Failed(_)]));

    // Only on the active one.
    home.meet(1, "Kitchen");
    home.ask(0, DevicesRequest::SameDigits);
    assert_eq!(home.joining(0), [Joining::OtherScreen]);
    home.pass(5);
    assert_eq!(home.unit(1), None);
    assert_eq!(home.unit(0).unwrap().managers.len(), 1);
    home.ask(1, DevicesRequest::StopJoining);
    assert_eq!(home.joining(0), [Joining::Failed(JoinProblem::Stopped)]);
}

/// The new chat shows no digits. So the other side should not go on waiting for them.
#[test]
fn a_chat_that_starts_again_ends_the_joining_on_both_sides() {
    for at in [0, 1] {
        let mut home = Home::with_unit(2, 1);
        home.meet(1, "Kitchen");
        let now = home.now_of(at);
        home.pcs[at].center.chat_lost(now);
        let effects = home.pcs[at].center.chat_connected(now);
        home.follow(at, effects);
        let other = 1 - at;
        assert!(
            matches!(home.joining(other)[..], [Joining::Failed(_)]),
            "the chat of {at} started again"
        );
        home.ask(other, DevicesRequest::SameDigits);
        home.pass(5);
        assert_eq!(home.unit(1), None);
        home.joining(0);
        home.joining(1);
        home.join(1, "Kitchen");
    }
}

#[test]
fn a_permission_ends_by_itself_and_can_be_taken_back() {
    let mut home = Home::with_unit(2, 0);
    let id = home.id();
    home.ask(1, DevicesRequest::FindUnits);
    home.ask(0, DevicesRequest::AllowJoin("Kitchen".into()));
    home.ask(0, DevicesRequest::StopJoining);
    home.ask(1, DevicesRequest::JoinUnit(id));
    let not_allowed = Joining::Failed(JoinProblem::NotAllowed);
    assert_eq!(home.joining(1).last(), Some(&not_allowed));
    home.ask(0, DevicesRequest::AllowJoin("Kitchen".into()));
    home.pass(301);
    let timed_out = Joining::Failed(JoinProblem::TimedOut);
    assert_eq!(home.joining(0).last(), Some(&timed_out));
    home.ask(1, DevicesRequest::JoinUnit(id));
    assert_eq!(home.joining(1).last(), Some(&not_allowed));
}

#[test]
fn an_evolos_with_devices_or_a_unit_keeps_them() {
    let mut home = Home::with_unit(2, 1);
    let id = home.id();
    let key = device(77);
    home.pcs[1].center.devices.add(key, "Own", &[]).unwrap();
    home.ask(1, DevicesRequest::FindUnits);
    home.ask(1, DevicesRequest::JoinUnit(id));
    let not_empty = [Joining::Failed(JoinProblem::NotEmpty)];
    assert_eq!(home.joining(1), not_empty);
    home.ask(1, DevicesRequest::Remove { device: key });
    home.ask(1, DevicesRequest::StartUnit("Mine".into()));
    home.ask(1, DevicesRequest::JoinUnit(id));
    assert_eq!(home.joining(1), not_empty);
    assert_eq!(home.unit(1).unwrap().name, "Mine");
}

#[test]
fn whoever_leaves_or_is_removed_gets_nothing_more() {
    let mut home = Home::with_unit(3, 1);
    home.join(1, "Kitchen");
    home.join(2, "Office");
    home.ask(1, DevicesRequest::LeaveUnit);
    home.pass(1);
    assert_eq!(home.unit(1), None);
    assert_eq!(home.names(1), []);
    assert_eq!(home.unit(0).unwrap().managers.len(), 2);
    let key = home.pcs[1].center.own_key();
    assert!(key.is_some(), "its own key stays");

    let office = home.pcs[2].center.own_key().unwrap();
    home.ask(0, DevicesRequest::RemoveManager(office));
    home.pass(1);
    assert_eq!(home.unit(0).unwrap().managers.len(), 1);
    let name = "Later".into();
    let device = device(0);
    home.ask(0, DevicesRequest::Rename { device, name });
    home.pass(60);
    assert_eq!(home.names(2)[0].1, "Lamp 0", "only the old copy");
    assert_eq!(home.manager(2, 0).unwrap().contact, Contact::Refused);
    // Both can join again.
    home.join(1, "Kitchen");
    home.ask(2, DevicesRequest::LeaveUnit);
    home.join(2, "Office");
    home.assert_same(1);
    home.assert_same(2);
    // The active one cannot be removed.
    let active = home.pcs[0].center.own_key().unwrap();
    home.ask(0, DevicesRequest::RemoveManager(active));
    assert_eq!(home.unit(0).unwrap().managers.len(), 3);
}

#[test]
fn a_unit_has_at_most_four_managers() {
    let mut home = Home::with_unit(5, 0);
    for (who, name) in [(1, "One"), (2, "Two"), (3, "Three")] {
        home.join(who, name);
    }
    home.ask(0, DevicesRequest::AllowJoin("Four".into()));
    assert_eq!(home.joining(0), [Joining::Failed(JoinProblem::Full)]);
    home.ask(0, DevicesRequest::AllowJoin("two\nlines".into()));
    let key = home.pcs[3].center.own_key().unwrap();
    home.ask(0, DevicesRequest::RemoveManager(key));
    home.joining(0);
    home.ask(0, DevicesRequest::AllowJoin("two\nlines".into()));
    assert_eq!(home.joining(0), [Joining::Failed(JoinProblem::Name)]);
}

#[test]
fn ending_the_unit_ends_the_lines() {
    let mut home = Home::with_unit(2, 1);
    home.join(1, "Kitchen");
    home.ask(0, DevicesRequest::EndUnit);
    home.pass(1);
    assert_eq!(home.pcs[0].announced, None);
    assert!(home.pcs[0].lines.is_empty());
    assert_eq!(home.names(0).len(), 1, "the devices stay");
    let contact = home.manager(1, 0).unwrap().contact;
    assert!(matches!(contact, Contact::Lost(_)));
}

#[test]
fn no_secret_leaves_the_active_manager() {
    let mut home = Home::with_unit(2, 1);
    home.join(1, "Kitchen");
    let secret = home.pcs[0].center.devices.private_key().unwrap();
    let is_in = |data: &[u8], part: &[u8]| data.windows(part.len()).any(|one| one == part);
    assert!(home.sent.len() > 5);
    for data in &home.sent {
        assert!(!is_in(data, &secret));
        assert!(!is_in(data, b"Lamp") && !is_in(data, b"Kitchen"));
    }
    // Not even encrypted: the copy does not have it.
    let copy = home.pcs[1].center.devices.save();
    assert!(!is_in(&copy, &secret));
    assert_ne!(home.pcs[1].center.own_key(), home.pcs[0].center.own_key());
}

#[test]
fn whoever_changes_messages_ends_the_line_and_nothing_else() {
    let mut home = Home::with_unit(2, 1);
    home.lies = Some((0, |data| {
        let last = data.len() - 1;
        data[last] ^= 1;
    }));
    let id = home.id();
    home.ask(0, DevicesRequest::AllowJoin("Kitchen".into()));
    home.ask(1, DevicesRequest::FindUnits);
    home.ask(1, DevicesRequest::JoinUnit(id));
    let nonsense = Joining::Failed(JoinProblem::Nonsense);
    assert_eq!(home.joining(1).last(), Some(&nonsense));
    assert_eq!(home.unit(1), None);
    home.lies = None;
    home.joining(0);
    home.join(1, "Kitchen");
    home.lies = Some((0, |data| data[0] = 0xFF));
    let (device, name) = (device(0), "New".into());
    home.ask(0, DevicesRequest::Rename { device, name });
    home.pass(5);
    assert_eq!(home.names(1)[0].1, "Lamp 0");
    home.lies = None;
    home.pass(40);
    home.assert_same(1);
}

/// Another EvolOS says that it is this unit, with the same number.
#[test]
fn a_false_unit_gets_nobody() {
    let mut home = Home::with_unit(3, 1);
    home.join(1, "Kitchen");
    let real = home.pcs[0].announced.clone().unwrap();
    home.switch_off(0);
    home.ask(2, DevicesRequest::StartUnit("Our home".into()));
    home.pass(1);
    home.pcs[2].announced = Some(real);
    let before = home.pcs[1].center.devices.save();
    home.pass(100);
    assert_eq!(home.pcs[1].center.devices.save(), before);
    assert!(home.manager(1, 0).unwrap().contact != Contact::Connected);
    home.pcs[0].is_on = true;
    home.switch_on(0);
    home.pass(150);
    assert_eq!(home.manager(1, 0).unwrap().contact, Contact::Connected);
}

#[test]
fn a_stranger_who_sends_anything_does_no_harm() {
    let mut home = Home::with_unit(2, 1);
    let before = home.pcs[0].center.devices.save();
    home.ask(0, DevicesRequest::AllowJoin("Kitchen".into()));
    let messages: [&[u8]; 6] = [
        &[0, 0],
        &[0, 1, 9],
        &[0, 1, 1],
        &[0, 3, 2, 0, 0],
        &[0xFF, 0xFF, 1],
        &[0; 700],
    ];
    for (id, data) in (FIRST_ACCEPTED + 100..).zip(messages) {
        home.line(0, ConnectionEvent::Opened { id });
        let data = data.into();
        home.line(0, ConnectionEvent::Data { id, data });
    }
    // These say nothing at all, and there are many of them.
    for id in FIRST_ACCEPTED + 200..FIRST_ACCEPTED + 300 {
        home.line(0, ConnectionEvent::Opened { id });
    }
    home.pass(30);
    home.joining(0);
    assert_eq!(home.pcs[0].center.devices.save(), before);
    home.join(1, "Kitchen");
}

#[test]
fn without_a_network_a_search_ends_at_once() {
    let mut home = Home::new(1);
    home.pcs[0].events.clear();
    let effects = home.pcs[0].center.units_lost(home.now);
    home.follow(0, effects);
    home.ask(0, DevicesRequest::FindUnits);
    assert_eq!(home.pcs[0].events, [DevicesEvent::UnitsSearched]);
}

#[test]
fn whoever_never_gets_the_list_asks_less_and_less_often() {
    let mut home = Home::with_unit(2, 20);
    home.join(1, "Kitchen");
    home.lies = Some((0, |data| {
        if data.len() > 300 {
            data[250] ^= 1;
        }
    }));
    let (device, name) = (device(0), "New".into());
    home.ask(0, DevicesRequest::Rename { device, name });
    let before = home.pcs[0].accepted;
    home.pass(300);
    let count = home.pcs[0].accepted - before;
    assert!((5..=15).contains(&count), "{count}");
    home.lies = None;
    home.pass(60);
    home.assert_same(1);
}
