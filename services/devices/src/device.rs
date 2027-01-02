//! One paired device: what it said, and what a person said about it.

pub mod introducing;
pub mod leading;
pub mod moving;
pub mod ruling;
pub mod sensing;
pub mod things;
pub mod updating;

use alloc::{boxed::Box, collections::VecDeque, rc::Rc, string::String, vec::Vec};
use core::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use evolos_device::{
    About, Function, Functions, Kind, Link, MAX_NAME, Managers, Name, NetworkStatus, PICTURE_PART,
    Permit, Picture, PublicKey, Refusal, Reply, Request, Right, Rights, Rules, Target, Values,
};
use evolos_protocol::{
    DeviceDetails, DeviceInfo, DeviceKind, DeviceProblem, DeviceSetup, DevicesEvent, FIRST_RIGHTS,
    FunctionInfo, Harm, MAX_SAID, MAX_TAGS, Offers, PartInfo, Said, Standing, Tag, ThingId, Update,
    Updates, add_tag, can_change_wifi,
};

use crate::{
    pairing::{places, wipe},
    saved::SavedDevice,
};
use introducing::Asking;
use leading::Lead;
use ruling::{Change, Does};
use sensing::Sensing;
use updating::{Image, Sending, part, patience};

/// Where to look for a device, the best place first: the one that worked last,
/// or a new one of IPv6.
const MOST_ADDRESSES: usize = 4;
/// Wishes that may wait, enough to read every function twice.
const MOST_JOBS: usize = 32;
/// A person waits for the answer. A later one no longer counts.
const PATIENCE: Duration = Duration::from_secs(5);
/// While its page is open.
const FRESH: Duration = Duration::from_secs(2);
/// Somebody can add a part while the page is open.
const SEARCH: Duration = Duration::from_secs(10);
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
    Network,
    /// What is on the bus.
    Search,
    /// How old the values of its parts are.
    Health,
    Measure(u8),
    /// What its screen shows, from this byte.
    Picture(u16),
    /// Whom it accepts.
    Owners,
    /// Whom it obeys.
    Managers,
    /// This EvolOS is the active manager, with this number.
    Lead(u32),
    SetManagers(Box<Managers>),
    Setup(DeviceSetup),
    /// Whether it takes this firmware, and from which byte on.
    /// And which of the signatures.
    Offer(Rc<Image>, usize),
    Part(Rc<Image>, u32),
    Install,
    /// Who may use its outputs.
    Permits,
    Permit(Permit),
    Forbid(Permit),
    /// Which outputs of others it uses.
    Targets,
    SetTarget(Box<Target>),
    RemoveTarget(Name),
    /// A person agreed that it goes to another Wi-Fi together with others.
    Move(moving::Login),
    /// What it does by itself with its outputs.
    Rules,
    /// Looks at the rule of an output first, and then goes on as one of the next two.
    KeepRule(Box<Change>),
    SetRule(Box<Change>),
    /// The output has another rule than Automation believed.
    ReadOther(String),
    /// The rule of this output counts again.
    Resume(String),
}

impl Wish {
    /// Nobody does it, so its password goes at once.
    pub fn forget(self) {
        if let Wish::Setup(DeviceSetup::Join(access)) = self {
            wipe(access);
        }
    }

    /// Whether it depends on what is connected, so that this is compared first.
    fn needs_functions(&self) -> bool {
        !matches!(
            self,
            Wish::About
                | Wish::Network
                | Wish::Owners
                | Wish::Managers
                | Wish::Lead(_)
                | Wish::SetManagers(_)
                | Wish::Search
                | Wish::Health
                | Wish::Measure(_)
                | Wish::Picture(_)
                | Wish::Setup(_)
                | Wish::Offer(..)
                | Wish::Part(..)
                | Wish::Install
                | Wish::Permits
                | Wish::Forbid(_)
                | Wish::Targets
                | Wish::SetTarget(_)
                | Wish::RemoveTarget(_)
                | Wish::Move(_)
                | Wish::Rules
                | Wish::SetRule(_)
                | Wish::ReadOther(_)
        )
    }
}

/// The page of the device is open.
struct Watch {
    due: Duration,
    search: Duration,
    /// Something arrived that the page does not show yet.
    is_new: bool,
    has_new_picture: bool,
}

/// Bytes of a picture at most, enough for 256 times 128 dots.
pub(crate) const MAX_DOTS: usize = 4096;

#[derive(Clone, PartialEq, Eq)]
struct Shown {
    width: u16,
    height: u16,
    turn: u8,
    dots: Vec<u8>,
}

impl Shown {
    fn size(&self) -> usize {
        usize::from(self.width).div_ceil(8) * usize::from(self.height)
    }
}

/// Who wants something, with their number for it. The numbers of the chat and
/// those of Automation can be the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    Chat(u32),
    Control(u32),
}

impl Asker {
    fn chat(self) -> Option<u32> {
        match self {
            Asker::Chat(id) => Some(id),
            Asker::Control(_) => None,
        }
    }
}

struct Job {
    /// `None` if the service itself wants to know.
    id: Option<Asker>,
    wish: Wish,
    deadline: Duration,
}

impl Job {
    fn is_of_automation(&self) -> bool {
        matches!(self.id, Some(Asker::Control(_)))
    }

    /// New firmware can take long, and the states must not get old meanwhile.
    fn can_wait(&self) -> bool {
        self.is_of_automation() || self.wish.is_update()
    }
}

/// The request on its way. There is one at a time.
struct Sent {
    number: u16,
    is_look: bool,
}

struct Known {
    function: Function,
    said: Said,
    /// As the page shows it: measured while somebody can see what happens.
    on: Option<bool>,
    /// The same with the time, but kept until the next visit. Only for
    /// Automation, which says how old it is.
    last: Option<(bool, Duration)>,
    /// From the same moment as `last`, and kept until the device says it anew.
    does: Option<Does>,
    /// See [`Device::was_asked`].
    was_asked: bool,
}

impl Known {
    fn forget(&mut self) {
        (self.on, self.last) = (None, None);
    }
}

pub struct Device {
    pub key: PublicKey,
    /// What Automation calls it.
    pub owner: [u8; 16],
    pub name: String,
    pub rights: Rights,
    tags: Vec<Tag>,
    addresses: Vec<SocketAddr>,
    /// The functions that a person accepted.
    known: Vec<Known>,
    /// The device has said what it can since somebody is there.
    has_looked: bool,
    /// Other functions that the device reported.
    changed: Option<Functions>,
    /// Those that it said at the cable, when a person agreed to use it.
    pub expected: Option<Vec<Function>>,
    chip: String,
    firmware: String,
    /// The last visit worked.
    is_connected: bool,
    is_refused: bool,
    /// Requests can be sent now.
    has_line: bool,
    last_contact: Option<Duration>,
    /// Where the last visit reached it.
    reached: Option<IpAddr>,
    jobs: VecDeque<Job>,
    sent: Option<Sent>,
    /// The last turn went to a wish of Automation.
    served_automation: bool,
    number: u16,
    about: Option<About>,
    network: Option<NetworkStatus>,
    /// Whom it accepts. `None` if it has not said it, or is too old for that.
    pub owners: Option<Vec<PublicKey>>,
    lead: Option<Rc<Lead>>,
    /// The device has to hear of the lead.
    claims: bool,
    standing: Standing,
    /// It has said its version since it is connected.
    knows_firmware: bool,
    parts: Vec<PartInfo>,
    picture: Option<Shown>,
    /// The next picture, until all of it is there.
    coming: Option<Shown>,
    watch: Option<Watch>,
    pub updates: Updates,
    /// What the list shows about it.
    pub update: Update,
    /// A person wants the newest firmware there.
    pub is_queued: bool,
    /// Which version was not installed there, and why.
    pub not_installed: Option<(String, DeviceProblem)>,
    /// It starts with a new firmware, so it is looked for more often.
    pub is_awaited: bool,
    sending: Option<Sending>,
    sent_firmware: Option<Result<(), DeviceProblem>>,
    asking: Asking,
    sensing: Sensing,
    /// As the device said it on this line.
    rules: Option<Rules>,
    pub wifi: moving::Wifi,
}

/// What a device answered to a wish of Automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Measured at the output.
    Is(bool),
    /// The output has the rule that was wanted, or its rule counts again.
    Ruled,
    /// It has another one than Automation believed, and nothing changed.
    OtherRule,
}

/// What came out of a step.
#[derive(Default)]
pub struct Outcome {
    pub events: Vec<DevicesEvent>,
    /// What became of wishes of Automation.
    pub control: Vec<(u32, Result<Answer, DeviceProblem>)>,
    pub send: Option<(u16, Request)>,
    /// The line has to end, because the device goes to another Wi-Fi.
    pub hangs_up: bool,
    /// What the list shows is different now.
    pub is_changed: bool,
    /// Something was measured for Automation.
    pub has_measured: bool,
    /// Its functions count now, without another request of the chat.
    pub has_accepted: bool,
    /// The device knows this EvolOS with this higher number.
    pub number: Option<u32>,
    /// The device obeys another manager.
    pub is_challenged: bool,
}

impl Outcome {
    fn fail(&mut self, id: Option<Asker>, problem: DeviceProblem) {
        match id {
            Some(Asker::Chat(id)) => self.events.push(DevicesEvent::Failed { id, problem }),
            Some(Asker::Control(number)) => self.control.push((number, Err(problem))),
            None => {}
        }
    }

    fn measured(&mut self, id: Option<Asker>, on: bool) {
        match id {
            Some(Asker::Chat(id)) => self.events.push(DevicesEvent::State { id, on }),
            Some(Asker::Control(_)) => self.answer(id, Answer::Is(on)),
            None => {}
        }
    }

    fn answer(&mut self, id: Option<Asker>, answer: Answer) {
        if let Some(Asker::Control(number)) = id {
            self.control.push((number, Ok(answer)));
        }
    }
}

impl Device {
    pub fn new(key: PublicKey, name: String, addresses: &[SocketAddr]) -> Self {
        let mut device = Self {
            key,
            owner: things::owner(&key),
            name,
            rights: FIRST_RIGHTS,
            tags: Vec::new(),
            addresses: Vec::new(),
            known: Vec::new(),
            has_looked: false,
            changed: None,
            expected: None,
            chip: String::new(),
            firmware: String::new(),
            is_connected: false,
            is_refused: false,
            has_line: false,
            last_contact: None,
            reached: None,
            jobs: VecDeque::new(),
            sent: None,
            served_automation: false,
            number: 0,
            about: None,
            network: None,
            owners: None,
            lead: None,
            claims: false,
            standing: Standing::Unknown,
            knows_firmware: false,
            parts: Vec::new(),
            picture: None,
            coming: None,
            watch: None,
            updates: Updates::default(),
            update: Update::default(),
            is_queued: false,
            not_installed: None,
            is_awaited: false,
            sending: None,
            sent_firmware: None,
            asking: Asking::default(),
            sensing: Sensing::default(),
            rules: None,
            wifi: moving::Wifi::default(),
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

    pub fn reached_at(&mut self, address: SocketAddr) {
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

    /// The device says itself where it is. A new address of IPv6 is tried next,
    /// all others only if the one that works fails. Returns whether anything is new.
    fn learn(&mut self, places: Vec<SocketAddr>) -> bool {
        let mut is_new = false;
        for place in places {
            if self.addresses.contains(&place) {
                continue;
            }
            is_new = true;
            let at = usize::from(place.is_ipv4()).min(self.addresses.len());
            self.addresses.insert(at, place);
            self.addresses.truncate(MOST_ADDRESSES);
        }
        is_new
    }

    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// Takes all of these tags or none.
    pub fn tag(&mut self, tags: Vec<Tag>) -> Outcome {
        let is_fine = are_tags(&tags);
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
            standing: self.standing,
            updates: self.updates,
            update: self.update.clone(),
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
        self.knows_firmware = false;
        self.rules = None;
        self.asking.connected();
        self.claims = self.lead.is_some();
        self.reached_at(address);
        self.reached = Some(address.ip().to_canonical());
        self.last_contact = Some(now);
        outcome.is_changed = true;
        // Its network, to learn where else it can be reached.
        for wish in [Wish::About, Wish::Look, Wish::Network] {
            if wish != Wish::Network || self.rights.observe {
                self.add(None, wish, now);
            }
        }
        self.refresh(now);
        self.go_on(&mut outcome, now);
        outcome
    }

    pub fn lost(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome {
            is_changed: self.is_connected,
            ..Outcome::default()
        };
        (self.is_connected, self.has_line) = (false, false);
        (self.picture, self.coming) = (None, None);
        self.forget_states();
        self.end_jobs(&mut outcome);
        self.stop_round();
        self.go_on(&mut outcome, now);
        outcome
    }

    /// The visit is over, because another device needs the line.
    pub fn left(&mut self) -> Outcome {
        self.has_line = false;
        self.sent = None;
        self.stop_seeing();
        self.stop_round();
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
        self.picture = None;
        self.forget_states();
        Outcome {
            is_changed,
            ..Outcome::default()
        }
    }

    /// Asks for the news, unless it has something to do anyway.
    pub fn look(&mut self, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        if self.has_line && self.jobs.iter().all(Job::can_wait) {
            self.add(None, Wish::Look, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    pub fn is_busy(&self) -> bool {
        !self.jobs.is_empty() || self.is_updating() || self.wifi.is_on_turn
    }

    /// Whether nothing is to do except for Automation, whose wishes may never end.
    fn is_idle(&self) -> bool {
        self.jobs.iter().all(Job::is_of_automation)
    }

    /// Whether a person or a model waits for it.
    pub fn has_orders(&self) -> bool {
        self.sending.is_some() || self.jobs.iter().any(|job| job.id.is_some())
    }

    /// Nobody sees any more what happens to the pins, until the next visit.
    fn stop_seeing(&mut self) {
        self.has_looked = false;
        self.known.iter_mut().for_each(|known| known.on = None);
    }

    /// Nobody knows when the next visit will be.
    fn forget_states(&mut self) {
        self.has_looked = false;
        self.known.iter_mut().for_each(Known::forget);
    }

    fn end_jobs(&mut self, outcome: &mut Outcome) {
        let sent = self.sent.take();
        let (mut is_first, mut installs) = (true, false);
        for job in core::mem::take(&mut self.jobs) {
            let has_left = is_first && sent.as_ref().is_some_and(|sent| !sent.is_look);
            if has_left && job.wish == Wish::Install {
                // It starts again at once, so the answer can get lost.
                installs = true;
            }
            self.fail(&job, given_up(&job.wish, has_left), outcome);
            is_first = false;
        }
        if installs {
            self.end_sending(Ok(()));
        }
    }

    pub fn wish(&mut self, id: u32, wish: Wish, now: Duration) -> Outcome {
        self.ask(Asker::Chat(id), wish, now)
    }

    pub fn ask(&mut self, asker: Asker, wish: Wish, now: Duration) -> Outcome {
        let id = Some(asker);
        let mut outcome = Outcome::default();
        if let Err(problem) = self.check(&wish) {
            wish.forget();
            outcome.fail(id, problem);
        } else if self.jobs.len() >= MOST_JOBS {
            wish.forget();
            outcome.fail(id, DeviceProblem::Busy);
        } else {
            self.comes_first(asker, &wish, &mut outcome);
            self.add(id, wish, now);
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
            self.known.iter_mut().for_each(Known::forget);
            self.forget_wifi();
            self.parts.clear();
            self.sensing.forget();
        }
        self.refresh(now);
        if is_new && self.has_line {
            self.add(None, Wish::Look, now);
            self.go_on(&mut outcome, now);
        }
        outcome
    }

    fn add(&mut self, id: Option<Asker>, wish: Wish, now: Duration) {
        let patience = if self.has_line {
            patience(&wish)
        } else {
            LONGER
        };
        let job = Job {
            id,
            wish,
            deadline: now + patience,
        };
        // The chat comes before all others, and nobody waits for what the service
        // asks by itself.
        let rank = |job: &Job| match job.id {
            Some(Asker::Chat(_)) => 0,
            Some(Asker::Control(_)) => 1,
            None if job.wish.is_about_neighbors() => 1,
            None => 2,
        };
        let first = usize::from(self.sent.is_some());
        let mut waiting = self.jobs.iter().skip(first);
        match waiting.position(|other| rank(other) > rank(&job)) {
            Some(place) => self.jobs.insert(first + place, job),
            None => self.jobs.push_back(job),
        }
    }

    pub fn watch(&mut self, is_open: bool, now: Duration) -> Outcome {
        let mut outcome = Outcome::default();
        self.watch = is_open.then_some(Watch {
            due: now,
            search: now,
            is_new: false,
            has_new_picture: false,
        });
        if is_open {
            self.tell_details(&mut outcome);
            self.tell_picture(&mut outcome);
        }
        outcome
    }

    /// Asks for everything again as soon as nothing else is to do.
    fn refresh(&mut self, now: Duration) {
        if let Some(watch) = &mut self.watch {
            (watch.due, watch.search) = (now, now);
        }
    }

    /// Asks for everything on the open page.
    fn ask_news(&mut self, now: Duration) {
        let is_idle = self.has_line && self.is_idle();
        let Some(watch) = self
            .watch
            .as_mut()
            .filter(|watch| is_idle && now >= watch.due)
        else {
            return;
        };
        watch.due = now + FRESH;
        let searches = now >= watch.search;
        if searches {
            watch.search = now + SEARCH;
        }
        // Also a bus that nobody accepted yet, because this only looks.
        let is_bus = |function: &Function| matches!(function.kind, Kind::Bus { .. });
        let mut known = self.known.iter().map(|known| &known.function);
        let has_bus = known.any(is_bus) || self.changed.iter().flatten().any(is_bus);
        if !has_bus {
            self.parts.clear();
        }
        let mut wishes = Vec::from([Wish::About, Wish::Look]);
        if self.rights.observe {
            wishes.push(Wish::Network);
            if searches && has_bus {
                wishes.push(Wish::Search);
            }
            wishes.extend(self.measure(|_| true));
            if !self.parts.is_empty() {
                wishes.push(Wish::Picture(0));
            }
        }
        for wish in wishes {
            self.add(None, wish, now);
        }
    }

    fn tell_details(&self, outcome: &mut Outcome) {
        outcome.events.extend(self.page());
    }

    /// What its open page shows, without the screen. It stays news for the chat.
    pub fn page(&self) -> Vec<DevicesEvent> {
        let Some(about) = &self.about else {
            return Vec::new();
        };
        let device = self.key;
        let mut events = Vec::from([DevicesEvent::Details {
            device,
            details: Box::new(DeviceDetails {
                own_name: printable(&about.name),
                id: about.id,
                uptime_seconds: about.uptime_seconds,
                free_memory: about.free_memory,
                start: about.start,
                network: self.network.clone(),
                parts: self.parts.len() as u8,
            }),
        }]);
        for (index, part) in self.parts.iter().enumerate() {
            events.push(DevicesEvent::Part {
                device,
                index: index as u8,
                part: part.clone(),
            });
        }
        events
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
            Wish::About
            | Wish::Look
            | Wish::Owners
            | Wish::Managers
            | Wish::Lead(_)
            | Wish::SetManagers(_) => return Ok(()),
            // An end needs no right, because it only takes something away.
            Wish::Permits | Wish::Targets | Wish::Forbid(_) | Wish::RemoveTarget(_) => {
                return Ok(());
            }
            Wish::Move(_) => {
                needs(Right::Observe)?;
                return can_change_wifi(&self.firmware)
                    .then_some(())
                    .ok_or(DeviceProblem::OldFirmware);
            }
            Wish::SetTarget(_) => {
                needs(Right::Develop)?;
                return self.can_be_introduced();
            }
            Wish::Permit(_) => {
                needs(Right::Develop)?;
                self.can_be_introduced()?;
            }
            Wish::Offer(..) | Wish::Part(..) | Wish::Install => return needs(Right::Develop),
            Wish::Read(_) => needs(Right::Observe)?,
            Wish::Network | Wish::Search | Wish::Health | Wish::Measure(_) | Wish::Picture(_) => {
                return needs(Right::Observe);
            }
            Wish::Setup(setup) => {
                needs(Right::Develop)?;
                return match setup {
                    DeviceSetup::Rename(name) if !is_name(name) => {
                        Err(DeviceProblem::Refused(Refusal::Name))
                    }
                    DeviceSetup::Join(_) if !can_change_wifi(&self.firmware) => {
                        Err(DeviceProblem::OldFirmware)
                    }
                    _ => Ok(()),
                };
            }
            Wish::Switch { .. } => needs(Right::Control)?,
            Wish::Describe(_) => needs(Right::Develop)?,
            Wish::Rules => return needs(Right::Observe),
            Wish::ReadOther(_) => {}
            Wish::KeepRule(change) | Wish::SetRule(change) => {
                if change.is_new() {
                    needs(Right::Develop)?;
                }
            }
            Wish::Resume(_) => needs(Right::Control)?,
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
                let is_harmless = known.said.harm == Harm::Harmless;
                (is_harmless || *agreed)
                    .then_some(())
                    .ok_or(DeviceProblem::Consent)
            }
            Wish::Permit(permit) => self.output(&permit.function).map(|_| ()),
            Wish::KeepRule(change) | Wish::SetRule(change) => self.can_change(change),
            Wish::Resume(output) => self.can_resume(output),
            _ => Ok(()),
        }
    }

    /// Whether a person has to say yes before this is switched.
    pub fn needs_consent(&self, function: &str) -> bool {
        let known = self.find(function);
        known.is_ok_and(|known| known.said.harm != Harm::Harmless)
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
            self.send_on(now);
            self.claim(now);
            self.take_turns(now);
            let Some(job) = self.jobs.front() else {
                return;
            };
            if let Err(problem) = self.check(&job.wish) {
                self.fail_first(problem, outcome);
                continue;
            }
            if now >= job.deadline {
                let problem = given_up(&job.wish, false);
                self.fail_first(problem, outcome);
                continue;
            }
            if !self.has_line {
                return;
            }
            let is_look = job.wish.needs_functions();
            let is_of_automation = job.is_of_automation();
            let request = match &job.wish {
                Wish::Move(_) => self.request_move(),
                _ if is_look => Some(Request::Functions),
                wish => Some(self.request(wish)),
            };
            let Some(request) = request else {
                // It went out before.
                self.fail_first(DeviceProblem::Unconfirmed, outcome);
                continue;
            };
            self.served_automation = is_of_automation;
            self.send(request, is_look, outcome);
        }
    }

    /// After each wish of Automation, something else gets a turn. Otherwise an
    /// Automation without rest keeps new firmware and all news away.
    fn take_turns(&mut self, now: Duration) {
        if !self.has_line {
            return;
        }
        let is_next = self.jobs.front().is_some_and(Job::is_of_automation);
        if self.served_automation
            && is_next
            && let Some(at) = self.jobs.iter().position(|job| !job.is_of_automation())
            && let Some(job) = self.jobs.remove(at)
        {
            self.jobs.push_front(job);
        }
        // Nobody waits for what the service asks by itself, so only the time that
        // the device needs counts. A person can wait for an introduction, but not
        // on a device that gets new firmware.
        let is_updating = self.is_updating();
        if let Some(job) = self.jobs.front_mut()
            && job.id.is_none()
            && (is_updating || !job.wish.is_about_neighbors())
        {
            job.deadline = now + patience(&job.wish);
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
            self.answered(job, reply, now, &mut outcome);
        }
        self.go_on(&mut outcome, now);
        self.end_round(now);
        // The page changes once for each round, not with every value.
        if self.is_idle()
            && let Some(watch) = &mut self.watch
            && core::mem::take(&mut watch.is_new)
        {
            self.tell_details(&mut outcome);
        }
        if let Some(watch) = &mut self.watch
            && core::mem::take(&mut watch.has_new_picture)
        {
            self.tell_picture(&mut outcome);
        }
        outcome
    }

    /// The functions arrived that are asked for before everything else.
    fn looked(&mut self, reply: Reply, now: Duration, outcome: &mut Outcome) {
        let problem = match reply {
            Reply::Functions(functions) if are_possible(&functions) => {
                let is_same = self.is_known(&functions);
                let before = self.changed.take();
                self.changed = (!is_same).then_some(functions);
                self.has_looked = true;
                if self.changed != before {
                    outcome.is_changed = true;
                    // Whoever changed them can have taken a permit along.
                    self.asking.is_new();
                }
                outcome.has_accepted = self.accept_expected();
                outcome.is_changed |= outcome.has_accepted;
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
            return self.fail(&job, problem, outcome);
        }
        if now >= job.deadline {
            return self.fail(&job, given_up(&job.wish, false), outcome);
        }
        if job.wish == Wish::Look {
            self.read_all(now);
            return self.compared(now);
        }
        let request = self.request(&job.wish);
        self.jobs.push_front(job);
        self.send(request, false, outcome);
    }

    fn read_all(&mut self, now: Duration) {
        if !self.rights.observe || self.changed.is_some() {
            return;
        }
        if self.asks_rules() {
            self.add(None, Wish::Rules, now);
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

    fn is_news(&mut self) {
        self.watch.iter_mut().for_each(|watch| watch.is_new = true);
    }

    fn answered(&mut self, job: Job, reply: Reply, now: Duration, outcome: &mut Outcome) {
        if let Wish::Move(_) = job.wish {
            return self.answered_move(&reply, outcome);
        }
        self.knows_firmware |= job.wish == Wish::About;
        self.was_asked(&job, outcome);
        if matches!(reply, Reply::Refused(Refusal::NotLeading { .. })) && job.id.is_some() {
            // Somebody else took over since the last question.
            self.claims = self.lead.is_some();
        }
        // The person may have taken the right back in the meantime.
        let is_missing = Err(DeviceProblem::Missing(Right::Observe));
        if job.id.is_none() && self.check(&job.wish) == is_missing {
            return;
        }
        let is_status = matches!((&job.wish, &reply), (Wish::Read(_), Reply::Status(_)));
        if job.wish.is_about_rules() || is_status {
            return self.ruled(job, reply, now, outcome);
        }
        match (job.wish, reply) {
            (Wish::About, Reply::About(about)) => {
                self.chip = printable(&about.chip);
                self.firmware = printable(&about.firmware);
                self.about = Some(about);
                self.is_news();
                outcome.is_changed = true;
            }
            (wish @ (Wish::Read(_) | Wish::Switch { .. }), Reply::State { on }) => {
                let function = wish.output().unwrap_or_default();
                self.set_state(function, Some((on, now)), outcome);
                // Whoever switches an output by hand comes before its rule.
                self.read(function, matches!(wish, Wish::Switch { .. }), outcome);
                outcome.measured(job.id, on);
            }
            (Wish::Describe(functions), Reply::Described(cautions)) => {
                self.accept(&functions);
                self.asking.is_new();
                outcome.is_changed = true;
                let cautions = cautions.into_iter().collect();
                self.refresh(now);
                let id = job.id.and_then(Asker::chat);
                let described = id.map(|id| DevicesEvent::Described { id, cautions });
                outcome.events.extend(described);
            }
            (Wish::Network, Reply::Network(status)) => {
                if let Link::Connected { addresses, .. } = &status.link {
                    outcome.is_changed |= self.learn(places(addresses));
                }
                self.heard_network(status);
                self.is_news();
            }
            (Wish::Search, Reply::Found(found)) => {
                let mut before = core::mem::take(&mut self.parts);
                self.parts = found
                    .into_iter()
                    .map(|part| {
                        let same = before.iter().position(|old| old.part == part);
                        let same = same.map(|place| before.swap_remove(place).values);
                        PartInfo {
                            values: same.unwrap_or_default(),
                            part,
                        }
                    })
                    .collect();
                // Without waiting for the next round.
                self.found_parts(now, outcome);
                if self.watch.is_some() && self.picture.is_none() && !self.parts.is_empty() {
                    self.add(None, Wish::Picture(0), now);
                }
                self.is_news();
            }
            (Wish::Health, Reply::Health(health)) => self.told_health(&health, now),
            (Wish::Measure(address), Reply::Measured(values)) => {
                self.sensed(address, &values, now, outcome);
                let mut parts = self.parts.iter_mut();
                if let Some(one) = parts.find(|one| one.part.address == address) {
                    one.values = values.into_iter().collect();
                    self.is_news();
                }
            }
            (Wish::Setup(DeviceSetup::Rename(_)), Reply::Renamed)
            | (Wish::Setup(DeviceSetup::Join(_)), Reply::Network(_)) => {
                let id = job.id.and_then(Asker::chat);
                let done = id.map(|id| DevicesEvent::Done { id });
                outcome.events.extend(done);
                self.refresh(now);
            }
            (Wish::Owners, Reply::Owners { owners, .. }) => {
                self.owners = Some(owners.iter().map(|owner| owner.key).collect());
            }
            (
                wish @ (Wish::Managers | Wish::Lead(_) | Wish::SetManagers(_)),
                Reply::Managers(managers),
            ) => self.managed(&wish, managers, now, outcome),
            (
                wish @ (Wish::Managers | Wish::Lead(_) | Wish::SetManagers(_)),
                Reply::Refused(refusal),
            ) => self.not_managed(&wish, refusal, now, outcome),
            (wish, reply) if wish.is_update() => self.took(&wish, reply, now),
            (wish, reply) if wish.is_about_neighbors() => self.told_neighbors(&wish, reply),
            (Wish::Picture(start), Reply::Picture(part)) => self.drawn(start, part, now),
            // No screen, or an older firmware.
            (Wish::Picture(_), Reply::Refused(_)) => self.show_picture(None),
            // An older firmware, or a device without a bus.
            (Wish::Search, Reply::Refused(_)) => {
                self.parts.clear();
                self.found_parts(now, outcome);
            }
            // The part does not answer any more.
            (Wish::Measure(address), Reply::Refused(_)) => {
                self.sensed(address, &Values::new(), now, outcome);
            }
            (wish, Reply::Refused(refusal)) => {
                if matches!(wish, Wish::Read(_)) {
                    self.forget_state(&wish, outcome);
                }
                outcome.fail(job.id, DeviceProblem::Refused(refusal));
            }
            (wish, _) => {
                self.forget_state(&wish, outcome);
                outcome.fail(job.id, DeviceProblem::Nonsense);
            }
        }
    }

    fn drawn(&mut self, start: u16, part: Picture, now: Duration) {
        if start == 0 {
            self.coming = Some(Shown {
                width: part.width,
                height: part.height,
                turn: part.turn,
                dots: Vec::new(),
            });
        }
        let Some(mut coming) = self.coming.take() else {
            return;
        };
        let is_same = (coming.width, coming.height, coming.turn)
            == (part.width, part.height, part.turn)
            && coming.dots.len() == usize::from(start);
        let size = coming.size();
        // The first part says whether anything is new, which saves the others.
        let is_known = self.picture.as_ref().is_some_and(|old| {
            (old.width, old.height, old.turn) == (part.width, part.height, part.turn)
        });
        if start == 0 && is_known {
            return;
        }
        // The next round begins again with a picture that changed meanwhile.
        if !is_same || part.dots.is_empty() || !(1..=MAX_DOTS).contains(&size) {
            return;
        }
        coming.dots.extend(part.dots);
        if coming.dots.len() >= size {
            coming.dots.truncate(size);
            self.show_picture(Some(coming));
        } else {
            self.add(None, Wish::Picture(coming.dots.len() as u16), now);
            self.coming = Some(coming);
        }
    }

    fn show_picture(&mut self, picture: Option<Shown>) {
        if self.picture != picture {
            self.picture = picture;
            let watch = self.watch.iter_mut();
            watch.for_each(|watch| watch.has_new_picture = true);
        }
    }

    fn tell_picture(&self, outcome: &mut Outcome) {
        outcome.events.extend(self.picture());
    }

    /// All of its screen. It stays news for the chat.
    pub fn picture(&self) -> Vec<DevicesEvent> {
        let device = self.key;
        let Some(picture) = &self.picture else {
            return Vec::from([DevicesEvent::Picture {
                device,
                width: 0,
                height: 0,
                start: 0,
                dots: Vec::new(),
            }]);
        };
        let parts = picture.dots.chunks(PICTURE_PART).enumerate();
        let parts = parts.map(|(index, dots)| DevicesEvent::Picture {
            device,
            width: picture.width,
            height: picture.height,
            start: (index * PICTURE_PART) as u16,
            dots: dots.to_vec(),
        });
        parts.collect()
    }

    fn set_state(&mut self, name: &str, measured: Option<(bool, Duration)>, outcome: &mut Outcome) {
        let mut all = self.known.iter_mut();
        if let Some(known) = all.find(|known| is_same(&known.function.name, name)) {
            let on = measured.map(|(on, _)| on);
            let is_gone = measured.is_none() && known.last.is_some();
            outcome.is_changed |= known.on != on || is_gone;
            (known.on, known.last) = (on, measured);
        }
    }

    fn forget_state(&mut self, wish: &Wish, outcome: &mut Outcome) {
        if let Some(output) = wish.output() {
            self.set_state(output, None, outcome);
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
            if job.wish == Wish::Install {
                self.end_sending(Ok(()));
            }
            self.fail(&job, given_up(&job.wish, !sent.is_look), &mut outcome);
        }
        self.end_round(now);
        self.ask_news(now);
        self.ask_parts(now);
        self.go_on(&mut outcome, now);
        outcome
    }

    pub fn deadline(&self) -> Option<Duration> {
        let job = self.jobs.front().map(|job| job.deadline);
        let is_idle = self.has_line && self.is_idle();
        let watch = self.watch.as_ref().filter(|_| is_idle);
        let watch = watch.map(|watch| watch.due);
        let all = [job, watch, self.sensing_deadline()];
        all.into_iter().flatten().min()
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

    /// Whether a yes to these functions still fits, or was said already.
    pub fn can_accept(&self, seen: &[Function]) -> bool {
        match &self.changed {
            Some(changed) => changed == seen,
            None => self.known.iter().map(|known| &known.function).eq(seen),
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

    /// Works once, and only if the device reports exactly what it said at the cable.
    fn accept_expected(&mut self) -> bool {
        let expected = self.expected.take();
        if expected.is_some()
            && self.changed.as_deref() == expected.as_deref()
            && let Some(functions) = self.changed.take()
        {
            self.accept(&functions);
            return true;
        }
        false
    }

    /// What a person said stays only with a function that is still the same.
    fn accept(&mut self, functions: &Functions) {
        let bus = self.bus().cloned();
        let mut before = core::mem::take(&mut self.known);
        self.known = functions
            .iter()
            .map(|function| {
                let same = before.iter().position(|old| old.function == *function);
                let same = same.map(|index| before.swap_remove(index));
                let was_asked = same.as_ref().is_some_and(|old| old.was_asked);
                let said = same.map(|old| old.said).unwrap_or_default();
                Known {
                    function: function.clone(),
                    said,
                    on: None,
                    last: None,
                    does: None,
                    was_asked,
                }
            })
            .collect();
        self.bus_accepted(bus.as_ref());
    }

    fn is_known(&self, functions: &Functions) -> bool {
        functions
            .iter()
            .eq(self.known.iter().map(|known| &known.function))
    }

    /// The number for a last request, if it is connected now.
    pub fn goodbye(&self) -> Option<u16> {
        self.has_line.then(|| self.number.wrapping_add(1))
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
        Wish::Switch { .. }
        | Wish::Describe(_)
        | Wish::Setup(_)
        | Wish::Permit(_)
        | Wish::Forbid(_)
        | Wish::SetTarget(_)
        | Wish::RemoveTarget(_)
        | Wish::Move(_)
        | Wish::SetRule(_)
        | Wish::Resume(_)
            if has_left =>
        {
            DeviceProblem::Unconfirmed
        }
        _ => DeviceProblem::Unreachable,
    }
}

/// The names were checked before, so none is too long.
fn request(wish: &Wish) -> Request {
    match wish {
        Wish::About => Request::About,
        Wish::Look => Request::Functions,
        Wish::Read(name) => Request::Read {
            name: name.as_str().try_into().unwrap_or_default(),
        },
        Wish::Switch { function, on, .. } => Request::Switch {
            name: function.as_str().try_into().unwrap_or_default(),
            on: *on,
        },
        Wish::Describe(functions) => Request::Describe((**functions).clone()),
        // One that moves takes its password along, see `Device::request_move`.
        Wish::Network | Wish::Move(_) => Request::Network,
        Wish::Owners => Request::Owners,
        Wish::Managers => Request::Managers,
        Wish::Lead(number) => Request::Lead(*number),
        Wish::SetManagers(managers) => Request::SetManagers((**managers).clone()),
        Wish::Search => Request::Search,
        Wish::Health => Request::Health,
        Wish::Measure(address) => Request::Measure(*address),
        Wish::Picture(start) => Request::Picture { start: *start },
        Wish::Setup(DeviceSetup::Rename(name)) => {
            Request::Rename(name.as_str().try_into().unwrap_or_default())
        }
        Wish::Setup(DeviceSetup::Join(access)) => Request::Join(access.clone()),
        Wish::Offer(image, which) => Request::Update(image.offers[*which].clone()),
        Wish::Part(image, start) => part(image, *start),
        Wish::Install => Request::Install,
        Wish::Permits => Request::Permits,
        Wish::Permit(permit) => Request::Permit(permit.clone()),
        Wish::Forbid(permit) => Request::Forbid(permit.clone()),
        Wish::Targets => Request::Targets,
        Wish::SetTarget(target) => Request::SetTarget((**target).clone()),
        Wish::RemoveTarget(name) => Request::RemoveTarget(name.clone()),
        Wish::Rules | Wish::KeepRule(_) => Request::Rules,
        Wish::SetRule(change) => ruling::set_rule(change),
        Wish::ReadOther(name) => Request::Read {
            name: name.as_str().try_into().unwrap_or_default(),
        },
        Wish::Resume(name) => Request::Resume(name.as_str().try_into().unwrap_or_default()),
    }
}

pub fn is_same(one: &str, other: &str) -> bool {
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

/// Whether a device can have all of these tags.
pub fn are_tags(tags: &[Tag]) -> bool {
    tags.len() <= MAX_TAGS && tags.iter().all(Tag::is_valid)
}

/// A device that was taken over can claim anything.
pub(crate) fn are_possible(functions: &[Function]) -> bool {
    functions.iter().enumerate().all(|(index, function)| {
        let mut earlier = functions[..index].iter();
        is_name(&function.name) && !earlier.any(|other| is_same(&other.name, &function.name))
    })
}

fn printable(text: &str) -> String {
    let is_fine = |char: &char| char.is_ascii_alphanumeric() || " .-_+".contains(*char);
    text.chars().filter(is_fine).collect()
}
