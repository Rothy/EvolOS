//! The encrypted connections to the devices: whom to visit and when, and the
//! messages in them. Only the network cell carries the bytes.
//!
//! Few devices stay connected. With more of them than there are lines, they
//! are visited in turn, and whoever is needed comes first.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{
    PublicKey, Refusal, Reply, Request,
    frame::{self, MAX_PACKED},
};
use evolos_protocol::{ConnectionEvent, DeviceConnectionRequest};
use evolos_secure::{Call, Connection, EXTRA, Identity, Random, SECOND};
use zeroize::Zeroize;

use crate::devices::{Devices, Input};

/// The network has room for a few more, which are still ending.
pub const MOST_LINES: usize = 6;
/// Until somebody has proved to be the device.
const GREETING: Duration = Duration::from_secs(8);
/// Until a request has its answer. A person stops waiting earlier.
const ANSWER: Duration = Duration::from_secs(6);
/// A device ends a connection after 30 seconds without a request.
const PULSE: Duration = Duration::from_secs(10);
/// At least so long, a device keeps its line although others wait.
const STAY: Duration = Duration::from_secs(5);
/// Before a device that had to leave is visited again. One with sensors comes back
/// when they are due.
const REST: Duration = Duration::from_secs(60);
/// After a failure. It doubles with each further one.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LAST_PAUSE: Duration = Duration::from_secs(16);
/// So long, EvolOS tries to tell a removed device to forget its Wi-Fi. Many can be
/// removed at once, and all of them need a line.
const FAREWELL: Duration = Duration::from_secs(120);
/// Before the next try.
const AGAIN: Duration = Duration::from_secs(4);
/// How often to look for a free line.
const SOON: Duration = Duration::from_millis(250);

const MAX_SENT: usize = MAX_PACKED + EXTRA;

/// What happens next, for the network or for the list.
pub enum Step {
    Network(DeviceConnectionRequest),
    Device(Input),
}

enum State {
    Opening,
    /// Nobody has proved anything yet.
    Calling(Box<Call>),
    Open(Connection),
}

struct Line {
    id: u32,
    device: PublicKey,
    address: SocketAddr,
    state: State,
    since: Duration,
    received: Vec<u8>,
    /// Since when a request has no answer.
    asked: Option<Duration>,
    pulse: Duration,
    /// The number of the last request. The device is not in the list any more, and the
    /// line ends with the answer or when it takes too long.
    goodbye: Option<u16>,
}

struct Visit {
    device: PublicKey,
    due: Duration,
    /// When the last line ended.
    ended: Option<Duration>,
    failures: u32,
}

/// The last visit to a device that is not in the list any more.
struct Farewell {
    device: PublicKey,
    name: String,
    addresses: Vec<SocketAddr>,
    tries: usize,
    due: Duration,
    until: Duration,
}

pub struct Lines {
    random: Random,
    all: Vec<Line>,
    visits: Vec<Visit>,
    farewells: Vec<Farewell>,
    next: u32,
}

impl Lines {
    pub fn new(random: Random) -> Self {
        Lines {
            random,
            all: Vec::new(),
            visits: Vec::new(),
            farewells: Vec::new(),
            next: 0,
        }
    }

    /// The network cell is gone and has taken all lines with it.
    pub fn network_lost(&mut self, now: Duration) -> Vec<Step> {
        self.end_all(false, now)
    }

    /// The devices belong to another manager now.
    pub fn stop(&mut self, now: Duration) -> Vec<Step> {
        self.farewells.iter_mut().for_each(|one| one.until = now);
        let mut steps = self.end_all(true, now);
        self.end_farewells(now, &mut steps);
        steps
    }

    fn end_all(&mut self, close: bool, now: Duration) -> Vec<Step> {
        let ids: Vec<u32> = self.all.iter().map(|line| line.id).collect();
        let mut steps = Vec::new();
        for id in ids {
            self.end(id, close, now, &mut steps);
        }
        self.visits.iter_mut().for_each(|visit| visit.due = now);
        steps
    }

    pub fn event(&mut self, event: ConnectionEvent, me: &Identity, now: Duration) -> Vec<Step> {
        let mut steps = Vec::new();
        match event {
            ConnectionEvent::Opened { id } => {
                if let Some(line) = self.all.iter_mut().find(|line| line.id == id)
                    && matches!(line.state, State::Opening)
                {
                    match Call::new(me, &line.device.0, self.random) {
                        Ok((call, first)) => {
                            line.state = State::Calling(call.into());
                            let data = first.into();
                            let send = DeviceConnectionRequest::Send { id, data };
                            steps.push(Step::Network(send));
                        }
                        Err(_) => self.end(id, true, now, &mut steps),
                    }
                }
            }
            ConnectionEvent::Data { id, data } => {
                if let Some(line) = self.all.iter_mut().find(|line| line.id == id) {
                    line.received.extend(data);
                }
                while self.read(id, now, &mut steps) {}
            }
            ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id } => {
                self.end(id, false, now, &mut steps);
            }
            ConnectionEvent::Found(_) | ConnectionEvent::Searched => {}
        }
        steps
    }

    /// Reads the next message, if all of it is there.
    fn read(&mut self, id: u32, now: Duration, steps: &mut Vec<Step>) -> bool {
        let Some(at) = self.all.iter().position(|line| line.id == id) else {
            return false;
        };
        let line = &mut self.all[at];
        let device = line.device;
        if let State::Open(connection) = &mut line.state {
            let Some((length, rest)) = line.received.split_first_chunk::<2>() else {
                return false;
            };
            let length = usize::from(u16::from_be_bytes(*length));
            if length > MAX_SENT {
                self.end(id, true, now, steps);
                return false;
            }
            let Some(message) = rest.get(..length) else {
                return false;
            };
            let mut plain = [0; MAX_SENT];
            let frame = connection.read(message, &mut plain).ok();
            let Some(frame) = frame.and_then(frame::unpack::<Reply>) else {
                self.end(id, true, now, steps);
                return false;
            };
            line.received.drain(..2 + length);
            if let Some(number) = line.goodbye {
                let is_over = frame.number == number;
                if is_over {
                    self.end(id, true, now, steps);
                }
                return !is_over;
            }
            line.asked = None;
            // Only an answer shows that it works.
            let mut visits = self.visits.iter_mut();
            if let Some(visit) = visits.find(|visit| visit.device == device) {
                visit.failures = 0;
            }
            // The number is always readable, so the device can be told apart
            // from one that is silent.
            let reply = frame
                .content
                .unwrap_or(Reply::Refused(Refusal::OtherVersion));
            steps.push(Step::Device(Input::Reply {
                device,
                number: frame.number,
                reply: Box::new(reply),
            }));
            return true;
        }
        let Some(second) = line.received.first_chunk::<SECOND>().copied() else {
            return false;
        };
        let State::Calling(call) = core::mem::replace(&mut line.state, State::Opening) else {
            // It talks before anybody called.
            self.end(id, true, now, steps);
            return false;
        };
        let Ok(connection) = call.answered(&second) else {
            line.received.clear();
            self.refused(id, now, steps);
            return false;
        };
        line.received.drain(..SECOND);
        line.state = State::Open(connection);
        (line.since, line.pulse) = (now, now + PULSE);
        let address = line.address;
        if let Some(at) = self.farewells.iter().position(|one| one.device == device) {
            self.farewells.swap_remove(at);
            steps.extend(self.say_goodbye(device, 1, now));
            return true;
        }
        steps.push(Step::Device(Input::Connected { device, address }));
        true
    }

    /// Somebody is there, but not this device, or it no longer knows us.
    fn refused(&mut self, id: u32, now: Duration, steps: &mut Vec<Step>) {
        steps.push(Step::Network(DeviceConnectionRequest::Close { id }));
        steps.extend(self.leave(id, now, |device, _| Input::Missed {
            device,
            is_refused: true,
        }));
    }

    /// The line is over. With `close`, the network does not know it yet.
    fn end(&mut self, id: u32, close: bool, now: Duration, steps: &mut Vec<Step>) {
        if close {
            steps.push(Step::Network(DeviceConnectionRequest::Close { id }));
        }
        let step = self.leave(id, now, |device, state| match state {
            State::Open(_) => Input::Lost(device),
            // It took the call and hung up without an answer.
            State::Calling(_) => Input::Missed {
                device,
                is_refused: !close,
            },
            State::Opening => Input::Missed {
                device,
                is_refused: false,
            },
        });
        steps.extend(step);
    }

    fn leave(
        &mut self,
        id: u32,
        now: Duration,
        input: impl FnOnce(PublicKey, &State) -> Input,
    ) -> Option<Step> {
        let at = self.all.iter().position(|line| line.id == id)?;
        let line = self.all.swap_remove(at);
        if let Some(visit) = self.visits.iter_mut().find(|it| it.device == line.device) {
            let pause = FIRST_PAUSE * (1 << visit.failures.min(4));
            visit.failures += 1;
            visit.due = now + pause.min(LAST_PAUSE);
            visit.ended = Some(now);
        }
        Some(Step::Device(input(line.device, &line.state)))
    }

    pub fn send(
        &mut self,
        device: PublicKey,
        number: u16,
        request: &Request,
        now: Duration,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        let Some(line) = self.all.iter_mut().find(|line| line.device == device) else {
            return steps;
        };
        let State::Open(connection) = &mut line.state else {
            return steps;
        };
        let (mut plain, mut sent) = ([0; MAX_PACKED], [0; MAX_SENT]);
        let message = frame::pack(number, request, &mut plain)
            .and_then(|plain| connection.write(plain, &mut sent).ok());
        let id = line.id;
        // It can have a password.
        plain.zeroize();
        match message {
            Some(message) => {
                // One more request does not make a silent device answer.
                line.asked.get_or_insert(now);
                let mut data = Vec::from((message.len() as u16).to_be_bytes());
                data.extend_from_slice(message);
                let send = DeviceConnectionRequest::Send { id, data };
                steps.push(Step::Network(send));
            }
            None => self.end(id, true, now, &mut steps),
        }
        steps
    }

    /// The device left the list and forgets its Wi-Fi. The network ends a line at once
    /// and takes along what is not sent yet, so this one stays for a moment. Often there
    /// is no answer, because the device leaves the Wi-Fi.
    pub fn say_goodbye(&mut self, device: PublicKey, number: u16, now: Duration) -> Vec<Step> {
        self.visits.retain(|visit| visit.device != device);
        let mut steps = self.send(device, number, &Request::Leave, now);
        let line = self.all.iter_mut().find(|line| line.device == device);
        match line.filter(|line| matches!(line.state, State::Open(_))) {
            Some(line) => (line.goodbye, line.asked) = (Some(number), Some(now)),
            None => steps.extend(self.forget(device)),
        }
        steps
    }

    /// The device left the list while it had no line. One that is on its way stays.
    pub fn visit_once_more(
        &mut self,
        device: PublicKey,
        name: String,
        addresses: Vec<SocketAddr>,
        now: Duration,
    ) {
        self.visits.retain(|visit| visit.device != device);
        self.farewells.push(Farewell {
            device,
            name,
            addresses,
            tries: 0,
            due: now,
            until: now + FAREWELL,
        });
    }

    /// Gives up on those that nobody reached in time.
    fn end_farewells(&mut self, now: Duration, steps: &mut Vec<Step>) {
        let late: Vec<Farewell> = self
            .farewells
            .extract_if(.., |one| now >= one.until)
            .collect();
        for one in late {
            steps.extend(self.forget(one.device));
            steps.push(Step::Device(Input::KeepsWifi(one.name)));
        }
    }

    /// The device goes to another Wi-Fi. With the same address there, this line could live
    /// on, and nobody would know where it leads. It is looked for again at once.
    pub fn hang_up(&mut self, device: PublicKey, now: Duration) -> Vec<Step> {
        let mut steps = Vec::new();
        let line = self.all.iter().find(|line| line.device == device);
        if let Some(id) = line.map(|line| line.id) {
            self.end(id, true, now, &mut steps);
        }
        let mut visits = self.visits.iter_mut();
        if let Some(visit) = visits.find(|visit| visit.device == device) {
            visit.failures = 0;
        }
        steps
    }

    /// The device left the list.
    pub fn forget(&mut self, device: PublicKey) -> Vec<Step> {
        self.visits.retain(|visit| visit.device != device);
        let mut steps = Vec::new();
        self.all.retain(|line| {
            if line.device == device {
                let close = DeviceConnectionRequest::Close { id: line.id };
                steps.push(Step::Network(close));
            }
            line.device != device
        });
        steps
    }

    /// Ends what takes too long, asks for the news and opens new lines.
    pub fn go_on(&mut self, devices: &Devices, now: Duration) -> Vec<Step> {
        let mut steps = Vec::new();
        let late: Vec<u32> = self
            .all
            .iter()
            .filter(|line| match line.state {
                State::Open(_) => line.asked.is_some_and(|asked| now >= asked + ANSWER),
                _ => now >= line.since + GREETING,
            })
            .map(|line| line.id)
            .collect();
        for id in late {
            self.end(id, true, now, &mut steps);
        }
        for line in &mut self.all {
            let is_open = matches!(line.state, State::Open(_)) && line.goodbye.is_none();
            if is_open && now >= line.pulse {
                line.pulse = now + PULSE;
                steps.push(Step::Device(Input::Look(line.device)));
            }
        }
        // Somebody can have paired it again.
        self.farewells.retain(|one| !devices.knows(one.device));
        self.end_farewells(now, &mut steps);
        if self.plan_farewells(devices, now, &mut steps) {
            self.plan(devices, now, &mut steps);
        }
        steps
    }

    /// Returns whether there can be a line for others.
    fn plan_farewells(&mut self, devices: &Devices, now: Duration, steps: &mut Vec<Step>) -> bool {
        for at in 0..self.farewells.len() {
            let one = &self.farewells[at];
            let usable = usable(&one.addresses);
            let (device, address) = (one.device, usable.get(one.tries % usable.len().max(1)));
            let has_line = self.all.iter().any(|line| line.device == device);
            let Some(&address) = address.filter(|_| now >= one.due && !has_line) else {
                continue;
            };
            if self.all.len() >= MOST_LINES && !self.make_room(devices, true, now, steps) {
                return false;
            }
            let one = &mut self.farewells[at];
            (one.tries, one.due) = (one.tries + 1, now + AGAIN);
            self.open(device, address, now, steps);
        }
        true
    }

    fn open(
        &mut self,
        device: PublicKey,
        address: SocketAddr,
        now: Duration,
        steps: &mut Vec<Step>,
    ) {
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        self.all.push(Line {
            id,
            device,
            address,
            state: State::Opening,
            since: now,
            received: Vec::new(),
            asked: None,
            pulse: now,
            goodbye: None,
        });
        let open = DeviceConnectionRequest::Open { id, to: address };
        steps.push(Step::Network(open));
    }

    fn plan(&mut self, devices: &Devices, now: Duration, steps: &mut Vec<Step>) {
        for device in devices.keys() {
            if self.visits.iter().all(|visit| visit.device != device) {
                self.visits.push(Visit {
                    device,
                    due: now,
                    ended: None,
                    failures: 0,
                });
            }
        }
        let mut waiting: Vec<(bool, Duration, PublicKey)> = Vec::new();
        for visit in &self.visits {
            let is_needed = devices.is_busy(visit.device);
            let is_due = now >= visit.due
                || is_needed && visit.ended.is_none_or(|ended| now >= ended + FIRST_PAUSE);
            let has_line = self.all.iter().any(|line| line.device == visit.device);
            if is_due && !has_line && place(devices, visit).is_some() {
                waiting.push((!is_needed, visit.due, visit.device));
            }
        }
        waiting.sort_by_key(|&(is_idle, due, _)| (is_idle, due));
        for (is_idle, _, device) in waiting {
            if self.all.len() >= MOST_LINES && !self.make_room(devices, !is_idle, now, steps) {
                return;
            }
            let visit = self.visits.iter().find(|visit| visit.device == device);
            let Some(address) = visit.and_then(|visit| place(devices, visit)) else {
                continue;
            };
            self.open(device, address, now, steps);
        }
    }

    /// Ends the visit that has lasted longest, if nobody needs it.
    fn make_room(
        &mut self,
        devices: &Devices,
        for_needed: bool,
        now: Duration,
        steps: &mut Vec<Step>,
    ) -> bool {
        let can_leave = |line: &&Line| {
            matches!(line.state, State::Open(_))
                && line.goodbye.is_none()
                && now >= line.since + STAY
                && devices.can_leave(line.device, for_needed)
        };
        let oldest = self.all.iter().filter(can_leave);
        let oldest = oldest.min_by_key(|line| line.since);
        let Some((id, device)) = oldest.map(|line| (line.id, line.device)) else {
            return false;
        };
        steps.push(Step::Network(DeviceConnectionRequest::Close { id }));
        steps.extend(self.leave(id, now, |device, _| Input::Left(device)));
        // It did not fail, it only made room.
        let mut visits = self.visits.iter_mut();
        if let Some(visit) = visits.find(|visit| visit.device == device) {
            visit.failures = 0;
            let (soon, late) = (now + STAY, now + REST);
            let measures_at = devices.measures_at(device);
            visit.due = measures_at.map_or(late, |due| due.clamp(soon, late));
        }
        true
    }

    /// When [`Lines::go_on`] has something to do at the latest.
    pub fn deadline(&self, devices: &Devices, now: Duration) -> Option<Duration> {
        let lines = self.all.iter().map(|line| match line.state {
            State::Open(_) if line.goodbye.is_some() => line.asked.unwrap_or(now) + ANSWER,
            State::Open(_) => line
                .asked
                .map_or(line.pulse, |asked| line.pulse.min(asked + ANSWER)),
            _ => line.since + GREETING,
        });
        let waits = |visit: &&Visit| {
            place(devices, visit).is_some()
                && self.all.iter().all(|line| line.device != visit.device)
        };
        let visits = self.visits.iter().filter(waits).map(|visit| {
            let due = match visit.ended {
                Some(ended) if devices.is_busy(visit.device) => ended + FIRST_PAUSE,
                _ => visit.due,
            };
            // It can be due and still have to wait for a line.
            due.max(now + SOON)
        });
        let farewells = self.farewells.iter().map(|one| {
            let has_line = self.all.iter().any(|line| line.device == one.device);
            let next = if has_line { one.until } else { one.due };
            next.max(now + SOON).min(one.until)
        });
        lines.chain(visits).chain(farewells).min()
    }
}

/// Where to look for the device this time. Each failure leads to the next of
/// its addresses. The network reaches those inside the own one.
fn place(devices: &Devices, visit: &Visit) -> Option<SocketAddr> {
    let usable = usable(devices.addresses(visit.device));
    let count = usable.len().max(1);
    usable.get(visit.failures as usize % count).copied()
}

fn usable(addresses: &[SocketAddr]) -> Vec<SocketAddr> {
    let is_usable = |address: &SocketAddr| match address {
        SocketAddr::V4(_) => true,
        SocketAddr::V6(six) => six.ip().is_unicast_link_local(),
    };
    addresses.iter().copied().filter(is_usable).collect()
}
