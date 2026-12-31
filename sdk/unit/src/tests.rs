//! A part that has nothing to do with devices: one text that all EvolOS of a
//! unit share. The encryption is real, the network exists only in memory.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{cell::Cell, net::SocketAddr, time::Duration};
use evolos_device::PublicKey;
use evolos_protocol::{
    Announcement, Changing, ConnectionEvent, FIRST_ACCEPTED, Joining, RemoteEnd, RemoteRefusal,
    UNIT_PORT, UnitConnectionEvent, UnitConnectionRequest,
};
use evolos_secure::Identity;

mod old;

use crate::{
    Act, Answer, Call, Follower, Managers, News, Order, Part, PartName, Seat, Unit, Unreadable,
};

const STEP: Duration = Duration::from_millis(250);

/// Not random, but not the same twice, so that a failure comes again.
pub(crate) fn random(bytes: &mut [u8]) -> bool {
    // It is `const`, but Clippy does not see that on Windows.
    thread_local! {
        #[allow(clippy::missing_const_for_thread_local)]
        static COUNT: Cell<u64> = const { Cell::new(7) };
    }
    for byte in bytes {
        let count = COUNT.replace(COUNT.get() + 1);
        // Mixed well: with only a few different stamps, two states of a long story
        // would have the same version.
        let mixed = count.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        *byte = (mixed >> 40) as u8;
    }
    true
}

#[derive(Default)]
pub(crate) struct Note {
    pub seat: Seat,
    text: String,
}

impl Part for Note {
    /// The new text.
    type Told = String;

    const MOST: usize = 100_000;

    fn seat(&self) -> &Seat {
        &self.seat
    }

    fn seat_mut(&mut self) -> &mut Seat {
        &mut self.seat
    }

    fn adopt(
        &mut self,
        state: &[u8],
        from: PublicKey,
        unit_id: [u8; 16],
        _: Duration,
    ) -> Result<(String, Option<Vec<String>>), Unreadable> {
        let (unit, text): (Unit, String) = postcard::from_bytes(state).map_err(|_| Unreadable)?;
        if !unit.is_valid() || !self.seat.accepts(&unit, from, unit_id) {
            return Err(Unreadable);
        }
        let was_active = self.seat.own_unit().is_some();
        self.seat = self.seat.with_copy(unit);
        let old = core::mem::replace(&mut self.text, text.clone());
        let lost = (old != text).then_some(old).into_iter().collect();
        Ok((text, was_active.then_some(lost)))
    }

    fn leave(&mut self, _: Duration) -> String {
        self.seat = self.seat.left();
        self.text.clear();
        String::new()
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn has_orders(&self) -> bool {
        false
    }

    fn known(&self, _: PublicKey) -> Option<u16> {
        None
    }
}

pub(crate) struct Pc {
    pub note: Note,
    pub managers: Managers<Note>,
    pub me: Identity,
    pub announced: Option<Announcement>,
    /// Others can connect, also without an announcement.
    pub listens: bool,
    is_on: bool,
    pub news: Vec<News>,
    /// From Automation on another EvolOS.
    pub messages: Vec<(PublicKey, Vec<u8>)>,
    /// For the desk, with the line on which it came.
    pub at_desk: Vec<(PublicKey, u32, Vec<u8>)>,
    /// Direct calls: who asked it what, which of them went away, and what others
    /// answered.
    pub asked: Vec<(u32, PublicKey, Call)>,
    pub gone: Vec<u32>,
    pub answered: Vec<(u32, PublicKey, Result<Answer, RemoteRefusal>)>,
    /// What became of connections that were passed on.
    pub over: Vec<(u32, RemoteEnd)>,
    /// Everything that it wanted from the network, but not what it sent.
    pub requests: Vec<UnitConnectionRequest>,
    /// How many messages it sent on each line.
    pub sent: Vec<(u32, usize)>,
    /// It is an EvolOS from before, and only the text is in its note.
    old: Option<old::Old>,
}

pub(crate) struct Home {
    pub pcs: Vec<Pc>,
    /// Who called with which number, and the number on the other side.
    lines: Vec<[(usize, u32); 2]>,
    calls: u32,
    pub now: Duration,
    /// What has not arrived yet, and at which PC. On each line, the order stays.
    on_way: VecDeque<(usize, UnitConnectionEvent)>,
    /// The line breaks after so many more messages of this PC.
    pub breaks: Option<(usize, usize)>,
    /// Its power goes instead, and it starts again.
    pub restarts: bool,
    /// Then these files are from before, see [`Home::stick_with`].
    pub old_files: Option<(Stick, [bool; 2])>,
    /// Whoever hears something goes on at once, before the next message arrives.
    pub is_busy: bool,
    /// Somebody calls another one directly.
    pub has_calls: bool,
    /// The ends of connections that somebody else has now, with what arrived there.
    pub passed: Vec<(usize, u32, Vec<u8>)>,
    /// Nobody answers there, not even with a no.
    pub silent: Vec<SocketAddr>,
    /// Nothing that it still wanted to do happens.
    without_power: Option<usize>,
}

/// What an EvolOS has after a start. The list and the follower are two files, so
/// each of them can be older than the other one.
#[derive(Clone)]
pub(crate) struct Stick {
    pub list: (Option<Unit>, String),
    pub follower: Option<Vec<u8>>,
}

pub(crate) fn address(pc: usize) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, pc as u8 + 1], UNIT_PORT))
}

impl Pc {
    fn new() -> Pc {
        let me = Identity::new(random).ok().unwrap();
        let mut note = Note::default();
        note.seat.set_me(PublicKey(*me.public()));
        let mut managers = Managers::new(random);
        managers.network_connected(&mut note, Duration::ZERO);
        Pc {
            note,
            managers,
            me,
            announced: None,
            listens: false,
            is_on: true,
            news: Vec::new(),
            messages: Vec::new(),
            at_desk: Vec::new(),
            asked: Vec::new(),
            gone: Vec::new(),
            answered: Vec::new(),
            over: Vec::new(),
            requests: Vec::new(),
            sent: Vec::new(),
            old: None,
        }
    }

    fn is_reachable(&self) -> bool {
        self.listens || self.announced.is_some()
    }

    /// For Automation.
    pub fn way(&self, to: PublicKey) -> Option<u32> {
        self.managers.way(PartName::Automation, to, &self.note)
    }
}

impl Home {
    fn new(count: usize) -> Home {
        Home {
            pcs: (0..count).map(|_| Pc::new()).collect(),
            lines: Vec::new(),
            calls: 0,
            now: Duration::ZERO,
            on_way: VecDeque::new(),
            breaks: None,
            restarts: false,
            old_files: None,
            is_busy: false,
            has_calls: false,
            passed: Vec::new(),
            silent: Vec::new(),
            without_power: None,
        }
    }

    /// The first one founds a unit, and nobody has joined it.
    pub fn founded(count: usize) -> Home {
        let mut home = Home::new(count);
        home.pcs[0].note.seat.start("Home", Some([7; 16]));
        home.write(0, "milk");
        home.pass(1);
        home
    }

    /// The first one founds a unit, and the others join it.
    pub fn together(count: usize) -> Home {
        let mut home = Home::founded(count);
        for pc in 1..count {
            home.join(pc);
        }
        home
    }

    pub fn join(&mut self, pc: usize) {
        self.compare(pc);
        self.order(0, Order::SameDigits);
        self.order(pc, Order::SameDigits);
        self.pass(4);
    }

    /// Both screens show the digits, and nobody has agreed yet.
    pub fn compare(&mut self, pc: usize) {
        self.order(0, Order::Allow("Attic".into()));
        self.order(pc, Order::Find);
        self.order(pc, Order::Join([7; 16]));
        for pc in [0, pc] {
            let digits = |news: &News| matches!(news, News::Joining(Joining::Digits(_)));
            assert!(self.pcs[pc].news.iter().any(digits));
        }
    }

    pub fn key(&self, pc: usize) -> PublicKey {
        PublicKey(*self.pcs[pc].me.public())
    }

    pub fn write(&mut self, pc: usize, text: &str) {
        self.pcs[pc].note.text = text.into();
    }

    pub fn order(&mut self, pc: usize, order: Order) {
        self.decide(pc, order);
        self.deliver();
    }

    /// What it sends stays on its way.
    pub fn decide(&mut self, pc: usize, order: Order) {
        let it = &mut self.pcs[pc];
        let acts = match &mut it.old {
            Some(old) => old.order(order, &it.me),
            None => it
                .managers
                .order(order, &mut it.note, Some(&it.me), self.now),
        };
        self.carry(pc, acts);
    }

    pub fn pass(&mut self, steps: u32) {
        for _ in 0..steps {
            self.now += STEP;
            for pc in 0..self.pcs.len() {
                self.go_on(pc);
                self.deliver();
            }
        }
    }

    /// What it sends stays on its way.
    pub fn go_on(&mut self, pc: usize) {
        let it = &mut self.pcs[pc];
        if let Some(old) = &mut it.old {
            let acts = old.go_on(&it.note, &it.me, self.now);
            self.carry(pc, acts);
        } else if it.is_on {
            let text = it.note.text.clone();
            let write = |unit: &Unit| postcard::to_allocvec(&(unit, &text)).unwrap();
            let mut stamp = [0; 4];
            assert!(random(&mut stamp));
            let stamp = u32::from_be_bytes(stamp);
            it.note.seat.count_changes(write, || stamp);
            let before = it.managers.copies();
            let acts = it.managers.go_on(&mut it.note, self.now);
            self.assert_list_was_first(pc, &before);
            self.carry(pc, acts);
        }
    }

    pub fn turn_off(&mut self, pc: usize) {
        self.pcs[pc].is_on = false;
        self.pcs[pc].announced = None;
        self.pcs[pc].listens = false;
        self.on_way.retain(|(to, _)| *to != pc);
        let is_its = |line: &mut [(usize, u32); 2]| line.iter().any(|end| end.0 == pc);
        for [caller, called] in self.lines.extract_if(.., is_its) {
            let (other, id) = if caller.0 == pc { called } else { caller };
            let closed = UnitConnectionEvent::Connection(ConnectionEvent::Closed { id });
            self.on_way.push_back((other, closed));
        }
        self.deliver();
    }

    /// Without the lines that it had.
    pub fn turn_on(&mut self, pc: usize) {
        let it = &mut self.pcs[pc];
        it.is_on = true;
        let acts = it.managers.network_connected(&mut it.note, self.now);
        self.carry(pc, acts);
        self.deliver();
    }

    fn tell(&mut self, pc: usize, event: UnitConnectionEvent) {
        self.on_way.push_back((pc, event));
    }

    pub fn deliver(&mut self) {
        loop {
            if let Some(pc) = self.without_power.take() {
                let stick = match self.old_files.take() {
                    Some((before, is_old)) => self.stick_with(pc, before, is_old),
                    None => self.stick(pc),
                };
                self.restart_with(pc, stick);
            }
            let Some(pc) = self.deliver_next() else {
                return;
            };
            if self.is_busy && self.without_power != Some(pc) {
                self.go_on(pc);
            }
        }
    }

    /// Everything that it knows now.
    pub fn stick(&self, pc: usize) -> Stick {
        let note = &self.pcs[pc].note;
        Stick {
            list: (note.seat.unit().cloned(), note.text.clone()),
            follower: note.seat.follower().map(Follower::write),
        }
    }

    /// The same, but the list or the follower is from before.
    pub fn stick_with(&self, pc: usize, before: Stick, is_old: [bool; 2]) -> Stick {
        let now = self.stick(pc);
        let [is_list_old, is_follower_old] = is_old;
        Stick {
            list: if is_list_old { before.list } else { now.list },
            follower: match is_follower_old {
                true => before.follower,
                false => now.follower,
            },
        }
    }

    /// All of it was on its stick. Its lines are gone.
    pub fn restart(&mut self, pc: usize) {
        self.restart_with(pc, self.stick(pc));
    }

    /// The power went before the stick had what is newer than this.
    pub fn restart_with(&mut self, pc: usize, stick: Stick) {
        self.turn_off(pc);
        let it = &mut self.pcs[pc];
        let (unit, text) = stick.list;
        let mut seat = Seat::default().with_unit(unit);
        seat.set_me(PublicKey(*it.me.public()));
        if let Some(follower) = stick.follower {
            seat.load_follower(&follower).unwrap();
        }
        it.note = Note { seat, text };
        it.managers = Managers::new(random);
        self.turn_on(pc);
    }

    /// Somebody in between changes what arrives next at this PC.
    pub fn change_next(&mut self, change: impl FnOnce(usize, &mut Vec<u8>)) {
        if let Some((pc, event)) = self.on_way.front_mut()
            && let UnitConnectionEvent::Connection(ConnectionEvent::Data { data, .. }) = event
        {
            change(*pc, data);
        }
    }

    /// At which PC something arrived.
    pub fn deliver_next(&mut self) -> Option<usize> {
        let (pc, event) = self.on_way.pop_front()?;
        self.arrived(pc, event);
        Some(pc)
    }

    /// What was sent last overtakes what comes from others.
    pub fn deliver_last(&mut self) {
        let (pc, event) = self.on_way.pop_back().unwrap();
        self.arrived(pc, event);
    }

    fn arrived(&mut self, pc: usize, event: UnitConnectionEvent) {
        if let UnitConnectionEvent::Connection(ConnectionEvent::Data { id, data }) = &event
            && let Some((.., heard)) = self
                .passed
                .iter_mut()
                .find(|(of, one, _)| (*of, one) == (pc, id))
        {
            heard.extend(data);
            return;
        }
        let it = &mut self.pcs[pc];
        if let Some(old) = &mut it.old {
            let acts = old.event(event, &mut it.note, &it.me);
            self.carry(pc, acts);
        } else if it.is_on {
            let acts = it.managers.event(event, &mut it.note, &it.me, self.now);
            self.carry(pc, acts);
        }
    }

    pub fn carry(&mut self, pc: usize, acts: Vec<Act<String>>) {
        for act in acts {
            if self.without_power == Some(pc) {
                return;
            }
            match act {
                Act::Network(request) => self.network(pc, request),
                Act::News(news) => self.pcs[pc].news.push(news),
                Act::Changed(text) => assert_eq!(text, self.pcs[pc].note.text),
                Act::Message {
                    part: PartName::Desk,
                    from,
                    line,
                    data,
                } => self.pcs[pc].at_desk.push((from, line, data)),
                Act::Message { from, data, .. } => self.pcs[pc].messages.push((from, data)),
                act => {
                    assert!(self.has_calls, "nobody calls another one directly");
                    let pc = &mut self.pcs[pc];
                    match act {
                        Act::Asked { id, from, call } => pc.asked.push((id, from, call)),
                        Act::Gone { id } => pc.gone.push(id),
                        Act::Answered { id, from, answer } => {
                            pc.answered.push((id, from, answer));
                        }
                        Act::Over { id, why } => pc.over.push((id, why)),
                        act => unreachable!("{act:?}"),
                    }
                }
            }
        }
    }

    pub fn network(&mut self, pc: usize, request: UnitConnectionRequest) {
        let connection = UnitConnectionEvent::Connection;
        match &request {
            UnitConnectionRequest::Send { id, .. } => {
                let sent = &mut self.pcs[pc].sent;
                match sent.iter_mut().find(|(one, _)| one == id) {
                    Some((_, count)) => *count += 1,
                    None => sent.push((*id, 1)),
                }
            }
            request => self.pcs[pc].requests.push(request.clone()),
        }
        match request {
            UnitConnectionRequest::Announce(unit) => {
                self.pcs[pc].announced = unit;
                self.end_accepted(pc);
            }
            UnitConnectionRequest::Find => {
                for other in (0..self.pcs.len()).filter(|other| *other != pc) {
                    if let Some(unit) = self.pcs[other].announced.clone() {
                        let at = address(other);
                        self.tell(pc, UnitConnectionEvent::Found { unit, at });
                    }
                }
                self.tell(pc, UnitConnectionEvent::Searched);
            }
            UnitConnectionRequest::Open { id, to } => {
                if self.silent.contains(&to) {
                    return;
                }
                let mut all = 0..self.pcs.len();
                let other = all.find(|other| address(*other) == to).unwrap();
                if !self.pcs[other].is_reachable() {
                    return self.tell(pc, connection(ConnectionEvent::Closed { id }));
                }
                self.calls += 1;
                let accepted = FIRST_ACCEPTED + self.calls;
                self.lines.push([(pc, id), (other, accepted)]);
                let came = UnitConnectionEvent::CameFrom {
                    id: accepted,
                    at: address(pc).ip(),
                };
                self.tell(other, came);
                self.tell(other, connection(ConnectionEvent::Opened { id: accepted }));
                self.tell(pc, connection(ConnectionEvent::Opened { id }));
            }
            UnitConnectionRequest::Send { id, data } => {
                if let Some((who, count)) = &mut self.breaks
                    && *who == pc
                {
                    if *count == 0 {
                        self.breaks = None;
                        if self.restarts {
                            self.without_power = Some(pc);
                            return;
                        }
                        return self.cut(pc, id);
                    }
                    *count -= 1;
                }
                if let Some((other, id)) = self.other_end(pc, id) {
                    self.tell(other, connection(ConnectionEvent::Data { id, data }));
                }
            }
            UnitConnectionRequest::Listen(listens) => {
                self.pcs[pc].listens = listens;
                self.end_accepted(pc);
            }
            UnitConnectionRequest::Close { id } => {
                let other = self.other_end(pc, id);
                self.lines.retain(|line| !line.contains(&(pc, id)));
                if let Some((other, id)) = other {
                    self.tell(other, connection(ConnectionEvent::Closed { id }));
                }
            }
            UnitConnectionRequest::Pass { id } => {
                assert!(self.other_end(pc, id).is_some(), "there is no connection");
                self.passed.push((pc, id, Vec::new()));
            }
        }
    }

    /// What others opened ends as soon as nobody can connect any more.
    fn end_accepted(&mut self, pc: usize) {
        if !self.pcs[pc].is_reachable() {
            let is_called = |line: &&[(usize, u32); 2]| line[1].0 == pc;
            let called = self.lines.iter().filter(is_called).map(|line| line[1].1);
            for id in called.collect::<Vec<u32>>() {
                self.cut(pc, id);
            }
        }
    }

    /// The network ends a line for both. What was sent before still arrives.
    pub fn cut(&mut self, pc: usize, id: u32) {
        let other = self.other_end(pc, id);
        self.lines.retain(|line| !line.contains(&(pc, id)));
        for (pc, id) in other.into_iter().chain([(pc, id)]) {
            let closed = ConnectionEvent::Closed { id };
            self.tell(pc, UnitConnectionEvent::Connection(closed));
        }
    }

    /// How much has not arrived yet.
    pub fn waiting(&self) -> usize {
        self.on_way.len()
    }

    pub fn other_end(&self, pc: usize, id: u32) -> Option<(usize, u32)> {
        let line = self.lines.iter().find(|line| line.contains(&(pc, id)))?;
        line.iter().find(|end| **end != (pc, id)).copied()
    }

    /// How many calls there were.
    pub fn calls(&self) -> u32 {
        self.calls
    }

    /// Which of them believe to be active, and the number.
    pub fn active(&mut self) -> Vec<(usize, u32)> {
        let all = self.pcs.iter_mut().enumerate();
        all.filter_map(|(at, pc)| Some((at, pc.note.seat.own_unit()?.role.version.number)))
            .collect()
    }

    pub fn texts(&self) -> Vec<&str> {
        self.pcs.iter().map(|pc| pc.note.text.as_str()).collect()
    }
}

#[test]
fn a_part_without_devices_is_copied() {
    let mut home = Home::together(2);
    assert_eq!(home.active(), [(0, 1)]);
    assert_eq!(home.texts(), ["milk", "milk"]);
    home.write(0, "milk and bread");
    home.pass(4);
    assert_eq!(home.texts(), ["milk and bread", "milk and bread"]);
}

#[test]
fn a_part_without_devices_changes_its_active_one() {
    let mut home = Home::together(2);
    let members = |home: &Home| {
        let units = home.pcs.iter().map(|pc| pc.note.seat.unit().cloned());
        units.collect::<Vec<Option<Unit>>>()
    };
    let before = members(&home);
    home.order(1, Order::ChangeActive(home.key(1)));
    home.pass(40);
    assert_eq!(home.active(), [(1, 2)]);
    assert!(home.pcs[1].news.contains(&News::Changing(Changing::Done)));
    // Only the role is another one.
    for (old, new) in before.iter().zip(members(&home)) {
        assert_eq!(old.as_ref().unwrap().members, new.unwrap().members);
    }
    home.write(1, "eggs");
    home.pass(40);
    assert_eq!(home.texts(), ["eggs", "eggs"]);
}

#[test]
fn a_part_without_devices_survives_a_failure() {
    let mut home = Home::together(2);
    home.turn_off(0);
    home.write(0, "only here");
    home.order(1, Order::TakeOver);
    home.write(1, "eggs");
    home.pass(4);
    assert_eq!(home.active().len(), 2);
    home.turn_on(0);
    home.pass(300);
    assert_eq!(home.active(), [(1, 2)]);
    assert_eq!(home.texts(), ["eggs", "eggs"]);
    let lost = News::Overruled {
        lost: Vec::from(["only here".into()]),
        more: 0,
    };
    assert!(home.pcs[0].news.contains(&lost));
}
