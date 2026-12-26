//! One paired device: what it said, and what a person said about it.

use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{
    Function, Functions, Kind, MAX_NAME, PublicKey, Reply, Request, Right, Rights,
};
use evolos_protocol::{
    DeviceInfo, DeviceKind, DeviceProblem, DevicesEvent, FIRST_RIGHTS, FunctionInfo, MAX_SAID,
    MAX_TAGS, Offers, Said, Tag, add_tag,
};

use crate::saved::SavedDevice;

/// Addresses that worked, the last one first.
const MOST_ADDRESSES: usize = 4;
/// Wishes that may wait, enough to read every function twice.
const MOST_JOBS: usize = 32;
/// A person waits for the answer. A later one no longer counts.
const PATIENCE: Duration = Duration::from_secs(5);
/// If somebody has to connect to the device first.
const LONGER: Duration = Duration::from_secs(8);

/// What somebody wants from a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// What it is. Asked after connecting.
    About,
    /// Only compares the functions. Asked after connecting.
    Look,
    Read(String),
    Switch {
        function: String,
        on: bool,
        agreed: bool,
    },
    Describe(Box<Functions>),
}

struct Job {
    /// `None` if the service itself wants to know.
    id: Option<u32>,
    wish: Wish,
    deadline: Duration,
}

/// The request on its way. There is one at a time.
struct Sent {
    number: u16,
    is_look: bool,
}

struct Known {
    function: Function,
    said: Said,
    on: Option<bool>,
}

pub struct Device {
    pub key: PublicKey,
    pub name: String,
    pub rights: Rights,
    tags: Vec<Tag>,
    addresses: Vec<SocketAddr>,
    /// The functions that a person accepted.
    known: Vec<Known>,
    /// Other functions that the device reported.
    changed: Option<Functions>,
    chip: String,
    firmware: String,
    /// The last visit worked.
    is_connected: bool,
    is_refused: bool,
    /// Requests can be sent now.
    has_line: bool,
    last_contact: Option<Duration>,
    jobs: VecDeque<Job>,
    sent: Option<Sent>,
    number: u16,
}

/// What came out of a step.
#[derive(Default)]
pub struct Outcome {
    pub events: Vec<DevicesEvent>,
    pub send: Option<(u16, Request)>,
    /// What the list shows is different now.
    pub is_changed: bool,
}

impl Outcome {
    fn fail(&mut self, id: Option<u32>, problem: DeviceProblem) {
        self.events
            .extend(id.map(|id| DevicesEvent::Failed { id, problem }));
    }
}

impl Device {
    pub fn new(key: PublicKey, name: String, addresses: &[SocketAddr]) -> Self {
        let mut device = Self {
            key,
            name,
            rights: FIRST_RIGHTS,
            tags: Vec::new(),
            addresses: Vec::new(),
            known: Vec::new(),
            changed: None,
            chip: String::new(),
            firmware: String::new(),
            is_connected: false,
            is_refused: false,
            has_line: false,
            last_contact: None,
            jobs: VecDeque::new(),
            sent: None,
            number: 0,
        };
        for &address in addresses.iter().rev() {
            device.reached_at(address);
        }
        device
    }

    pub fn to_saved(&self) -> SavedDevice {
        let functions = self.known.iter();
        SavedDevice {
            key: self.key,
            name: self.name.clone(),
            rights: self.rights,
            tags: self.tags.clone(),
            addresses: self.addresses.clone(),
            functions: functions
                .map(|known| (known.function.clone(), known.said.clone()))
                .collect(),
        }
    }

    /// Its name was checked. Functions that make no sense are forgotten, and
    /// then a person has to accept what the device reports.
    pub fn from_saved(saved: SavedDevice) -> Self {
        let mut device = Self::new(saved.key, saved.name, &saved.addresses);
        device.rights = saved.rights;
        device.tag(saved.tags);
        let (functions, said): (Vec<Function>, Vec<Said>) = saved.functions.into_iter().unzip();
        if let Ok(functions) = Functions::from_slice(&functions)
            && are_possible(&functions)
        {
            device.accept(&functions);
            for (function, said) in functions.iter().zip(said) {
                device.say(&function.name, said);
            }
        }
        device
    }

    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    fn reached_at(&mut self, address: SocketAddr) {
        // The same place can be written in the form of IPv4 and of IPv6.
        let address = match address {
            SocketAddr::V6(six) if six.ip().to_ipv4_mapped().is_some() => {
                SocketAddr::new(address.ip().to_canonical(), address.port())
            }
            _ => address,
        };
        self.addresses.retain(|other| *other != address);
        self.addresses.insert(0, address);
        self.addresses.truncate(MOST_ADDRESSES);
    }

    /// Takes all of these tags or none.
    pub fn tag(&mut self, tags: Vec<Tag>) -> Outcome {
        let is_fine = tags.len() <= MAX_TAGS && tags.iter().all(Tag::is_valid);
        if is_fine {
            self.tags.clear();
            for tag in tags {
                add_tag(&mut self.tags, tag);
            }
        }
        Outcome {
            is_changed: is_fine,
            ..Outcome::default()
        }
    }

    /// Everything the view shows of it.
    pub fn show(&self) -> Vec<DevicesEvent> {
        let device = self.key;
        let mut events = Vec::from([DevicesEvent::Device(DeviceInfo {
            key: device,
            // Only these can be paired so far.
            kind: DeviceKind::Embedded,
            offers: Offers { functions: true },
            name: self.name.clone(),
            tags: self.tags.clone(),
            rights: self.rights,
            is_connected: self.is_connected,
            is_refused: self.is_refused,
            address: self.addresses.first().copied(),
            last_contact: self.last_contact,
            chip: self.chip.clone(),
            firmware: self.firmware.clone(),
            functions: self.known.len() as u8,
        })]);
        events.extend(
            self.known
                .iter()
                .enumerate()
                .map(|(index, known)| DevicesEvent::Function {
                    device,
                    index: index as u8,
                    function: FunctionInfo {
                        function: known.function.clone(),
                        said: known.said.clone(),
                        on: known.on,
                    },
                }),
        );
        events.extend(
            self.changed
                .as_ref()
                .map(|functions| DevicesEvent::Changed {
                    device,
                    functions: functions.iter().cloned().collect(),
                }),
        );
        events
    }

    pub fn connected(&mut self, address: SocketAddr, now: Duration) -> Outcome {
        // What waits for this moment stays.
        let mut outcome = if self.has_line {
            self.lost(now)
        } else {
            Outcome::default()
        };
        (self.is_connected, self.has_line) = (true, true);
        self.is_refused = false;
        self.reached_at(address);
        self.last_contact = Some(now);
        outcome.is_changed = true;
        for wish in [Wish::About, Wish::Look] {
            self.add(None, wish, now);
        }
        self.go_on(&mut outcome, now);
        outcome
    }

    pub fn lost(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome {
            is_changed: self.is_connected,
            ..Outcome::default()
        };
        (self.is_connected, self.has_line) = (false, false);
        self.forget_states();
        self.end_jobs(&mut outcome);
        self.go_on(&mut outcome, now);
        outcome
    }

    /// The visit is over, because another device needs the line.
    pub fn left(&mut self) -> Outcome {
        self.has_line = false;
        self.sent = None;
        self.forget_states();
        Outcome {
            is_changed: true,
            ..Outcome::default()
        }
    }

    /// Nobody was there, or somebody who did not prove to be this device. What
    /// waits for it goes on waiting, because one try can get lost.
    pub fn missed(&mut self, is_refused: bool) -> Outcome {
        let is_changed = self.is_connected || self.is_refused != is_refused;
        (self.is_connected, self.is_refused) = (false, is_refused);
        Outcome {
            is_changed,
            ..Outcome::default()
        }
    }

    /// Asks for the news, unless it has something to do anyway.
    pub fn look(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if self.has_line && self.jobs.is_empty() {
            self.add(None, Wish::Look, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    pub fn is_busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Nobody sees any more what happens to the pins.
    fn forget_states(&mut self) {
        self.known.iter_mut().for_each(|known| known.on = None);
    }

    fn end_jobs(&mut self, outcome: &mut Outcome) {
        let sent = self.sent.take();
        let mut is_first = true;
        for job in self.jobs.drain(..) {
            let has_left = is_first && sent.as_ref().is_some_and(|sent| !sent.is_look);
            outcome.fail(job.id, given_up(&job.wish, has_left));
            is_first = false;
        }
    }

    pub fn wish(&mut self, id: u32, wish: Wish, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if let Err(problem) = self.check(&wish) {
            outcome.fail(Some(id), problem);
        } else if self.jobs.len() >= MOST_JOBS {
            outcome.fail(Some(id), DeviceProblem::Busy);
        } else {
            self.add(Some(id), wish, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    pub fn allow(&mut self, rights: Rights, now: Duration) -> Outcome {
        let mut outcome = Outcome {
            is_changed: true,
            ..Outcome::default()
        };
        let is_new = rights.observe && !self.rights.observe;
        self.rights = rights;
        if !rights.observe {
            self.known.iter_mut().for_each(|known| known.on = None);
        }
        if is_new && self.has_line {
            self.add(None, Wish::Look, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    fn add(&mut self, id: Option<u32>, wish: Wish, now: Duration) {
        let patience = if self.has_line { PATIENCE } else { LONGER };
        self.jobs.push_back(Job {
            id,
            wish,
            deadline: now + patience,
        });
    }

    /// The fixed rules. They count when the wish arrives and once more right
    /// before it is sent.
    fn check(&self, wish: &Wish) -> Result<(), DeviceProblem> {
        let needs = |right| {
            let is_allowed = self.rights.has(right);
            is_allowed
                .then_some(())
                .ok_or(DeviceProblem::Missing(right))
        };
        match wish {
            Wish::About | Wish::Look => return Ok(()),
            Wish::Read(_) => needs(Right::Observe)?,
            Wish::Switch { .. } => needs(Right::Control)?,
            Wish::Describe(_) => needs(Right::Develop)?,
        }
        if self.changed.is_some() {
            return Err(DeviceProblem::Changed);
        }
        match wish {
            Wish::Read(name) => self.find(name).map(|_| ()),
            Wish::Switch {
                function, agreed, ..
            } => {
                let known = self.find(function)?;
                if !matches!(known.function.kind, Kind::Output { .. }) {
                    return Err(DeviceProblem::NotAnOutput);
                }
                let is_harmless = known.said.harm == evolos_protocol::Harm::Harmless;
                (is_harmless || *agreed)
                    .then_some(())
                    .ok_or(DeviceProblem::Consent)
            }
            _ => Ok(()),
        }
    }

    fn find(&self, name: &str) -> Result<&Known, DeviceProblem> {
        self.known
            .iter()
            .find(|known| is_same(&known.function.name, name))
            .ok_or(DeviceProblem::UnknownFunction)
    }

    /// Sends the next request if none is on its way.
    fn go_on(&mut self, outcome: &mut Outcome, now: Duration) {
        while self.sent.is_none() {
            let Some(job) = self.jobs.front() else {
                return;
            };
            if let Err(problem) = self.check(&job.wish) {
                outcome.fail(job.id, problem);
                self.jobs.pop_front();
                continue;
            }
            if now >= job.deadline {
                outcome.fail(job.id, given_up(&job.wish, false));
                self.jobs.pop_front();
                continue;
            }
            if !self.has_line {
                return;
            }
            let is_look = job.wish != Wish::About;
            let request = if is_look {
                Request::Functions
            } else {
                Request::About
            };
            self.send(request, is_look, outcome);
        }
    }

    fn send(&mut self, request: Request, is_look: bool, outcome: &mut Outcome) {
        self.number = self.number.wrapping_add(1);
        self.sent = Some(Sent {
            number: self.number,
            is_look,
        });
        outcome.send = Some((self.number, request));
    }

    pub fn reply(&mut self, number: u16, reply: Reply, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        // An answer that is too late belongs to nothing any more.
        let Some(sent) = self.sent.take_if(|sent| sent.number == number) else {
            return outcome;
        };
        self.last_contact = Some(now);
        if sent.is_look {
            self.looked(reply, now, &mut outcome);
        } else if let Some(job) = self.jobs.pop_front() {
            self.answered(job, reply, &mut outcome);
        }
        self.go_on(&mut outcome, now);
        outcome
    }

    /// The functions arrived that are asked for before everything else.
    fn looked(&mut self, reply: Reply, now: Duration, outcome: &mut Outcome) {
        let problem = match reply {
            Reply::Functions(functions) if are_possible(&functions) => {
                let is_same = self.is_known(&functions);
                let before = self.changed.take();
                self.changed = (!is_same).then_some(functions);
                outcome.is_changed |= self.changed != before;
                None
            }
            Reply::Refused(refusal) => Some(DeviceProblem::Refused(refusal)),
            _ => Some(DeviceProblem::Nonsense),
        };
        let Some(job) = self.jobs.pop_front() else {
            return;
        };
        // The person may have taken a right back in the meantime.
        if let Some(problem) = problem.or_else(|| self.check(&job.wish).err()) {
            return outcome.fail(job.id, problem);
        }
        if now >= job.deadline {
            return outcome.fail(job.id, given_up(&job.wish, false));
        }
        let request = match &job.wish {
            Wish::Look => return self.read_all(now),
            Wish::About => Request::About,
            // Both were found in the check, so the name is not too long.
            Wish::Read(name) => Request::Read {
                name: name.as_str().try_into().unwrap_or_default(),
            },
            Wish::Switch { function, on, .. } => Request::Switch {
                name: function.as_str().try_into().unwrap_or_default(),
                on: *on,
            },
            Wish::Describe(functions) => Request::Describe((**functions).clone()),
        };
        self.jobs.push_front(job);
        self.send(request, false, outcome);
    }

    fn read_all(&mut self, now: Duration) {
        if !self.rights.observe || self.changed.is_some() {
            return;
        }
        // A bus is neither on nor off.
        let is_bus = |known: &&Known| matches!(known.function.kind, Kind::Bus { .. });
        let known = self.known.iter().filter(|known| !is_bus(known));
        let names = known.map(|known| known.function.name.as_str());
        for name in names.map(String::from).collect::<Vec<_>>() {
            if self.jobs.len() < MOST_JOBS {
                self.add(None, Wish::Read(name), now);
            }
        }
    }

    fn answered(&mut self, job: Job, reply: Reply, outcome: &mut Outcome) {
        match (job.wish, reply) {
            (Wish::About, Reply::About(about)) => {
                self.chip = printable(&about.chip);
                self.firmware = printable(&about.firmware);
                outcome.is_changed = true;
            }
            (Wish::Read(function) | Wish::Switch { function, .. }, Reply::State { on }) => {
                self.set_state(&function, Some(on), outcome);
                let state = job.id.map(|id| DevicesEvent::State { id, on });
                outcome.events.extend(state);
            }
            (Wish::Describe(functions), Reply::Described(cautions)) => {
                self.accept(&functions);
                outcome.is_changed = true;
                let cautions = cautions.into_iter().collect();
                let described = job.id.map(|id| DevicesEvent::Described { id, cautions });
                outcome.events.extend(described);
            }
            (_, Reply::Refused(refusal)) => {
                outcome.fail(job.id, DeviceProblem::Refused(refusal));
            }
            (wish, _) => {
                self.forget_state(&wish, outcome);
                outcome.fail(job.id, DeviceProblem::Nonsense);
            }
        }
    }

    fn set_state(&mut self, name: &str, on: Option<bool>, outcome: &mut Outcome) {
        let mut all = self.known.iter_mut();
        if let Some(known) = all.find(|known| is_same(&known.function.name, name)) {
            outcome.is_changed |= known.on != on;
            known.on = on;
        }
    }

    fn forget_state(&mut self, wish: &Wish, outcome: &mut Outcome) {
        if let Wish::Read(function) | Wish::Switch { function, .. } = wish {
            self.set_state(function, None, outcome);
        }
    }

    /// Ends what took too long.
    pub fn check_time(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if self.jobs.front().is_some_and(|job| now >= job.deadline)
            && let Some(sent) = self.sent.take()
            && let Some(job) = self.jobs.pop_front()
        {
            if !sent.is_look {
                self.forget_state(&job.wish, &mut outcome);
            }
            outcome.fail(job.id, given_up(&job.wish, !sent.is_look));
        }
        self.go_on(&mut outcome, now);
        outcome
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.jobs.front().map(|job| job.deadline)
    }

    pub fn say(&mut self, name: &str, said: Said) -> bool {
        let is_fine =
            said.about.chars().count() <= MAX_SAID && !said.about.contains(char::is_control);
        let mut all = self.known.iter_mut();
        let known = all.find(|known| is_same(&known.function.name, name));
        match known {
            Some(known) if is_fine => {
                known.said = said;
                true
            }
            _ => false,
        }
    }

    /// Works only for exactly what the device reported last.
    pub fn accept_seen(&mut self, seen: &[Function], now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if self.changed.as_deref() == Some(seen)
            && let Some(functions) = self.changed.take()
        {
            self.accept(&functions);
            outcome.is_changed = true;
            if self.has_line {
                self.add(None, Wish::Look, now);
                self.go_on(&mut outcome, now);
            }
        }
        outcome
    }

    /// What a person said stays only with a function that is still the same.
    fn accept(&mut self, functions: &Functions) {
        let mut before = core::mem::take(&mut self.known);
        self.known = functions
            .iter()
            .map(|function| {
                let same = before.iter().position(|old| old.function == *function);
                let same = same.map(|index| before.swap_remove(index));
                let said = same.map(|old| old.said).unwrap_or_default();
                Known {
                    function: function.clone(),
                    said,
                    on: None,
                }
            })
            .collect();
    }

    fn is_known(&self, functions: &Functions) -> bool {
        functions
            .iter()
            .eq(self.known.iter().map(|known| &known.function))
    }

    /// Before it leaves the list.
    pub fn end(&mut self) -> Outcome {
        let mut outcome = Outcome::default();
        self.end_jobs(&mut outcome);
        outcome
    }
}

/// Only a wish that changes something can leave a doubt behind.
fn given_up(wish: &Wish, has_left: bool) -> DeviceProblem {
    match wish {
        Wish::Switch { .. } | Wish::Describe(_) if has_left => DeviceProblem::Unconfirmed,
        _ => DeviceProblem::Unreachable,
    }
}

fn is_same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// Names reach the model, so they must not look like anything else.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name.trim() == name
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
}

/// A device that was taken over can claim anything.
fn are_possible(functions: &[Function]) -> bool {
    functions.iter().enumerate().all(|(index, function)| {
        let mut earlier = functions[..index].iter();
        is_name(&function.name) && !earlier.any(|other| is_same(&other.name, &function.name))
    })
}

fn printable(text: &str) -> String {
    let is_fine = |char: &char| char.is_ascii_alphanumeric() || " .-_+".contains(*char);
    text.chars().filter(is_fine).collect()
}
