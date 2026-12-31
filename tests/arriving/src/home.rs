//! The home around the computers: cables, the network between them, and time.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use evolos_wifi::fake::Air;

use crate::{
    Announcement, ConnectionEvent, FIRST_ACCEPTED, SerialEvent, Service, UNIT_PORT,
    UnitConnectionEvent, UnitConnectionRequest,
    kernel::{boot, kernel},
    now,
    pc::{Pc, Stick},
    sensor::{Around, Sensor},
};

/// So long, a person looks at what is new on the screen.
const LOOK: Duration = Duration::from_millis(1000);
const STEP: Duration = Duration::from_millis(250);

type Events = Vec<(usize, UnitConnectionEvent)>;

/// Carries between the computers.
#[derive(Default)]
struct Net {
    /// Both ends of each line: which computer, and the number there.
    lines: Vec<[(usize, u32); 2]>,
    accepted: u32,
    announced: Vec<(usize, Announcement)>,
    /// No computer reaches another one.
    is_cut: bool,
}

fn at(pc: usize) -> SocketAddr {
    let address = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10 + pc as u8));
    SocketAddr::new(address, UNIT_PORT)
}

impl Net {
    fn other_end(&self, end: (usize, u32)) -> Option<(usize, u32)> {
        let lines = self.lines.iter();
        let mut others = lines.filter_map(|&[one, other]| match end {
            end if end == one => Some(other),
            end if end == other => Some(one),
            _ => None,
        });
        others.next()
    }

    /// Returns who hears what.
    fn request(&mut self, who: usize, request: UnitConnectionRequest) -> Events {
        let line = UnitConnectionEvent::Connection;
        let mut events = Vec::new();
        match request {
            UnitConnectionRequest::Announce(unit) => {
                self.announced.retain(|(one, _)| *one != who);
                self.announced.extend(unit.map(|unit| (who, unit)));
            }
            UnitConnectionRequest::Find => {
                for (one, unit) in &self.announced {
                    if *one != who && !self.is_cut {
                        let (unit, at) = (unit.clone(), at(*one));
                        events.push((who, UnitConnectionEvent::Found { unit, at }));
                    }
                }
                events.push((who, UnitConnectionEvent::Searched));
            }
            UnitConnectionRequest::Open { id, .. } if self.is_cut => {
                events.push((who, line(ConnectionEvent::Closed { id })));
            }
            UnitConnectionRequest::Open { id, to } => {
                let there = FIRST_ACCEPTED + self.accepted;
                self.accepted += 1;
                let IpAddr::V4(address) = to.ip() else {
                    panic!("there is only the old internet here");
                };
                let other = usize::from(address.octets()[3] - 10);
                self.lines.push([(who, id), (other, there)]);
                let came = UnitConnectionEvent::CameFrom {
                    id: there,
                    at: at(who).ip(),
                };
                events.push((other, came));
                events.push((other, line(ConnectionEvent::Opened { id: there })));
                events.push((who, line(ConnectionEvent::Opened { id })));
            }
            UnitConnectionRequest::Send { id, data } => {
                if let Some((other, id)) = self.other_end((who, id)) {
                    events.push((other, line(ConnectionEvent::Data { id, data })));
                }
            }
            UnitConnectionRequest::Close { id } => {
                if let Some((other, there)) = self.other_end((who, id)) {
                    self.lines.retain(|ends| !ends.contains(&(who, id)));
                    let closed = ConnectionEvent::Closed { id: there };
                    events.push((other, line(closed)));
                }
            }
            UnitConnectionRequest::Listen(_) | UnitConnectionRequest::Pass { .. } => {}
        }
        events
    }

    fn cut(&mut self) -> Events {
        self.is_cut = true;
        let ends = self.lines.drain(..).flatten();
        let closed = ends.map(|(who, id)| {
            let closed = ConnectionEvent::Closed { id };
            (who, UnitConnectionEvent::Connection(closed))
        });
        closed.collect()
    }
}

pub struct Home {
    pub pcs: Vec<Pc>,
    /// The computer in front of which the person sits.
    pub seat: usize,
    pub sensors: Vec<Sensor>,
    /// What the sensors find.
    pub around: Around,
    net: Net,
    /// Of all computers, also before they started again.
    channels: BTreeMap<u32, (Service, &'static str)>,
    /// No port gets the number of an old one.
    ports: u32,
    /// Somebody pulls out this one after so many more rounds.
    pub pull_after: Option<(usize, usize)>,
    /// The line between the computers ends after so many more rounds.
    pub cut_after: Option<usize>,
}

impl Home {
    pub fn new(stick: Stick, air: Option<Air>, around: Around) -> Home {
        boot();
        let pc = Pc::start(stick, air);
        let mut home = Home {
            channels: pc.channels.clone(),
            pcs: vec![pc],
            seat: 0,
            sensors: Vec::new(),
            around,
            net: Net::default(),
            ports: 0,
            pull_after: None,
            cut_after: None,
        };
        home.settle();
        home
    }

    pub fn pc(&mut self) -> &mut Pc {
        &mut self.pcs[self.seat]
    }

    /// One round for everybody. Returns whether there was anything to do.
    pub fn turn(&mut self) -> bool {
        let mut is_new = false;
        match self.pull_after {
            Some((0, sensor)) => {
                self.pull_after = None;
                self.pull(sensor);
                is_new = true;
            }
            Some((rounds, sensor)) => self.pull_after = Some((rounds - 1, sensor)),
            None => {}
        }
        match self.cut_after {
            Some(0) => {
                self.cut_after = None;
                self.end_lines();
                is_new = true;
            }
            Some(rounds) => self.cut_after = Some(rounds - 1),
            None => {}
        }
        for at in 0..self.pcs.len() {
            let pc = &mut self.pcs[at];
            is_new |= pc.turn(at, &mut self.sensors);
            pc.units.flush().unwrap();
            while let Some((request, _)) = self.pcs[at].units.receive().unwrap() {
                is_new = true;
                for (to, event) in self.net.request(at, request) {
                    self.pcs[to].units.send(&event).unwrap();
                }
            }
        }
        is_new
    }

    /// Until nobody has anything to do any more.
    #[track_caller]
    pub fn settle(&mut self) {
        for _ in 0..5000 {
            if !self.turn() {
                return;
            }
        }
        panic!("it never rests");
    }

    /// In small steps, and whoever wants to wake up in between does.
    pub fn step(&mut self) {
        let end = now() + STEP;
        loop {
            let wakes = self.pcs.iter().filter_map(Pc::until);
            let next = wakes.filter(|&at| at > now()).min();
            let next = next.unwrap_or(end).min(end);
            let passed = next - now();
            kernel(|kernel| kernel.now = next);
            for sensor in &mut self.sensors {
                sensor.go_on(passed, &self.around);
            }
            self.pcs.iter_mut().for_each(Pc::wake_chat);
            self.settle();
            if next >= end {
                return;
            }
        }
    }

    pub fn pass(&mut self, time: Duration) {
        let end = now() + time;
        while now() < end {
            self.step();
        }
    }

    /// Returns whether it came.
    pub fn wait(&mut self, seconds: u64, mut is_there: impl FnMut(&mut Home) -> bool) -> bool {
        let end = now() + Duration::from_secs(seconds);
        while now() < end {
            if is_there(self) {
                return true;
            }
            self.step();
        }
        is_there(self)
    }

    /// Until these words are on the screen of a computer.
    #[track_caller]
    pub fn wait_at(&mut self, pc: usize, text: &str, seconds: u64) {
        if !self.wait(seconds, |home| home.pcs[pc].sees().contains(text)) {
            let log = kernel(|kernel| kernel.log.clone());
            let sees = self.pcs[pc].sees();
            panic!("{text:?} does not come: {sees}\n{log:#?}");
        }
    }

    #[track_caller]
    pub fn wait_for(&mut self, text: &str, seconds: u64) {
        self.wait_at(self.seat, text, seconds);
    }

    #[track_caller]
    pub fn never_says(&mut self, text: &str) {
        let sees = self.pc().sees();
        assert!(!sees.contains(text), "{text:?} is in: {sees}");
    }

    /// Reads what is there, and then clicks.
    #[track_caller]
    pub fn click(&mut self, text: &str) {
        self.wait_for(text, 5);
        self.pass(LOOK);
        self.pc().click(text);
        self.settle();
    }

    /// Reads what is there, and then types.
    pub fn types(&mut self, text: &str) {
        self.pass(LOOK);
        for letter in text.chars() {
            self.pc().letter(letter);
            self.settle();
        }
    }

    pub fn add(&mut self, sensor: Sensor) -> usize {
        self.sensors.push(sensor);
        self.sensors.len() - 1
    }

    /// A device goes into a new port of this computer. Returns its number.
    pub fn plug(&mut self, pc: usize, sensor: usize) -> u32 {
        self.plug_beside(pc, sensor, false)
    }

    pub fn plug_beside(&mut self, pc: usize, sensor: usize, keyboard: bool) -> u32 {
        self.ports += 1;
        let port = self.ports;
        self.sensors[sensor].cable = Some((pc, port));
        self.sensors[sensor].power(true);
        let found = SerialEvent::Found {
            port,
            vendor: 0x303A,
            product: 0x1001,
            name: "USB serial".into(),
        };
        self.pcs[pc].usb.send(&found).unwrap();
        if keyboard {
            let beside = SerialEvent::BesideInput { port };
            self.pcs[pc].usb.send(&beside).unwrap();
        }
        port
    }

    /// Its power goes with it, until something else gives it some.
    pub fn pull(&mut self, sensor: usize) {
        let (pc, port) = self.sensors[sensor].cable.take().unwrap();
        self.sensors[sensor].power(false);
        self.pcs[pc].usb.send(&SerialEvent::Gone { port }).unwrap();
    }

    /// Its power comes from somewhere else now, for example from a socket in the garage.
    pub fn hang_up(&mut self, sensor: usize) {
        self.pull(sensor);
        self.pass(Duration::from_secs(5));
        self.sensors[sensor].power(true);
    }

    /// The cell `keys` crashes and starts again.
    pub fn crash_keys(&mut self) {
        self.pcs[0].crash_keys();
        self.channels.extend(&self.pcs[0].channels);
        self.settle();
    }

    /// Everything this computer knows is gone, except its stick.
    pub fn restart(&mut self) {
        let mut old = self.pcs.remove(0);
        let (stick, air) = (old.stick.clone(), old.air.take());
        drop(old);
        self.net = Net::default();
        let pc = Pc::start(stick, air);
        self.channels.extend(&pc.channels);
        self.pcs.insert(0, pc);
        for sensor in &mut self.sensors {
            sensor.lines.clear();
            sensor.ended.clear();
        }
        self.settle();
    }

    /// The computers do not reach each other any more. The devices do not notice it.
    pub fn cut_lines(&mut self) {
        self.end_lines();
        self.settle();
    }

    fn end_lines(&mut self) {
        for (to, event) in self.net.cut() {
            self.pcs[to].units.send(&event).unwrap();
        }
    }

    /// They reach each other again, and find that out by themselves.
    pub fn mend_lines(&mut self) {
        self.net.is_cut = false;
    }

    /// Another computer in the same home, without Wi-Fi.
    pub fn second(&mut self, stick: Stick) {
        let pc = Pc::start(stick, None);
        self.channels.extend(&pc.channels);
        self.pcs.push(pc);
        self.settle();
    }

    /// Which cells sent a message with these words in it so far, and for which service.
    /// `None` is the channel to the manager of the cells.
    pub fn senders_of(&self, words: &str) -> BTreeSet<(Option<String>, &'static str)> {
        kernel(|kernel| {
            let sent = kernel.sent.iter().filter(|(_, data)| holds(data, words));
            let whose = sent.map(|(end, _)| match self.channels.get(end) {
                Some((service, cell)) => (Some(format!("{service:?}")), *cell),
                None => (None, ""),
            });
            whose.collect()
        })
    }
}

impl Home {
    /// How many messages like this a cell sent for a service so far, on all computers.
    pub fn count_sent(&self, of: Service, by: &str, is_like: fn(&[u8]) -> bool) -> usize {
        kernel(|kernel| {
            let sent = kernel.sent.iter().filter(|(end, data)| {
                let whose = self.channels.get(end);
                whose.is_some_and(|(service, cell)| *service == of && *cell == by) && is_like(data)
            });
            sent.count()
        })
    }
}

pub fn holds(data: &[u8], words: &str) -> bool {
    let words = words.as_bytes();
    data.windows(words.len()).any(|part| part == words)
}
