//! An EvolOS from before the parts that follow device management, in one unit with
//! new ones. Its messages are a copy from then. What it does with them is told
//! shorter, but it is as strict: whatever it does not expect ends the line.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::PublicKey;
use evolos_protocol::{
    Announcement, ChangeProblem, ConnectionEvent, FIRST_ACCEPTED, Joining, UnitConnectionEvent,
    UnitConnectionRequest,
};
use evolos_secure::{Call, Connection, EXTRA, FIRST, Identity, Meeting, SECOND, Step, accept};
use serde::{Deserialize, Serialize};

use super::{Home, Note, Pc, random};
use crate::{
    Act, News, Order, PartName, Unit, Version,
    talk::{PART, WINDOW, frame, take_frame},
};

const PULSE: Duration = Duration::from_secs(10);

/// All that it can say and understand.
#[derive(Debug, Serialize, Deserialize)]
enum Talk {
    Agreed,
    Have {
        version: Option<Version>,
        cannot_save: bool,
    },
    Newest,
    List(u32),
    Part(Vec<u8>),
    More,
    Leave,
    Known(Option<u16>),
    AskLead,
    NotNow(ChangeProblem),
    Lead(Version),
    Leads(u32),
}

enum State {
    Called,
    Opening(Option<PublicKey>),
    Meeting(Box<Meeting>),
    Calling(Box<Call>, PublicKey),
    Comparing,
    Open,
}

struct Line {
    id: u32,
    received: Vec<u8>,
    state: State,
    secured: Option<(Connection, PublicKey)>,
    has: Option<Version>,
    /// The other side has to say something about the list.
    is_leaving: bool,
    arriving: Option<(usize, Vec<u8>)>,
    pulse: Duration,
}

#[derive(Default)]
pub struct Old {
    pub unit: Option<Unit>,
    /// The version of the list goes up if the text is another one.
    shared: String,
    lines: Vec<Line>,
    next: u32,
    announced: Option<Announcement>,
    newcomer: Option<String>,
    wanted: Option<[u8; 16]>,
    found: Vec<(Announcement, SocketAddr)>,
    is_searching: bool,
    /// The digits are the same, says the person here.
    has_agreed: bool,
    /// What it did not understand or expect.
    confused: Vec<String>,
    acts: Vec<Act<String>>,
}

impl Line {
    fn new(id: u32, state: State) -> Line {
        Line {
            id,
            received: Vec::new(),
            state,
            secured: None,
            has: None,
            is_leaving: false,
            arriving: None,
            pulse: Duration::ZERO,
        }
    }
}

impl Old {
    fn network(&mut self, request: UnitConnectionRequest) {
        self.acts.push(Act::Network(request));
    }

    fn say(&mut self, line: &mut Line, talk: &Talk) {
        let (connection, _) = line.secured.as_mut().unwrap();
        let plain = postcard::to_allocvec(talk).unwrap();
        let mut sent = alloc::vec![0; plain.len() + EXTRA];
        let data = frame(connection.write(&plain, &mut sent).unwrap());
        self.network(UnitConnectionRequest::Send { id: line.id, data });
    }

    fn leads(&self, me: &Identity) -> bool {
        let mut unit = self.unit.iter();
        unit.any(|unit| unit.role.active.0 == *me.public())
    }

    fn version(&self) -> Option<Version> {
        self.unit.as_ref().map(|unit| unit.role.version)
    }

    fn have(&self) -> Talk {
        Talk::Have {
            version: self.version(),
            cannot_save: false,
        }
    }

    pub fn order(&mut self, order: Order, me: &Identity) -> Vec<Act<String>> {
        match order {
            Order::Allow(name) => self.newcomer = Some(name),
            Order::Find => self.network(UnitConnectionRequest::Find),
            Order::Join(id) => {
                self.wanted = Some(id);
                self.call(None);
            }
            Order::SameDigits => {
                self.has_agreed = true;
                let mut lines = core::mem::take(&mut self.lines);
                for line in &mut lines {
                    if matches!(line.state, State::Comparing) && line.id < FIRST_ACCEPTED {
                        self.say(line, &Talk::Agreed);
                    }
                }
                self.lines = lines;
            }
            Order::ChangeActive(key) => {
                let leads = self.leads(me);
                let version = self.version();
                let mut lines = core::mem::take(&mut self.lines);
                for line in &mut lines {
                    let is_it = line
                        .secured
                        .as_ref()
                        .is_some_and(|(_, other)| *other == key);
                    if leads && is_it {
                        assert_eq!(line.has, version, "it is ready");
                        self.say(line, &Talk::Lead(version.unwrap()));
                    } else if !leads {
                        self.say(line, &Talk::AskLead);
                    }
                }
                self.lines = lines;
            }
            order => panic!("{order:?}"),
        }
        core::mem::take(&mut self.acts)
    }

    /// Calls the unit where it was found.
    fn call(&mut self, active: Option<PublicKey>) {
        let id = self
            .wanted
            .or(self.unit.as_ref().map(|unit| unit.members.id));
        let mut found = self.found.iter();
        if let Some(&(_, to)) = found.find(|(one, _)| Some(one.id) == id) {
            self.next += 1;
            let id = self.next;
            self.lines.push(Line::new(id, State::Opening(active)));
            self.network(UnitConnectionRequest::Open { id, to });
        }
    }

    pub fn go_on(&mut self, note: &Note, me: &Identity, now: Duration) -> Vec<Act<String>> {
        let leads = self.leads(me);
        if leads && self.shared != note.text {
            self.shared = note.text.clone();
            let version = &mut self.unit.as_mut().unwrap().role.version;
            version.counter += 1;
            version.stamp = version.stamp.wrapping_add(77);
        }
        let unit = self.unit.as_ref().filter(|_| leads);
        let announced = unit.map(|unit| Announcement {
            id: unit.members.id,
            name: unit.members.name.clone(),
            number: unit.role.version.number,
        });
        if announced != self.announced {
            self.announced = announced.clone();
            if announced.is_none() {
                self.lines.retain(|line| line.id < FIRST_ACCEPTED);
            }
            self.network(UnitConnectionRequest::Announce(announced));
        }
        let mut lines = core::mem::take(&mut self.lines);
        for line in lines
            .iter_mut()
            .filter(|line| matches!(line.state, State::Open))
        {
            if line.id < FIRST_ACCEPTED {
                if line.arriving.is_none() && now >= line.pulse {
                    line.pulse = now + PULSE;
                    self.say(line, &self.have());
                }
            } else if line.has != self.version() && !line.is_leaving {
                let unit = self.unit.as_ref().unwrap();
                let list = postcard::to_allocvec(&(unit, &note.text)).unwrap();
                assert!(list.len() <= PART * WINDOW, "long lists are not told here");
                self.say(line, &Talk::List(list.len() as u32));
                for part in list.chunks(PART) {
                    self.say(line, &Talk::Part(part.into()));
                }
                line.is_leaving = true;
            }
        }
        self.lines = lines;
        if self.unit.is_some() && !leads && self.lines.is_empty() && !self.is_searching {
            self.is_searching = true;
            self.found.clear();
            self.network(UnitConnectionRequest::Find);
        }
        core::mem::take(&mut self.acts)
    }

    pub fn event(
        &mut self,
        event: UnitConnectionEvent,
        note: &mut Note,
        me: &Identity,
    ) -> Vec<Act<String>> {
        match event {
            UnitConnectionEvent::Found { unit, at } => self.found.push((unit, at)),
            UnitConnectionEvent::Searched => {
                if core::mem::take(&mut self.is_searching) {
                    self.call(self.unit.as_ref().map(|unit| unit.role.active));
                }
            }
            UnitConnectionEvent::Connection(ConnectionEvent::Opened { id }) => {
                self.opened(id, me);
            }
            UnitConnectionEvent::Connection(ConnectionEvent::Data { id, data }) => {
                let Some(at) = self.lines.iter().position(|line| line.id == id) else {
                    return Vec::new();
                };
                let mut line = self.lines.swap_remove(at);
                line.received.extend(data);
                let mut is_fine = true;
                while is_fine && let Some(message) = take_frame(&mut line.received).ok().unwrap() {
                    is_fine = self.read(&mut line, &message, note, me);
                }
                match is_fine {
                    true => self.lines.push(line),
                    false => self.network(UnitConnectionRequest::Close { id }),
                }
            }
            UnitConnectionEvent::Connection(ConnectionEvent::Closed { id }) => {
                self.lines.retain(|line| line.id != id);
            }
            UnitConnectionEvent::Connection(event) => panic!("{event:?}"),
            // Its network does not say it.
            UnitConnectionEvent::CameFrom { .. } => {}
        }
        core::mem::take(&mut self.acts)
    }

    fn opened(&mut self, id: u32, me: &Identity) {
        if id >= FIRST_ACCEPTED {
            return self.lines.push(Line::new(id, State::Called));
        }
        let mut lines = self.lines.iter_mut();
        let line = lines.find(|line| line.id == id).unwrap();
        let State::Opening(active) = line.state else {
            panic!("it was opened twice");
        };
        let first = match active {
            None => {
                let (meeting, first) = Meeting::call(me, random).ok().unwrap();
                line.state = State::Meeting(meeting.into());
                [&[1], &first[..]].concat()
            }
            Some(active) => {
                let (call, first) = Call::new(me, &active.0, random).ok().unwrap();
                line.state = State::Calling(call.into(), active);
                [&[2], &first[..]].concat()
            }
        };
        let data = frame(&first);
        self.network(UnitConnectionRequest::Send { id, data });
    }

    fn read(&mut self, line: &mut Line, message: &[u8], note: &mut Note, me: &Identity) -> bool {
        match core::mem::replace(&mut line.state, State::Open) {
            State::Called if message[0] == 1 => {
                let meeting = Meeting::answer(me, random).ok().unwrap();
                self.meet(line, meeting, &message[1..]);
                true
            }
            // It knows only these two.
            State::Called if message[0] != 2 => false,
            State::Called => {
                let first = <&[u8; FIRST]>::try_from(&message[1..]).unwrap();
                let unit = self.unit.as_ref().unwrap();
                let knows = |key: &[u8; 32]| unit.members.knows(PublicKey(*key));
                let Ok((connection, other, answer)) = accept(me, first, random, knows) else {
                    return false;
                };
                line.secured = Some((connection, PublicKey(other)));
                let (id, data) = (line.id, frame(&answer));
                self.network(UnitConnectionRequest::Send { id, data });
                true
            }
            State::Meeting(meeting) => {
                self.meet(line, *meeting, message);
                true
            }
            State::Calling(call, active) => {
                let second = <&[u8; SECOND]>::try_from(message).unwrap();
                let connection = call.answered(second).ok().unwrap();
                line.secured = Some((connection, active));
                self.say(line, &self.have());
                true
            }
            State::Opening(_) => false,
            state @ (State::Comparing | State::Open) => {
                let (connection, _) = line.secured.as_mut().unwrap();
                let mut plain = alloc::vec![0; message.len()];
                let plain = connection.read(message, &mut plain).ok().unwrap();
                let is_comparing = matches!(state, State::Comparing);
                line.state = state;
                let is_fine = match postcard::from_bytes(plain) {
                    Ok(talk) if is_comparing => self.compared(line, talk),
                    Ok(talk) => self.hear(line, talk, note, me),
                    Err(_) => false,
                };
                if !is_fine {
                    self.confused.push(alloc::format!("{plain:?}"));
                }
                is_fine
            }
        }
    }

    fn meet(&mut self, line: &mut Line, mut meeting: Meeting, message: &[u8]) {
        let last = match meeting.receive(message).ok().unwrap() {
            Step::Send(next) => {
                line.state = State::Meeting(meeting.into());
                Some(next)
            }
            Step::Met(met, last) => {
                line.secured = Some((met.connection, PublicKey(met.other)));
                line.state = State::Comparing;
                let digits = News::Joining(Joining::Digits(met.digits));
                self.acts.push(Act::News(digits));
                last
            }
        };
        if let Some(last) = last {
            let (id, data) = (line.id, frame(&last));
            self.network(UnitConnectionRequest::Send { id, data });
        }
    }

    /// The tests ask the person at the active manager first.
    fn compared(&mut self, line: &mut Line, talk: Talk) -> bool {
        line.state = State::Open;
        match talk {
            Talk::Agreed if line.id >= FIRST_ACCEPTED && self.has_agreed => {
                let (_, other) = line.secured.as_ref().unwrap();
                let name = self.newcomer.take().unwrap();
                let unit = self.unit.as_mut().unwrap();
                assert!(unit.members.add(*other, name));
                unit.role.version.counter += 1;
                true
            }
            Talk::List(size) if line.id < FIRST_ACCEPTED && self.has_agreed => {
                line.arriving = Some((size as usize, Vec::new()));
                true
            }
            _ => false,
        }
    }

    fn hear(&mut self, line: &mut Line, talk: Talk, note: &mut Note, me: &Identity) -> bool {
        let is_active = line.id >= FIRST_ACCEPTED;
        let other = line.secured.as_ref().unwrap().1;
        match talk {
            Talk::Have { version, .. } if is_active => {
                line.is_leaving = false;
                line.has = version;
                if version == self.version() {
                    self.say(line, &Talk::Newest);
                    self.say(line, &Talk::Known(None));
                }
            }
            Talk::AskLead if is_active => {
                let version = self.version().unwrap();
                self.say(line, &Talk::Lead(version));
            }
            Talk::Leads(number) if is_active => {
                let role = &mut self.unit.as_mut().unwrap().role;
                assert_eq!(role.version.number + 1, number);
                role.lead(other, number, 0);
            }
            Talk::Newest | Talk::Known(_) if !is_active => {}
            Talk::List(size) if !is_active => {
                line.arriving = Some((size as usize, Vec::new()));
            }
            Talk::Part(part) if !is_active => {
                let Some((size, mut list)) = line.arriving.take() else {
                    return false;
                };
                list.extend(part);
                if list.len() < size {
                    line.arriving = Some((size, list));
                    return true;
                }
                let (unit, text): (Unit, String) = postcard::from_bytes(&list).unwrap();
                assert!(unit.is_valid() && unit.role.active == other);
                (self.unit, self.wanted) = (Some(unit), None);
                (self.shared, note.text) = (text.clone(), text);
                self.say(line, &self.have());
            }
            Talk::Lead(version) if !is_active => {
                assert_eq!(self.version(), Some(version));
                let role = &mut self.unit.as_mut().unwrap().role;
                role.lead(PublicKey(*me.public()), version.number + 1, 5);
                self.say(line, &Talk::Leads(version.number + 1));
            }
            _ => return false,
        }
        true
    }
}

impl Home {
    /// The one with this number is an old one, the others have read their stick.
    /// The first one starts the unit, and the others join it.
    pub fn with_old(count: usize, old: usize) -> Home {
        let mut home = Home::new(count);
        for (at, pc) in home.pcs.iter_mut().enumerate() {
            match at == old {
                true => pc.old = Some(Old::default()),
                false => pc.note.seat.load_follower(&[]).unwrap(),
            }
        }
        let me = home.key(0);
        match &mut home.pcs[0].old {
            Some(old) => old.unit = Unit::start("Home", [7; 16], me),
            None => home.pcs[0].note.seat.start("Home", Some([7; 16])),
        }
        home.write(0, "milk");
        home.pass(1);
        for pc in 1..count {
            home.join(pc);
        }
        home.pass(4);
        home
    }

    fn unit(&self, pc: usize) -> Option<&Unit> {
        let pc: &Pc = &self.pcs[pc];
        match &pc.old {
            Some(old) => old.unit.as_ref(),
            None => pc.note.seat.unit(),
        }
    }

    /// All have the list of this one, and nobody heard what it does not know.
    pub fn assert_same(&self, active: usize, text: &str) {
        for pc in 0..self.pcs.len() {
            assert_eq!(self.unit(pc), self.unit(active), "{pc}");
            assert_eq!(self.pcs[pc].note.text, text, "{pc}");
            let confused = self.pcs[pc].old.iter().flat_map(|old| &old.confused);
            assert_eq!(confused.collect::<Vec<_>>(), Vec::<&String>::new());
        }
        assert_eq!(self.unit(active).unwrap().role.active, self.key(active));
    }

    fn state(&self, pc: usize) -> &[u8] {
        self.pcs[pc].note.seat.follower().unwrap().state()
    }

    fn change(&mut self, from: usize, to: usize) {
        self.order(from, Order::ChangeActive(self.key(to)));
        self.pass(80);
    }
}

#[test]
fn an_old_member_works_as_before() {
    let mut home = Home::with_old(3, 1);
    home.assert_same(0, "milk");
    let calls = home.calls;
    for text in ["bread", "eggs"] {
        home.write(0, text);
        assert!(home.pcs[0].note.seat.keep(text.into()));
        home.pass(100);
        home.assert_same(0, text);
        assert_eq!(home.state(2), text.as_bytes());
    }
    assert_eq!(home.calls, calls, "all lines are still the first ones");
    let [old, new] = [1, 2].map(|pc| home.key(pc));
    assert_eq!(home.pcs[0].way(old), None);
    assert!(home.pcs[0].way(new).is_some());
    // A message for it has no way, and it cannot get the role.
    let Pc { managers, note, .. } = &mut home.pcs[0];
    let acts = managers.send_message(PartName::Automation, old, b"1", note);
    assert_eq!(acts, []);
    home.order(0, Order::Run(PartName::Automation, old));
    assert_eq!(home.pcs[0].note.seat.runs_on(), Some(home.key(0)));
    let shown = home.pcs[0].note.seat.show(|_| None).unwrap().managers;
    let can = shown.iter().map(|one| one.can_run_automation);
    assert_eq!(can.collect::<Vec<bool>>(), [false, false, true]);
}

#[test]
fn an_old_active_manager_works_as_before() {
    let mut home = Home::with_old(3, 0);
    home.assert_same(0, "milk");
    let calls = home.calls;
    for text in ["bread", "eggs"] {
        home.write(0, text);
        home.pass(100);
        home.assert_same(0, text);
    }
    assert_eq!(home.calls, calls, "all lines are still the first ones");
    let old = home.key(0);
    for pc in [1, 2] {
        assert_eq!(home.pcs[pc].way(old), None);
        assert!(!home.pcs[pc].note.seat.runs_here());
    }
}

/// The old one goes on between the sign that it does not know and what follows.
#[test]
fn an_old_active_manager_takes_the_sign_for_another_list() {
    let mut home = Home::with_old(2, 0);
    let calls = home.calls;
    home.restart(1);
    for _ in 0..200 {
        home.now += super::STEP;
        home.go_on(1);
        home.go_on(0);
        while home.deliver_next().is_some() {
            home.go_on(0);
        }
    }
    home.assert_same(0, "milk");
    assert_eq!(home.calls, calls + 1);
}

/// It would end the line at a word that it does not know. Whoever only waits for its first
/// word does no harm.
#[test]
fn an_old_one_never_gets_a_word_of_the_desk() {
    for old in [0, 1] {
        let mut home = Home::with_old(3, old);
        let calls = home.calls;
        for text in ["bread", "eggs"] {
            home.write(0, text);
            home.pass(100);
            home.assert_same(0, text);
        }
        assert_eq!(home.calls, calls, "all lines are still the first ones");
        // Only two new ones talk, as soon as one of them is the active one.
        assert_eq!(home.desk_way(0, 1), None);
        assert_eq!(home.desk_way(0, 2).is_some(), old == 1);
        assert_eq!(home.desk_way(1, 0).is_some(), old == 0, "it waits");
    }
}

/// From a new one to the old one and back, on either side.
#[test]
fn an_old_one_and_a_new_one_change_places() {
    for count in [2, 3] {
        for asks_there in [false, true] {
            let mut home = Home::with_old(count, 1);
            assert!(home.pcs[0].note.seat.keep(b"on".into()));
            home.pass(4);
            for (from, to, text) in [(0, 1, "bread"), (1, 0, "eggs")] {
                let at = if asks_there { to } else { from };
                home.change(at, to);
                home.write(to, text);
                home.pass(80);
                home.assert_same(to, text);
            }
            assert_eq!(home.unit(0).unwrap().role.version.number, 3);
            assert_eq!(home.state(0), b"on");
        }
    }
}

/// The record names a new one, and the old one never hears of it.
#[test]
fn a_part_that_runs_elsewhere_survives_an_old_active_manager() {
    let mut home = Home::with_old(3, 1);
    let third = home.key(2);
    home.order(0, Order::Run(PartName::Automation, third));
    home.pass(4);
    assert!(home.pcs[2].note.seat.runs_here());
    home.change(0, 1);
    assert_eq!(home.pcs[2].way(home.key(1)), None);
    home.change(1, 0);
    home.assert_same(0, "milk");
    for pc in [0, 2] {
        assert_eq!(home.pcs[pc].note.seat.runs_on(), Some(third));
    }
    assert!(home.pcs[0].way(third).is_some());
}
