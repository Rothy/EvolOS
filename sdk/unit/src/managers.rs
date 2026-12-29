//! The other managers of the unit: how one joins, and how the passive ones get
//! a copy of everything. Why it is built this way: docs/adr/0051-units.md
//!
//! Passive managers call the active one and stay connected. Only the network
//! cell carries the bytes, and all of them are encrypted.

mod copies;
mod direct;
mod joining;
mod leading;
mod parts;
mod places;

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::PublicKey;
use evolos_protocol::{
    Announcement, Changing, ConnectionEvent, Contact, FIRST_ACCEPTED, JoinProblem, Joining,
    MAX_LOST, RemoteRefusal, UnitConnectionEvent, UnitConnectionRequest, UnitInfo, unit_name,
};
use evolos_secure::{Call, FIRST, Identity, Meeting, Met, Random, SECOND, Step, accept};

use crate::{
    direct::{Answer, Call as Question, Place},
    follower::PartName,
    seat::Part,
    talk::{Arrived, Arriving, Heard, Leaving, Secured, Talk, frame, take_frame},
    unit::{Unit, Version},
};
use direct::{DIRECT, Direct};
use leading::{Callee, Handover};
use parts::{Parts, What};
use places::Reach;

/// Until the other side has answered.
const GREETING: Duration = Duration::from_secs(8);
/// How long two people may compare the digits.
const COMPARING: Duration = Duration::from_secs(180);
/// How long another EvolOS may use its one try.
const PERMISSION: Duration = Duration::from_secs(300);
/// How often a passive manager says what it has.
const PULSE: Duration = Duration::from_secs(10);
/// Without a word, the other side is gone.
const SILENCE: Duration = Duration::from_secs(25);
/// Before a passive manager looks for the active one again. It doubles.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LAST_PAUSE: Duration = Duration::from_secs(32);
/// More would not fit into the network cell.
const MOST_LINES: usize = 8;

/// The first byte of a connection says what the caller wants.
const TO_MEET: u8 = 1;
const TO_VISIT: u8 = 2;

/// What a person wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Find,
    /// The unit with this id.
    Join([u8; 16]),
    /// Another EvolOS may use its one try, and gets this name.
    Allow(String),
    SameDigits,
    StopJoining,
    Remove(PublicKey),
    Leave,
    ChangeActive(PublicKey),
    TakeOver,
    /// Only for the active manager: this member runs the part from now on.
    Run(PartName, PublicKey),
}

/// What a person should see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Unit(Option<UnitInfo>),
    Found {
        id: [u8; 16],
        name: String,
    },
    Searched,
    Joining(Joining),
    Changing(Changing),
    /// Another one took over in the meantime. This was only here, and so many
    /// more.
    Overruled {
        lost: Vec<String>,
        more: u16,
    },
}

/// What has to happen outside. `T` is what the part tells, see [`Part::Told`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act<T> {
    Network(UnitConnectionRequest),
    News(News),
    /// The state of the part is another one now.
    Changed(T),
    /// For the part with this name, from the same part on another EvolOS.
    Message {
        part: PartName,
        from: PublicKey,
        data: Vec<u8>,
    },
    /// A manager of the unit calls this EvolOS and has proved who it is. It waits for
    /// [`Managers::answer`] with the same number. A question that only a newer EvolOS
    /// understands does not come here: it gets [`RemoteRefusal::TooOld`] at once.
    Asked {
        id: u32,
        from: PublicKey,
        call: Question,
    },
    /// Whoever asked is gone or not in the unit any more, and the last answer was not
    /// given yet. From now on, nothing may happen because of this question.
    Gone {
        id: u32,
    },
    /// To a [`Managers::call`]. After `Ok` with [`Answer::Asks`], one more follows. `Err`
    /// is what this side found out: [`RemoteRefusal::Unreachable`],
    /// [`RemoteRefusal::TooOld`] or [`RemoteRefusal::NotNow`]. An answer that only a
    /// newer EvolOS understands is `Unreachable` too, because an order may have been
    /// carried out. Whether the answer fits the question is not checked here.
    Answered {
        id: u32,
        from: PublicKey,
        answer: Result<Answer, RemoteRefusal>,
    },
}

struct Line {
    id: u32,
    since: Duration,
    /// When the other side said something last.
    heard: Duration,
    received: Vec<u8>,
    /// Where the other side is, until it has proved who it is.
    place: Option<SocketAddr>,
    state: State,
}

enum State {
    /// Somebody called and has said nothing yet.
    Called,
    /// This side calls. Without a manager to visit, it wants to join.
    Opening(Option<Callee>),
    Meeting {
        meeting: Box<Meeting>,
        /// The other side has said something.
        is_answered: bool,
    },
    /// Two people look at the digits.
    Comparing {
        secured: Secured,
        /// The person here has agreed.
        here: bool,
        there: bool,
    },
    Calling(Box<Call>, Callee),
    Open(Box<Open>),
    /// One question and its answer, in either direction.
    Direct(Box<Direct>),
    /// Over. Only its line has to go.
    Done,
}

struct Open {
    secured: Secured,
    /// This side waits for the list.
    joins: bool,
    arriving: Option<(What, Arriving)>,
    leaving: Option<Leaving>,
    parts: Parts,
    /// What the passive manager on the other side knows of all places.
    places: Vec<Place>,
    pulse: Duration,
}

/// The one try that a person allowed.
struct Permission {
    name: String,
    until: Duration,
}

/// The unit that a person wants to join.
struct Wanted {
    unit: [u8; 16],
    /// Where it was not tried yet.
    places: Vec<SocketAddr>,
}

pub struct Managers<P: Part> {
    random: Random,
    has_network: bool,
    announced: Option<Announcement>,
    /// The network accepts connections.
    listens: bool,
    lines: Vec<Line>,
    /// Where connections come from that are not open yet.
    origins: Vec<(u32, SocketAddr)>,
    /// Where the other managers are.
    reach: Vec<Reach>,
    next: u32,
    permission: Option<Permission>,
    /// The name for the one that is being compared.
    newcomer: String,
    wanted: Option<Wanted>,
    handover: Option<Handover>,
    /// A person here wants this EvolOS to become the active manager. Until then,
    /// the active one has to answer.
    asked: Option<Duration>,
    /// Since when the network searches.
    searching: bool,
    /// A person wants to see what is found.
    is_asked: bool,
    found: Vec<(Announcement, SocketAddr)>,
    /// When to look for the active manager.
    due: Duration,
    /// Since the list here was the newest one.
    failures: u32,
    /// How often the active manager looked for another one that took over.
    looks_done: u32,
    told: Option<Option<UnitInfo>>,
    /// The stick here does not take the list.
    pub cannot_save: bool,
    acts: Vec<Act<P::Told>>,
}

impl<P: Part> Managers<P> {
    pub fn new(random: Random) -> Self {
        Managers {
            random,
            has_network: false,
            announced: None,
            listens: false,
            lines: Vec::new(),
            origins: Vec::new(),
            reach: Vec::new(),
            next: 0,
            permission: None,
            newcomer: String::new(),
            wanted: None,
            handover: None,
            asked: None,
            searching: false,
            is_asked: false,
            found: Vec::new(),
            due: Duration::ZERO,
            failures: 0,
            looks_done: 0,
            told: None,
            cannot_save: false,
            acts: Vec::new(),
        }
    }

    pub fn network_connected(&mut self, part: &mut P, now: Duration) -> Vec<Act<P::Told>> {
        let acts = self.network_lost(part, now);
        self.has_network = true;
        acts
    }

    /// The network cell is gone and has taken all lines with it.
    pub fn network_lost(&mut self, part: &mut P, now: Duration) -> Vec<Act<P::Told>> {
        self.has_network = false;
        self.announced = None;
        self.listens = false;
        self.origins.clear();
        for at in (0..self.lines.len()).rev() {
            self.lost(at, part, now);
        }
        self.searched();
        self.due = now;
        self.looks_done = 0;
        self.settle_parts(part);
        self.settle_calls(part, now);
        self.acts()
    }

    /// The chat is new. What it does not know about, nobody finishes.
    pub fn chat_connected(&mut self) -> Vec<Act<P::Told>> {
        self.is_asked = false;
        self.stop_joining();
        self.acts()
    }

    fn acts(&mut self) -> Vec<Act<P::Told>> {
        core::mem::take(&mut self.acts)
    }

    fn network(&mut self, request: UnitConnectionRequest) {
        self.acts.push(Act::Network(request));
    }

    fn joining(&mut self, joining: Joining) {
        self.acts.push(Act::News(News::Joining(joining)));
    }

    fn failed(&mut self, problem: JoinProblem) {
        self.joining(Joining::Failed(problem));
    }
}

/// What a person wants.
impl<P: Part> Managers<P> {
    pub fn order(
        &mut self,
        order: Order,
        part: &mut P,
        me: Option<&Identity>,
        now: Duration,
    ) -> Vec<Act<P::Told>> {
        match order {
            Order::Find => {
                self.is_asked = true;
                self.found.clear();
                if self.has_network {
                    self.find();
                } else {
                    self.searched();
                }
            }
            Order::Join(unit) => self.join(unit, part, me, now),
            Order::Allow(name) => self.allow(&name, part, me, now),
            Order::SameDigits => self.same_digits(part, now),
            Order::StopJoining => self.stop_joining(),
            Order::Remove(key) => {
                if part.seat_mut().own_unit().is_some() {
                    part.seat_mut().remove(key);
                    self.end_with(key);
                }
            }
            Order::Leave if part.seat().is_passive() => {
                self.say_goodbye(now);
                self.acts.push(Act::Changed(part.leave(now)));
            }
            Order::ChangeActive(key) => self.change_active(key, part, now),
            Order::TakeOver => self.take_over(part, now),
            Order::Run(PartName::Automation, key) => {
                if part.seat().can_run_on(key) {
                    part.seat_mut().run_on(key);
                }
            }
            // It runs nowhere.
            Order::Run(PartName::Computers, _) => {}
            // The active one cannot leave.
            Order::Leave => {}
        }
        self.settle_parts(part);
        self.settle_calls(part, now);
        self.acts()
    }

    fn find(&mut self) {
        if !self.searching {
            self.searching = true;
            self.network(UnitConnectionRequest::Find);
        }
    }

    fn open(&mut self, to: SocketAddr, callee: Option<Callee>, now: Duration) {
        self.open_with(to, State::Opening(callee), now);
    }

    fn open_with(&mut self, to: SocketAddr, state: State, now: Duration) {
        let id = self.number();
        self.add(id, Some(to), state, now);
        self.network(UnitConnectionRequest::Open { id, to });
    }

    fn number(&mut self) -> u32 {
        self.next = (self.next + 1) % FIRST_ACCEPTED;
        self.next
    }

    fn add(&mut self, id: u32, place: Option<SocketAddr>, state: State, now: Duration) {
        self.lines.push(Line {
            id,
            since: now,
            heard: now,
            received: Vec::new(),
            place,
            state,
        });
    }

    /// The active manager ends the lines, so that the last word arrives.
    fn say_goodbye(&mut self, now: Duration) {
        let mut messages = Vec::new();
        for line in self.lines.iter_mut().filter(|line| !line.is_direct()) {
            if let State::Open(open) = &mut line.state {
                messages.push((line.id, open.secured.write(&Talk::Leave)));
            }
            line.state = State::Done;
            line.since = now;
        }
        for (id, message) in messages {
            self.send(id, [message]);
        }
    }

    fn close(&mut self, id: u32) {
        self.lines.retain(|line| line.id != id);
        self.network(UnitConnectionRequest::Close { id });
    }

    fn send(&mut self, id: u32, data: impl IntoIterator<Item = Vec<u8>>) {
        for data in data {
            self.network(UnitConnectionRequest::Send { id, data });
        }
    }
}

/// What others do.
impl<P: Part> Managers<P> {
    pub fn event(
        &mut self,
        event: UnitConnectionEvent,
        part: &mut P,
        me: &Identity,
        now: Duration,
    ) -> Vec<Act<P::Told>> {
        match event {
            UnitConnectionEvent::Found { unit, at } => self.found(unit, at, part),
            UnitConnectionEvent::Searched => {
                self.searched();
                self.visit(part, now);
            }
            UnitConnectionEvent::Connection(ConnectionEvent::Opened { id }) => {
                self.opened(id, part, me, now);
            }
            UnitConnectionEvent::Connection(ConnectionEvent::Data { id, data }) => {
                if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
                    line.received.extend(data);
                    line.heard = now;
                }
                while self.read(id, part, me, now) {}
            }
            UnitConnectionEvent::Connection(
                ConnectionEvent::Closed { id } | ConnectionEvent::Offline { id },
            ) => {
                if let Some(at) = self.lines.iter().position(|line| line.id == id) {
                    self.lost(at, part, now);
                }
            }
            UnitConnectionEvent::CameFrom { id, at } => self.came_from(id, at),
            UnitConnectionEvent::Connection(_) => {}
        }
        self.settle_parts(part);
        self.settle_calls(part, now);
        self.acts()
    }

    fn found(&mut self, unit: Announcement, at: SocketAddr, part: &P) {
        if !self.searching || unit_name(&unit.name).as_ref() != Some(&unit.name) {
            return;
        }
        let is_known = self.found.iter().any(|(one, _)| one.id == unit.id);
        let is_own = part
            .seat()
            .unit()
            .is_some_and(|own| own.members.id == unit.id);
        if self.is_asked && !is_known && !is_own {
            self.acts.push(Act::News(News::Found {
                id: unit.id,
                name: unit.name.clone(),
            }));
        }
        self.may_be_active(&unit, at, part);
        self.found.push((unit, at));
    }

    fn searched(&mut self) {
        self.searching = false;
        if core::mem::take(&mut self.is_asked) {
            self.acts.push(Act::News(News::Searched));
        }
    }

    fn pause(&self) -> Duration {
        let pause = FIRST_PAUSE * (1 << self.failures.min(5));
        pause.min(LAST_PAUSE)
    }

    /// Whoever belongs to a unit can be called. What the caller may want follows from
    /// its first message.
    fn opened(&mut self, id: u32, part: &mut P, me: &Identity, now: Duration) {
        if id >= FIRST_ACCEPTED {
            let place = self.origin(id);
            if self.lines.len() < MOST_LINES && part.seat().unit().is_some() {
                self.add(id, place, State::Called, now);
            } else {
                self.network(UnitConnectionRequest::Close { id });
            }
            return;
        }
        let Some(line) = self.lines.iter_mut().find(|line| line.id == id) else {
            return;
        };
        let callee = match line.state {
            State::Opening(callee) => callee,
            State::Direct(_) => return self.direct_opened(id, part, me, now),
            _ => return,
        };
        let started = match callee {
            None => Meeting::call(me, self.random).map(|(meeting, first)| {
                line.state = State::Meeting {
                    meeting: meeting.into(),
                    is_answered: false,
                };
                [&[TO_MEET], &first[..]].concat()
            }),
            Some(callee) => Call::new(me, &callee.key.0, self.random).map(|(call, first)| {
                line.state = State::Calling(call.into(), callee);
                [&[TO_VISIT], &first[..]].concat()
            }),
        };
        match started {
            Ok(first) => self.send(id, [frame(&first)]),
            Err(_) => self.close(id),
        }
    }

    /// Reads the next message, if all of it is there.
    fn read(&mut self, id: u32, part: &mut P, me: &Identity, now: Duration) -> bool {
        let Some(at) = self.lines.iter().position(|line| line.id == id) else {
            return false;
        };
        let line = &mut self.lines[at];
        let message = match take_frame(&mut line.received) {
            Ok(Some(message)) => message,
            Ok(None) => return false,
            Err(_) => {
                self.break_off(at, part, now);
                return false;
            }
        };
        let is_fine = match core::mem::replace(&mut line.state, State::Done) {
            State::Called => self.called(id, &message, part, me, now),
            State::Meeting { meeting, .. } => self.meet(id, *meeting, &message, now),
            State::Comparing {
                secured,
                here,
                there,
            } => self.compared(id, (secured, here, there), &message, part, now),
            State::Calling(call, callee) => {
                self.answered(id, *call, callee.key, &message, part, now)
            }
            State::Open(open) => self.talk(id, open, &message, part, now),
            State::Direct(direct) => self.direct(id, direct, &message, part, now),
            // It talks although it is not its turn.
            State::Opening(_) | State::Done => false,
        };
        if !is_fine && let Some(at) = self.lines.iter().position(|line| line.id == id) {
            self.break_off(at, part, now);
        }
        is_fine
    }

    fn set(&mut self, id: u32, state: State) {
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.state = state;
        }
    }

    /// The first message of a caller.
    fn called(
        &mut self,
        id: u32,
        message: &[u8],
        part: &mut P,
        me: &Identity,
        now: Duration,
    ) -> bool {
        match message.split_first() {
            Some((&TO_MEET, first)) => {
                // Only the active manager lets somebody in.
                if part.seat_mut().own_unit().is_none() {
                    return false;
                }
                // Counts as the one try, whatever comes of it.
                let Some(permission) = self.permission.take() else {
                    return false;
                };
                self.newcomer = permission.name;
                let Ok(meeting) = Meeting::answer(me, self.random) else {
                    return false;
                };
                self.joining(Joining::Connecting);
                self.meet(id, meeting, first, now)
            }
            Some((&TO_VISIT, first)) => {
                let unit = part.seat_mut().own_unit().map(|unit| &*unit);
                let Some(secured) = self.accept(id, first, unit, me) else {
                    return false;
                };
                let other = secured.other;
                self.set(id, State::Open(Open::new(secured, false, now).into()));
                self.connected(id, other, part);
                true
            }
            Some((&DIRECT, first)) => {
                let Some(secured) = self.accept(id, first, part.seat().unit(), me) else {
                    return false;
                };
                self.direct_called(id, secured, now);
                true
            }
            _ => false,
        }
    }

    /// Only another manager of this unit gets an answer. Everybody else hears nothing.
    fn accept(
        &mut self,
        id: u32,
        first: &[u8],
        unit: Option<&Unit>,
        me: &Identity,
    ) -> Option<Secured> {
        let first = <&[u8; FIRST]>::try_from(first).ok()?;
        let unit = unit?;
        let is_other = |key: &[u8; 32]| key != me.public() && unit.members.knows(PublicKey(*key));
        let (connection, other, answer) = accept(me, first, self.random, is_other).ok()?;
        self.send(id, [frame(&answer)]);
        Some(Secured::new(connection, PublicKey(other)))
    }

    /// The active manager proves who it is.
    fn answered(
        &mut self,
        id: u32,
        call: Call,
        active: PublicKey,
        message: &[u8],
        part: &mut P,
        now: Duration,
    ) -> bool {
        let second = <&[u8; SECOND]>::try_from(message).ok();
        let Some(Ok(connection)) = second.map(|second| call.answered(second)) else {
            return false;
        };
        let mut secured = Secured::new(connection, active);
        let first = [self.knows_parts(), self.have(part)];
        self.send(id, first.map(|talk| secured.write(&talk)));
        self.set(id, State::Open(Open::new(secured, false, now).into()));
        self.connected(id, active, part);
        true
    }

    /// This side ends a line, because the other one talks nonsense or is silent.
    fn break_off(&mut self, at: usize, part: &mut P, now: Duration) {
        let id = self.lines[at].id;
        self.network(UnitConnectionRequest::Close { id });
        self.ended(at, JoinProblem::Nonsense, part, now);
    }

    /// The other side ended a line, or the network did.
    fn lost(&mut self, at: usize, part: &mut P, now: Duration) {
        self.ended(at, JoinProblem::Stopped, part, now);
    }

    fn ended(&mut self, at: usize, why: JoinProblem, part: &mut P, now: Duration) {
        let line = self.lines.remove(at);
        let is_called = line.id >= FIRST_ACCEPTED;
        let (id, since) = (line.id, line.since);
        let fail = |this: &mut Self, problem| {
            this.wanted = None;
            this.failed(problem);
        };
        match line.state {
            State::Opening(None) => self.try_next(now),
            State::Meeting { is_answered, .. } => {
                let is_refused = !is_called && !is_answered && why == JoinProblem::Stopped;
                let problem = if is_refused {
                    JoinProblem::NotAllowed
                } else {
                    why
                };
                fail(self, problem);
            }
            State::Comparing { .. } => fail(self, why),
            State::Open(open) if open.joins => fail(self, why),
            State::Open(open) => {
                part.seat_mut().seen(open.secured.other).contact = Contact::Lost(now);
                self.due = now + self.pause();
            }
            State::Calling(_, one) if one.is_expected && why == JoinProblem::Stopped => {
                part.seat_mut().seen(one.key).contact = Contact::Refused;
            }
            State::Direct(direct) => self.direct_ended((id, since), direct, why, now),
            _ => {}
        }
    }
}

/// What time brings.
impl<P: Part> Managers<P> {
    pub fn go_on(&mut self, part: &mut P, now: Duration) -> Vec<Act<P::Told>> {
        if self.permission.take_if(|one| now >= one.until).is_some() {
            self.failed(JoinProblem::TimedOut);
        }
        for at in (0..self.lines.len()).rev() {
            if now >= self.lines[at].ends() {
                let is_comparing = matches!(self.lines[at].state, State::Comparing { .. });
                let id = self.lines[at].id;
                self.network(UnitConnectionRequest::Close { id });
                let why = match is_comparing {
                    true => JoinProblem::TimedOut,
                    false => JoinProblem::Unreachable,
                };
                self.ended(at, why, part, now);
            }
        }
        self.hand_over(part, now);
        if part.seat_mut().take_challenge() {
            self.looks_done = 0;
            self.due = now;
        }
        if self.has_network {
            self.announce(part);
            self.share(part);
            self.share_parts(part);
            self.share_places(part);
            self.pulse(part, now);
            if self.looks(part) && now >= self.due {
                self.found.clear();
                self.find();
            }
        }
        self.settle_parts(part);
        self.settle_calls(part, now);
        let unit = part.seat().show(|key| part.known(key));
        if self.told.as_ref() != Some(&unit) {
            let is_first = self.told.replace(unit.clone()).is_none();
            self.acts
                .extend((!is_first).then_some(Act::News(News::Unit(unit))));
        }
        self.acts()
    }

    /// Only the active manager can be found. All others can be called too, but only
    /// directly.
    fn announce(&mut self, part: &mut P) {
        let is_member = part.seat().unit().is_some();
        if is_member && !self.listens {
            // Before the announcement ends. Otherwise it would take all lines with it.
            self.listens = true;
            self.network(UnitConnectionRequest::Listen(true));
        }
        let unit = part.seat_mut().own_unit().map(|unit| Announcement {
            id: unit.members.id,
            name: unit.members.name.clone(),
            number: unit.role.version.number,
        });
        if self.announced != unit {
            if unit.is_none() {
                self.permission = None;
                self.end_lines_of_others();
            }
            self.announced = unit.clone();
            self.network(UnitConnectionRequest::Announce(unit));
        }
        if !is_member && self.listens {
            self.listens = false;
            self.network(UnitConnectionRequest::Listen(false));
        }
    }

    /// Nobody follows this EvolOS any more. Whoever has not said yet what it wants can
    /// still ask directly.
    fn end_lines_of_others(&mut self) {
        let is_over = |line: &Line| {
            line.id >= FIRST_ACCEPTED && !line.is_direct() && !matches!(line.state, State::Called)
        };
        for line in self.lines.extract_if(.., |line| is_over(line)) {
            let close = UnitConnectionRequest::Close { id: line.id };
            self.acts.push(Act::Network(close));
        }
    }

    /// When [`Managers::go_on`] has something to do at the latest.
    pub fn deadline(&self, part: &P, now: Duration) -> Option<Duration> {
        let lines = self.lines.iter().map(|line| match &line.state {
            State::Open(open) if line.id < FIRST_ACCEPTED && open.arriving.is_none() => {
                open.pulse.min(line.ends())
            }
            _ => line.ends(),
        });
        let looks = self.looks(part);
        let permission = self.permission.as_ref().map(|one| one.until);
        let all = lines
            .chain(permission)
            .chain(self.asked)
            .chain(self.handover.as_ref().map(Handover::until))
            .chain(looks.then_some(self.due.max(now)));
        all.min()
    }
}

impl Line {
    /// The manager on the other side, if it has proved that.
    fn other(&self) -> Option<PublicKey> {
        match &self.state {
            State::Open(open) => Some(open.secured.other),
            _ => None,
        }
    }

    /// When this side stops waiting.
    fn ends(&self) -> Duration {
        match &self.state {
            State::Comparing { .. } => self.since + COMPARING,
            State::Open(_) => self.heard + SILENCE,
            State::Direct(direct) => direct.ends(self.since),
            _ => self.since + GREETING,
        }
    }
}

impl Open {
    fn new(secured: Secured, joins: bool, now: Duration) -> Open {
        Open {
            secured,
            joins,
            arriving: None,
            leaving: None,
            parts: Parts::default(),
            places: Vec::new(),
            pulse: now + PULSE,
        }
    }
}
