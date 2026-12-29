//! A part that has nothing to do with devices: one text that all EvolOS of a
//! unit share. The encryption is real, the network exists only in memory.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::PublicKey;
use evolos_protocol::{
    Announcement, Changing, ConnectionEvent, FIRST_ACCEPTED, Joining, UNIT_PORT,
    UnitConnectionEvent, UnitConnectionRequest,
};
use evolos_secure::Identity;

use crate::{Act, Managers, News, Order, Part, Seat, Unit, Unreadable};

const STEP: Duration = Duration::from_millis(250);

fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

#[derive(Default)]
struct Note {
    seat: Seat,
    text: String,
}

impl Part for Note {
    /// The new text.
    type Told = String;

    const MOST: usize = 10_000;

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

struct Pc {
    note: Note,
    managers: Managers<Note>,
    me: Identity,
    announced: Option<Announcement>,
    is_on: bool,
    news: Vec<News>,
}

struct Home {
    pcs: [Pc; 2],
    /// Who called with which number, and the number on the other side.
    lines: Vec<[(usize, u32); 2]>,
    calls: u32,
    now: Duration,
}

fn address(pc: usize) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, pc as u8 + 1], UNIT_PORT))
}

impl Home {
    fn new() -> Home {
        let pc = |_| {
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
                is_on: true,
                news: Vec::new(),
            }
        };
        Home {
            pcs: [0, 1].map(pc),
            lines: Vec::new(),
            calls: 0,
            now: Duration::ZERO,
        }
    }

    /// The first one founds a unit, and the second one joins it.
    fn together() -> Home {
        let mut home = Home::new();
        home.pcs[0].note.seat.start("Home", Some([7; 16]));
        home.write(0, "milk");
        home.pass(1);
        home.order(0, Order::Allow("Attic".into()));
        home.order(1, Order::Find);
        home.order(1, Order::Join([7; 16]));
        for pc in [0, 1] {
            let digits = |news: &News| matches!(news, News::Joining(Joining::Digits(_)));
            assert!(home.pcs[pc].news.iter().any(digits));
        }
        home.order(0, Order::SameDigits);
        home.order(1, Order::SameDigits);
        home.pass(4);
        home
    }

    fn key(&self, pc: usize) -> PublicKey {
        PublicKey(*self.pcs[pc].me.public())
    }

    fn write(&mut self, pc: usize, text: &str) {
        self.pcs[pc].note.text = text.into();
    }

    fn order(&mut self, pc: usize, order: Order) {
        let it = &mut self.pcs[pc];
        let acts = it
            .managers
            .order(order, &mut it.note, Some(&it.me), self.now);
        self.carry(pc, acts);
    }

    fn pass(&mut self, steps: u32) {
        for _ in 0..steps {
            self.now += STEP;
            for pc in 0..self.pcs.len() {
                let it = &mut self.pcs[pc];
                if !it.is_on {
                    continue;
                }
                let text = it.note.text.clone();
                let write = |unit: &Unit| postcard::to_allocvec(&(unit, &text)).unwrap();
                it.note.seat.count_changes(write, || 1);
                let acts = it.managers.go_on(&mut it.note, self.now);
                self.carry(pc, acts);
            }
        }
    }

    fn turn_off(&mut self, pc: usize) {
        self.pcs[pc].is_on = false;
        self.pcs[pc].announced = None;
        let mut events = VecDeque::new();
        for [caller, called] in core::mem::take(&mut self.lines) {
            let (other, id) = if caller.0 == pc { called } else { caller };
            events.push_back((other, ConnectionEvent::Closed { id }));
        }
        while let Some((pc, event)) = events.pop_front() {
            self.tell(pc, UnitConnectionEvent::Connection(event));
        }
    }

    /// Without the lines that it had.
    fn turn_on(&mut self, pc: usize) {
        let it = &mut self.pcs[pc];
        it.is_on = true;
        let acts = it.managers.network_connected(&mut it.note, self.now);
        self.carry(pc, acts);
    }

    fn tell(&mut self, pc: usize, event: UnitConnectionEvent) {
        let it = &mut self.pcs[pc];
        if it.is_on {
            let acts = it.managers.event(event, &mut it.note, &it.me, self.now);
            self.carry(pc, acts);
        }
    }

    fn carry(&mut self, pc: usize, acts: Vec<Act<String>>) {
        for act in acts {
            match act {
                Act::Network(request) => self.network(pc, request),
                Act::News(news) => self.pcs[pc].news.push(news),
                Act::Changed(text) => assert_eq!(text, self.pcs[pc].note.text),
                Act::Message { .. } => {}
            }
        }
    }

    fn network(&mut self, pc: usize, request: UnitConnectionRequest) {
        let connection = UnitConnectionEvent::Connection;
        match request {
            UnitConnectionRequest::Announce(unit) => self.pcs[pc].announced = unit,
            UnitConnectionRequest::Find => {
                if let Some(unit) = self.pcs[1 - pc].announced.clone() {
                    let at = address(1 - pc);
                    self.tell(pc, UnitConnectionEvent::Found { unit, at });
                }
                self.tell(pc, UnitConnectionEvent::Searched);
            }
            UnitConnectionRequest::Open { id, to } => {
                assert_eq!(to, address(1 - pc));
                if self.pcs[1 - pc].announced.is_none() {
                    return self.tell(pc, connection(ConnectionEvent::Closed { id }));
                }
                self.calls += 1;
                let accepted = FIRST_ACCEPTED + self.calls;
                self.lines.push([(pc, id), (1 - pc, accepted)]);
                self.tell(1 - pc, connection(ConnectionEvent::Opened { id: accepted }));
                self.tell(pc, connection(ConnectionEvent::Opened { id }));
            }
            UnitConnectionRequest::Send { id, data } => {
                if let Some((other, id)) = self.other_end(pc, id) {
                    self.tell(other, connection(ConnectionEvent::Data { id, data }));
                }
            }
            UnitConnectionRequest::Close { id } => {
                let other = self.other_end(pc, id);
                self.lines.retain(|line| !line.contains(&(pc, id)));
                if let Some((other, id)) = other {
                    self.tell(other, connection(ConnectionEvent::Closed { id }));
                }
            }
        }
    }

    fn other_end(&self, pc: usize, id: u32) -> Option<(usize, u32)> {
        let line = self.lines.iter().find(|line| line.contains(&(pc, id)))?;
        line.iter().find(|end| **end != (pc, id)).copied()
    }

    /// Which of them believe to be active, and the number.
    fn active(&mut self) -> Vec<(usize, u32)> {
        let all = self.pcs.iter_mut().enumerate();
        all.filter_map(|(at, pc)| Some((at, pc.note.seat.own_unit()?.role.version.number)))
            .collect()
    }

    fn texts(&self) -> [&str; 2] {
        [&self.pcs[0].note.text, &self.pcs[1].note.text]
    }
}

#[test]
fn a_part_without_devices_is_copied() {
    let mut home = Home::together();
    assert_eq!(home.active(), [(0, 1)]);
    assert_eq!(home.texts(), ["milk", "milk"]);
    home.write(0, "milk and bread");
    home.pass(4);
    assert_eq!(home.texts(), ["milk and bread", "milk and bread"]);
}

#[test]
fn a_part_without_devices_changes_its_active_one() {
    let mut home = Home::together();
    let members = |home: &Home| home.pcs.each_ref().map(|pc| pc.note.seat.unit().cloned());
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
    let mut home = Home::together();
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
