//! Several whole services with people at each of them, and trouble at every moment.
//!
//! Whatever happens: no order reaches a device twice, each request with a number gets
//! exactly one answer, what a person reads is true, nothing grows, and in the end all
//! screens show what the computer with the list has.

mod moments;
mod pairs;
mod play;
mod roles;
mod screen;
mod waiting;

use std::collections::{BTreeMap, BTreeSet};

use evolos_device::{PublicKey, Request, Rights};
use evolos_protocol::{
    Contact, DeskState, DeviceProblem, DeviceSetup, DevicesEvent, DevicesRequest, Harm,
    Introduction, PairingProblem, Said, Tag, WifiName,
};
use evolos_secure::Identity;

use crate::{
    Added, Agreed, Effect, Paired,
    desk::{id_of_answer, id_of_request},
    devices::Watcher,
    managers_tests::{Home, Wire},
};
use screen::{List, Screen, events_of};

/// Devices that answer.
const THINGS: usize = 2;

/// Something that a person wanted.
struct Click {
    request: DevicesRequest,
    /// What the person read.
    answer: Option<DevicesEvent>,
    /// Only this can come of it as far as the person knows.
    fate: Fate,
}

impl Click {
    fn new(request: DevicesRequest) -> Click {
        Click {
            request,
            answer: None,
            fate: Fate::Open,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fate {
    /// There was no answer yet.
    Open,
    Done,
    /// They read that nothing happened.
    Not,
    /// They read that nobody knows.
    Unknown,
    /// Their chat ended before.
    Gone,
}

/// Whoever reads this knows that nothing happened.
fn is_sure(problem: &DeviceProblem) -> bool {
    !matches!(
        problem,
        DeviceProblem::LineEnded | DeviceProblem::Unconfirmed
    )
}

/// The same thing without a number, from one chat. An answer to it does not say which of
/// them it is about.
#[derive(Default)]
struct Same {
    /// What each of them would write down, if it is something that nothing else says.
    marks: Vec<Option<String>>,
    /// So many answers say that nothing happened, and that nobody knows.
    not: usize,
    unknown: usize,
    problems: Vec<DeviceProblem>,
}

struct Person {
    screen: Screen,
    /// The last number of a request. All count from the beginning, so they are the same at
    /// each computer.
    id: u32,
    clicks: BTreeMap<u32, Click>,
    without_id: BTreeMap<Option<[u8; 32]>, Same>,
    has_chat: bool,
}

impl Person {
    fn new() -> Person {
        Person {
            screen: Screen::default(),
            id: 0,
            clicks: BTreeMap::new(),
            without_id: BTreeMap::new(),
            has_chat: true,
        }
    }
}

/// The people at all computers, and everything that ever was in a list.
struct People {
    home: Home,
    all: Vec<Person>,
    /// Each mark that any screen showed.
    was: BTreeSet<String>,
    /// So that each mark is there once.
    marks: usize,
    /// Of the chats that ended.
    ended: Vec<(u32, Click)>,
    ended_same: Vec<Same>,
    /// The last name that each device took itself.
    names: BTreeMap<usize, String>,
    /// How many clicks ended in each way.
    fates: BTreeMap<Fate, usize>,
}

/// The key of a device that nobody reaches.
fn shelf(at: usize) -> PublicKey {
    let mut private = [7; 32];
    private[..8].copy_from_slice(&(at as u64 + 1).to_be_bytes());
    PublicKey(*Identity::from_private(private).public())
}

/// What a request would write down.
fn mark(request: &DevicesRequest) -> Option<String> {
    match request {
        DevicesRequest::Tag { tags, .. } => tags.first().map(|tag| tag.value.clone()),
        DevicesRequest::Rename { name, .. } | DevicesRequest::RenameUnit(name) => {
            Some(name.clone())
        }
        DevicesRequest::Say { said, .. } => Some(said.about.clone()),
        DevicesRequest::Folders(folders) => folders.first().cloned(),
        DevicesRequest::SetWifi { network, .. } => network.as_ref().map(|one| one.0.clone()),
        DevicesRequest::Introduce { introduction, .. } => Some(introduction.name.clone()),
        _ => None,
    }
}

/// What such a request is about, as [`DevicesEvent::NotTaken`] says it.
fn about(request: &DevicesRequest) -> Option<[u8; 32]> {
    let refused = crate::desk::refused(request, DeviceProblem::Busy);
    match refused {
        Some(DevicesEvent::NotTaken { device, .. }) => device.map(|device| device.0),
        _ => None,
    }
}

impl People {
    /// So many computers, of which the first one keeps the list, with devices that answer
    /// and some that nobody reaches.
    fn new(pcs: usize, shelves: usize) -> People {
        People::with(Home::with_pcs_and_things(pcs, THINGS, true), pcs, shelves)
    }

    fn with(mut home: Home, pcs: usize, shelves: usize) -> People {
        for at in 0..shelves {
            let devices = &mut home.pcs[0].center.devices;
            devices.add(shelf(at), &format!("Shelf {at}"), &[]).unwrap();
        }
        for (at, name) in ["Kitchen", "Office", "Attic"][..pcs - 1].iter().enumerate() {
            home.join(at + 1, name);
        }
        // What the home did is nobody's business here.
        home.pcs.iter_mut().for_each(|pc| pc.events.clear());
        home.things.iter_mut().for_each(|thing| thing.0.did.clear());
        let mut people = People {
            home,
            all: (0..pcs).map(|_| Person::new()).collect(),
            was: BTreeSet::new(),
            marks: 0,
            ended: Vec::new(),
            ended_same: Vec::new(),
            names: BTreeMap::new(),
            fates: BTreeMap::new(),
        };
        for at in 0..pcs {
            people.start_chat(at);
        }
        people.settle();
        people
    }

    fn thing(&self, at: usize) -> PublicKey {
        self.home.things[at].0.key()
    }

    fn key(&self, at: usize) -> PublicKey {
        self.home.own_key(at)
    }

    /// The computers that believe to keep the list.
    fn keepers(&self) -> Vec<usize> {
        let all = self.home.pcs.iter().enumerate();
        let all = all.filter(|(_, pc)| !pc.center.devices.is_passive());
        all.map(|(at, _)| at).collect()
    }

    fn state(&self, at: usize) -> DeskState {
        self.all[at].screen.state
    }

    // What people do.

    fn next_mark(&mut self, letter: char) -> String {
        self.marks += 1;
        format!("{letter}{}", self.marks)
    }

    fn tag(&mut self, device: PublicKey) -> DevicesRequest {
        let value = self.next_mark('T');
        let tags = vec![Tag { group: None, value }];
        DevicesRequest::Tag { device, tags }
    }

    fn rename(&mut self, device: PublicKey) -> DevicesRequest {
        let name = self.next_mark('N');
        DevicesRequest::Rename { device, name }
    }

    /// The device hears it too, as the page does it.
    fn rename_both(&mut self, at: usize, device: PublicKey) -> String {
        let name = self.next_mark('N');
        let setup = DeviceSetup::Rename(name.clone());
        self.click(
            at,
            DevicesRequest::Rename {
                device,
                name: name.clone(),
            },
        );
        let id = 0;
        self.click(at, DevicesRequest::Setup { id, device, setup });
        name
    }

    fn say(&mut self, device: PublicKey) -> DevicesRequest {
        let about = self.next_mark('S');
        let harm = Harm::Harmless;
        DevicesRequest::Say {
            device,
            function: "light".into(),
            said: Said { about, harm },
        }
    }

    fn folders(&mut self) -> DevicesRequest {
        DevicesRequest::Folders(vec![self.next_mark('G')])
    }

    fn rename_unit(&mut self) -> DevicesRequest {
        DevicesRequest::RenameUnit(self.next_mark('U'))
    }

    fn set_wifi(&mut self) -> DevicesRequest {
        let network = Some(WifiName(self.next_mark('W')));
        DevicesRequest::SetWifi {
            id: 0,
            place: None,
            network,
        }
    }

    fn introduce(&mut self) -> DevicesRequest {
        let introduction = Introduction {
            asks: self.thing(0),
            name: self.next_mark('I'),
            acts: self.thing(1),
            function: "light".into(),
        };
        DevicesRequest::Introduce {
            id: 0,
            introduction,
        }
    }

    fn switch(&self, thing: usize, on: bool) -> DevicesRequest {
        DevicesRequest::Switch {
            id: 0,
            device: self.thing(thing),
            function: "light".into(),
            on,
            agreed: true,
        }
    }

    fn read(&self, thing: usize) -> DevicesRequest {
        DevicesRequest::Read {
            id: 0,
            device: self.thing(thing),
            function: "light".into(),
        }
    }

    /// A person does this. A request gets the next number of their chat.
    fn click(&mut self, at: usize, mut request: DevicesRequest) {
        assert!(self.all[at].has_chat);
        // Everything that the screen shows is from before.
        self.look();
        let person = &mut self.all[at];
        let id = id_of_request(&mut request).map(|id| {
            person.id += 1;
            *id = person.id;
            person.id
        });
        if let DevicesRequest::Watch(page) = request {
            person.screen.page = page;
        } else if let Some(id) = id {
            let request = request.clone();
            person.clicks.insert(id, Click::new(request));
        }
        let now = self.home.now_of(at);
        let mut effects = self.home.pcs[at].center.chat(request.clone(), now);
        let is_refused = match effects.first() {
            Some(Effect::Chat(DevicesEvent::NotTaken { device, problem })) => {
                assert_eq!(device.map(|one| one.0), about(&request));
                assert!(is_sure(problem), "it never left");
                true
            }
            _ => false,
        };
        let person = &mut self.all[at];
        if is_refused {
            effects.remove(0);
            let same = Same {
                marks: vec![mark(&request)],
                not: 1,
                ..Same::default()
            };
            self.ended_same.push(same);
        } else if id.is_none() && !matches!(request, DevicesRequest::Watch(_)) {
            let same = person.without_id.entry(about(&request)).or_default();
            same.marks.push(mark(&request));
        }
        self.home.follow(at, effects);
        self.look();
        let devices = &self.home.pcs[at].center.devices;
        if !devices.is_passive() && self.state(at) != DeskState::Here {
            // It keeps the list since a moment ago, and its screen does not show that yet.
            self.was
                .extend(devices.unit().map(|unit| unit.members.name.clone()));
            for event in events_of(devices) {
                self.remember(&event);
            }
        }
    }

    /// A person paired a device at the cable of this computer. It says so as `main.rs` does.
    fn plug(&mut self, at: usize, device: PublicKey) {
        self.look();
        let name = self.next_mark('P');
        let person = &mut self.all[at];
        person.id += 1;
        let id = person.id;
        // Only for the answer. This way, nobody else asks for it.
        let request = DevicesRequest::Update { id, device };
        person.clicks.insert(id, Click::new(request));
        let agreed = Agreed {
            key: Some(device),
            name: Some(name),
            ..Agreed::default()
        };
        let paired = Paired {
            key: device,
            addresses: Vec::new(),
        };
        let now = self.home.now_of(at);
        let center = &mut self.home.pcs[at].center;
        match center.agreed(id, &agreed, &paired, now) {
            Ok(Added::Here(mut effects, device)) => {
                effects.push(Effect::Chat(DevicesEvent::Paired { id, device }));
                self.home.follow(at, effects);
            }
            Ok(Added::Later) => {}
            Err(problem) => {
                let answer = Effect::Chat(DevicesEvent::NotPaired { id, problem });
                self.home.follow(at, vec![answer]);
            }
        }
        self.look();
    }

    // What they see.

    /// Everybody looks at what is new.
    fn look(&mut self) {
        for at in 0..self.all.len() {
            for event in std::mem::take(&mut self.home.pcs[at].events) {
                self.hear(at, event);
            }
        }
    }

    fn hear(&mut self, at: usize, mut event: DevicesEvent) {
        self.remember(&event);
        if let DevicesEvent::Device(info) = &event {
            let now = self.home.now_of(at);
            assert!(info.last_contact.is_none_or(|last| last <= now), "{info:?}");
        }
        let person = &mut self.all[at];
        if !person.has_chat {
            return;
        }
        if let Some(id) = id_of_answer(&mut event).copied() {
            return person.answered(id, &event);
        }
        if let DevicesEvent::NotTaken { device, problem } = &event {
            let same = person.without_id.get_mut(&device.map(|one| one.0));
            let same = same.expect("nobody wanted anything of it");
            match is_sure(problem) {
                true => same.not += 1,
                false => same.unknown += 1,
            }
            assert!(same.not + same.unknown <= same.marks.len(), "{event:?}");
            same.problems.push(problem.clone());
            return;
        }
        let page = person.screen.page;
        person.screen.hear(&event);
        // The view asks for its page again then.
        if page.is_some() && matches!(event, DevicesEvent::Folders(_)) {
            self.home.ask(at, DevicesRequest::Watch(page));
        }
    }

    fn remember(&mut self, event: &DevicesEvent) {
        match event {
            DevicesEvent::Device(info) => {
                self.was.insert(info.name.clone());
                self.was
                    .extend(info.tags.first().map(|tag| tag.value.clone()));
            }
            DevicesEvent::Function { function, .. } => {
                self.was.insert(function.said.about.clone());
            }
            DevicesEvent::Folders(folders) => self.was.extend(folders.first().cloned()),
            DevicesEvent::Unit(Some(unit)) => {
                self.was.insert(unit.name.clone());
            }
            DevicesEvent::WifiRules { rules, .. } => {
                let names = rules.iter().map(|rule| rule.network.0.clone());
                self.was.extend(names);
            }
            DevicesEvent::Introduced(info) => {
                self.was.insert(info.introduction.name.clone());
            }
            _ => {}
        }
    }

    // What happens to their computers.

    /// The chat of this computer ends, and what it waited for is lost.
    fn end_chat(&mut self, at: usize) {
        self.look();
        let now = self.home.now_of(at);
        self.home.pcs[at].center.chat_lost(now);
        self.forget_chat(at);
    }

    fn forget_chat(&mut self, at: usize) {
        let mut old = std::mem::replace(&mut self.all[at], Person::new());
        self.all[at].has_chat = false;
        for (id, mut click) in old.clicks {
            if click.fate == Fate::Open {
                click.fate = Fate::Gone;
            }
            self.ended.push((id, click));
        }
        for same in old.without_id.values_mut() {
            // Nobody heard the rest.
            same.unknown = same.marks.len() - same.not;
        }
        self.ended_same.extend(old.without_id.into_values());
    }

    fn start_chat(&mut self, at: usize) {
        self.look();
        self.forget_chat(at);
        self.all[at].has_chat = true;
        let now = self.home.now_of(at);
        let effects = self.home.pcs[at].center.chat_connected(now);
        self.home.follow(at, effects);
        self.look();
    }

    /// The computer goes off, or on again with what is on its stick.
    fn switch_pc(&mut self, at: usize, on: bool) {
        self.look();
        if on {
            self.home.switch_on(at);
            self.home.connect_things(at);
            self.start_chat(at);
        } else {
            self.home.switch_off(at);
            self.look();
            self.forget_chat(at);
        }
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.home.pass(1);
            self.look();
        }
    }

    /// Everybody does something, and each line brings some bytes. Only [`Wire::ByHand`].
    fn step(&mut self, bytes: usize) {
        for at in 0..self.all.len() {
            if self.home.pcs[at].is_on {
                self.home.wake(at);
            }
        }
        for (to, line) in self.home.arriving() {
            self.home.deliver(to, line, bytes);
        }
        self.look();
    }

    // What has to be true.

    fn is_quiet(&self) -> bool {
        let keepers = self.keepers();
        let [keeper] = keepers[..] else {
            return false;
        };
        let is_open = |at: usize| match at == keeper {
            true => self.state(at) == DeskState::Here,
            false => self.state(at) == DeskState::Open,
        };
        let has_answers = |person: &Person| {
            let mut clicks = person.clicks.values();
            clicks.all(|click| click.fate != Fate::Open)
        };
        self.all.iter().all(has_answers) && (0..self.all.len()).all(is_open)
    }

    /// All trouble ends. Then everything has to be as it should.
    fn settle(&mut self) {
        self.heal();
        for second in 0..400 {
            if self.is_quiet() {
                break;
            }
            if second == 100 && self.keepers().is_empty() {
                // The next one lost its power before it was active. A person decides.
                let number = |at: &usize| {
                    let unit = self.home.pcs[*at].center.devices.unit();
                    unit.map(|unit| unit.role.version.number)
                };
                let last = (0..self.all.len()).max_by_key(number).unwrap();
                self.home.ask(last, DevicesRequest::TakeOver);
            }
            self.pass(1);
        }
        let states: Vec<DeskState> = (0..self.all.len()).map(|at| self.state(at)).collect();
        assert!(self.is_quiet(), "{:?} {states:?}", self.keepers());
        self.pass(4);
        self.check();
    }

    fn heal(&mut self) {
        self.home.wire = match self.home.wire {
            Wire::ByHand => Wire::Joined,
            other => other,
        };
        self.home.stands = None;
        self.home.breaks = None;
        for at in 0..self.all.len() {
            self.home.pcs[at].reads = true;
            if !self.home.pcs[at].is_on {
                self.switch_pc(at, true);
            } else if !self.all[at].has_chat {
                self.start_chat(at);
            }
        }
    }

    fn check(&mut self) {
        let keeper = self.keepers()[0];
        let list = List::of(&self.home.pcs[keeper].center.devices);
        for at in 0..self.all.len() {
            let shown = self.all[at].screen.list.clone().sorted();
            shown.assert_same(&list, &format!("{at} of {keeper}"));
            let unit = self.all[at].screen.unit.clone().expect("a unit");
            let active = unit.managers.iter().find(|one| one.is_active);
            assert_eq!(active.map(|one| one.key), Some(self.key(keeper)), "{at}");
            let others = unit.managers.iter().filter(|one| !one.is_me);
            let mut others = others.filter(|one| at == keeper || one.is_active);
            assert!(others.all(|one| one.contact == Contact::Connected), "{at}");
            // The page that is open gets its news.
            let who = match at == keeper {
                true => Watcher::Here,
                false => Watcher::Manager(self.key(at)),
            };
            if let Some(page) = self.all[at].screen.page {
                let devices = &self.home.pcs[keeper].center.devices;
                assert!(devices.is_watched_by(who, page), "{at} of {keeper}");
            }
        }
        self.check_clicks();
    }

    /// Whether what people read about each of their clicks was true.
    fn check_clicks(&mut self) {
        let people = self.all.iter_mut();
        self.ended
            .extend(people.flat_map(|one| std::mem::take(&mut one.clicks)));
        let people = self.all.iter_mut();
        let same = people.flat_map(|one| std::mem::take(&mut one.without_id));
        self.ended_same.extend(same.map(|(_, same)| same));

        for same in self.ended_same.drain(..) {
            let (marks, others): (Vec<_>, Vec<_>) =
                same.marks.iter().partition(|mark| mark.is_some());
            let is_missing = |mark: &&&Option<String>| {
                let mark = mark.as_ref().unwrap();
                !self.was.contains(mark)
            };
            let missing = marks.iter().filter(is_missing).count();
            let (not, unknown) = (same.not, same.unknown);
            assert!(missing <= not + unknown, "{:?} is lost", same.marks);
            assert!(missing + others.len() >= not, "{:?} was done", same.marks);
        }

        // How often each device was told something, and how often it may have been.
        let mut told: BTreeMap<(usize, String), (usize, usize)> = BTreeMap::new();
        let ended = std::mem::take(&mut self.ended);
        for (id, click) in &ended {
            assert_ne!(click.fate, Fate::Open, "{id}: {:?}", click.request);
            *self.fates.entry(click.fate).or_default() += 1;
            if let Some(mark) = mark(&click.request) {
                let is_there = self.was.contains(&mark);
                match click.fate {
                    Fate::Done => assert!(is_there, "{id}: {:?}", click.request),
                    // An introduction can begin and fail later.
                    Fate::Not if !matches!(click.request, DevicesRequest::Introduce { .. }) => {
                        assert!(!is_there, "{id}: {:?}", click.request);
                    }
                    _ => {}
                }
            }
            let (device, order) = match &click.request {
                DevicesRequest::Switch { device, on, .. } => (device, format!("{on}")),
                DevicesRequest::Setup {
                    device,
                    setup: DeviceSetup::Rename(name),
                    ..
                } => (device, name.clone()),
                _ => continue,
            };
            let thing = (0..self.home.things.len()).find(|at| self.thing(*at) == *device);
            let Some(thing) = thing else { continue };
            let (least, most) = told.entry((thing, order)).or_default();
            *least += usize::from(click.fate == Fate::Done);
            *most += usize::from(click.fate != Fate::Not);
        }
        let mut carried_out: BTreeMap<(usize, String), usize> = BTreeMap::new();
        let things = self.home.things.iter_mut().enumerate();
        let orders = things.flat_map(|(at, thing)| {
            let did = std::mem::take(&mut thing.0.did);
            did.into_iter().map(move |request| (at, request))
        });
        for (thing, request) in orders {
            let order = match request {
                Request::Switch { on, .. } => format!("{on}"),
                Request::Rename(name) => {
                    let name = String::from(name.as_str());
                    self.names.insert(thing, name.clone());
                    name
                }
                _ => continue,
            };
            *carried_out.entry((thing, order)).or_default() += 1;
        }
        for (order, (least, _)) in &told {
            let count = carried_out.get(order).copied().unwrap_or_default();
            assert!(count >= *least, "{order:?}: {count}, not {least}");
        }
        for (order, count) in carried_out {
            let most = told.get(&order).map_or(0, |(_, most)| *most);
            let answers = ended.iter().map(|(_, one)| &one.answer).collect::<Vec<_>>();
            assert!(count <= most, "{order:?}: {count}, not {most}: {answers:?}");
        }
    }
}

impl Person {
    fn answered(&mut self, id: u32, event: &DevicesEvent) {
        let click = self.clicks.get_mut(&id);
        let click = click.unwrap_or_else(|| panic!("nobody asked this: {event:?}"));
        assert_eq!(click.fate, Fate::Open, "a second answer: {event:?}");
        click.answer = Some(event.clone());
        click.fate = match event {
            DevicesEvent::Failed { problem, .. } | DevicesEvent::NotIntroduced { problem, .. } => {
                match is_sure(problem) {
                    true => Fate::Not,
                    false => Fate::Unknown,
                }
            }
            DevicesEvent::NotPaired { problem, .. } => {
                assert_eq!(*problem, PairingProblem::Away);
                Fate::Unknown
            }
            DevicesEvent::State { on, .. } => {
                if let DevicesRequest::Switch { on: wanted, .. } = &click.request {
                    assert_eq!(on, wanted);
                }
                Fate::Done
            }
            _ => Fate::Done,
        };
    }
}
