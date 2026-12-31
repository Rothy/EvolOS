//! The screen of another computer. The other computer, the manager of the cells and the
//! small cells are played here.

use evolos_devices::{Center, Effect};
use evolos_fake_device::random;

use super::*;

/// What the cell in the place of Automation sends in the test with QEMU.
#[allow(dead_code)]
#[path = "../../intruder/src/messages.rs"]
mod intruder;

type Units = Link<UnitConnectionEvent, UnitConnectionRequest>;
type Small = Link<SessionEvent, SessionRequest>;
type Events = Vec<(usize, UnitConnectionEvent)>;

/// A computer of which there are only the rules.
struct Peer {
    center: Center,
    chat: Vec<DevicesEvent>,
}

impl Peer {
    fn new(list: &[u8]) -> Peer {
        let mut center = Center::new(random);
        assert_eq!(center.loaded(list, true), Ok(true));
        center.automation_loaded(&[], true).unwrap();
        center.unit_loaded(&[], true).unwrap();
        center.set_version("0.8.0".into());
        let chat = Vec::new();
        Peer { center, chat }
    }
}

fn at(end: usize) -> SocketAddr {
    let place = format!("192.168.1.{}:{UNIT_PORT}", 10 + end);
    place.parse().unwrap()
}

/// Carries between two computers.
#[derive(Default)]
struct Net {
    /// The number of each line at both ends.
    lines: Vec<[u32; 2]>,
    accepted: [u32; 2],
    announced: [Option<Announcement>; 2],
    /// Lines that a small cell got.
    passed: [Vec<u32>; 2],
}

impl Net {
    /// Returns who hears what.
    fn request(&mut self, who: usize, request: UnitConnectionRequest) -> Events {
        let line = UnitConnectionEvent::Connection;
        let other = 1 - who;
        let mut events = Vec::new();
        match request {
            UnitConnectionRequest::Announce(unit) => self.announced[who] = unit,
            UnitConnectionRequest::Listen(_) => {}
            UnitConnectionRequest::Find => {
                if let Some(unit) = self.announced[other].clone() {
                    let at = at(other);
                    events.push((who, UnitConnectionEvent::Found { unit, at }));
                }
                events.push((who, UnitConnectionEvent::Searched));
            }
            UnitConnectionRequest::Open { id, .. } => {
                let there = FIRST_ACCEPTED + self.accepted[other];
                self.accepted[other] += 1;
                let mut ends = [there; 2];
                ends[who] = id;
                self.lines.push(ends);
                let (id, at) = (there, at(who).ip());
                events.push((other, UnitConnectionEvent::CameFrom { id, at }));
                for end in [other, who] {
                    let id = ends[end];
                    events.push((end, line(ConnectionEvent::Opened { id })));
                }
            }
            UnitConnectionRequest::Send { id, data } => {
                if let Some(ends) = self.lines.iter().find(|ends| ends[who] == id) {
                    let id = ends[other];
                    events.push((other, line(ConnectionEvent::Data { id, data })));
                }
            }
            UnitConnectionRequest::Close { id } => {
                let closed = self.lines.extract_if(.., |ends| ends[who] == id).next();
                if let Some(ends) = closed {
                    let id = ends[other];
                    events.push((other, line(ConnectionEvent::Closed { id })));
                }
            }
            UnitConnectionRequest::Pass { id } => self.passed[who].push(id),
        }
        events
    }
}

/// Two computers that join one unit.
struct Joining {
    all: [Peer; 2],
    net: Net,
    now: Duration,
}

impl Joining {
    /// What both have on their sticks then.
    fn lists() -> [Vec<u8>; 2] {
        let mut home = Joining {
            all: [Peer::new(&[]), Peer::new(&[])],
            net: Net::default(),
            now: Duration::from_secs(1),
        };
        for who in 0..2 {
            let effects = home.all[who].center.units_connected(home.now);
            home.follow(who, effects);
        }
        home.ask(0, DevicesRequest::StartUnit("Home".into()));
        home.ask(0, DevicesRequest::AllowJoin("Kitchen".into()));
        home.ask(1, DevicesRequest::FindUnits);
        let found = home.all[1].chat.iter().find_map(|event| match event {
            DevicesEvent::UnitFound { id, .. } => Some(*id),
            _ => None,
        });
        home.ask(1, DevicesRequest::JoinUnit(found.unwrap()));
        home.ask(0, DevicesRequest::SameDigits);
        home.ask(1, DevicesRequest::SameDigits);
        home.all.map(|peer| peer.center.devices.save())
    }

    fn follow(&mut self, who: usize, effects: Vec<Effect>) {
        let mut waiting: VecDeque<_> = effects.into_iter().map(|it| (who, it)).collect();
        while let Some((who, effect)) = waiting.pop_front() {
            match effect {
                Effect::Chat(event) => self.all[who].chat.push(event),
                Effect::Units(request) => {
                    for (to, event) in self.net.request(who, request) {
                        let effects = self.all[to].center.units(event, self.now);
                        waiting.extend(effects.into_iter().map(|it| (to, it)));
                    }
                }
                _ => {}
            }
        }
    }

    /// And three seconds pass.
    fn ask(&mut self, who: usize, request: DevicesRequest) {
        let effects = self.all[who].center.chat(request, self.now);
        self.follow(who, effects);
        for _ in 0..12 {
            self.now += Duration::from_millis(250);
            for who in 0..2 {
                let effects = self.all[who].center.go_on(self.now);
                self.follow(who, effects);
                while self.all[who].center.next_save().is_some() {}
            }
        }
    }
}

/// The real cell, in a unit with another computer.
struct Both {
    machine: Machine,
    units: Units,
    peer: Peer,
    net: Net,
    /// What the cell wants from the manager of the cells.
    orders: Vec<ToManager>,
    /// The keys of both.
    here: PublicKey,
    there: PublicKey,
}

impl Both {
    fn new() -> Both {
        let [mine, other] = Joining::lists();
        let mut machine = Machine::empty(Vec::new(), |_| mine);
        kernel(|kernel| kernel.now = Duration::from_secs(100));
        let storage = machine.storage.as_mut().unwrap();
        let (data, last) = (Vec::new(), true);
        storage.send(&DeviceListEvent::Unit { data, last }).unwrap();
        let mut clock: Link<TimeEvent, TimeRequest> = machine.connect(Service::Time);
        let time = TimeEvent::Time {
            started: 1_800_000_000_000,
            source: TimeSource::Network,
        };
        clock.send(&time).unwrap();
        // It would connect again.
        std::mem::forget(clock);
        let units = machine.connect(Service::UnitConnections);
        let mut peer = Peer::new(&other);
        let effects = peer.center.units_connected(now());
        let there = peer.center.own_key().unwrap();
        let members = &peer.center.devices.unit().unwrap().members.all;
        let here = members.iter().find(|it| it.key != there).unwrap().key;
        let mut both = Both {
            machine,
            units,
            peer,
            net: Net::default(),
            orders: Vec::new(),
            here,
            there,
        };
        both.peer_does(effects);
        both.pass(15);
        both
    }

    fn deliver(&mut self, events: Events) {
        for (to, event) in events {
            if to == 0 {
                self.units.send(&event).unwrap();
            } else {
                let effects = self.peer.center.units(event, now());
                self.peer_does(effects);
            }
        }
    }

    fn peer_does(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Units(request) => {
                    let events = self.net.request(1, request);
                    self.deliver(events);
                }
                Effect::Chat(event) => self.peer.chat.push(event),
                _ => {}
            }
        }
    }

    fn settle(&mut self) {
        for _ in 0..1000 {
            self.machine.turn();
            let mut is_new = self.machine.answer();
            while let Ok(Some((request, _))) = self.units.receive() {
                is_new = true;
                let events = self.net.request(0, request);
                self.deliver(events);
            }
            while let Ok(Some((order, _))) = self.machine.manager.receive() {
                is_new = true;
                self.orders.push(order);
            }
            let effects = self.peer.center.go_on(now());
            self.peer_does(effects);
            if !is_new {
                return;
            }
        }
        panic!("it never rests");
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds * 4 {
            kernel(|kernel| kernel.now += Duration::from_millis(250));
            self.settle();
        }
    }

    fn ask(&mut self, request: DevicesRequest) {
        self.machine.chat.as_mut().unwrap().send(&request).unwrap();
        self.settle();
    }

    fn peer_asks(&mut self, request: DevicesRequest) {
        let effects = self.peer.center.chat(request, now());
        self.peer_does(effects);
        self.settle();
    }

    /// What the manager of the cells does with a new small cell.
    fn small(&mut self, side: RemoteSide) -> Small {
        let link = self.machine.connect(Service::Session(side));
        self.settle();
        link
    }

    /// Whether each message about a session at this computer had an end.
    fn ends(&self) -> Vec<Option<RemoteEnd>> {
        let told = self.machine.told.iter();
        let ends = told.filter_map(|event| match event {
            DevicesEvent::Session(session) => Some(session.end.clone()),
            _ => None,
        });
        ends.collect()
    }
}

fn next(link: &mut Small) -> Option<SessionRequest> {
    link.receive().unwrap().map(|(request, _)| request)
}

fn see(to: PublicKey) -> DevicesRequest {
    open(to, What::See)
}

fn open(to: PublicKey, what: What) -> DevicesRequest {
    DevicesRequest::OpenRemote {
        id: 4,
        to,
        what,
        layout: "us".into(),
        instead: false,
    }
}

fn always() -> DevicesRequest {
    DevicesRequest::AllowRemote(RemoteChoice::new(Choice::Always, Choice::Never))
}

/// Also with mouse and keyboard.
fn always_all() -> DevicesRequest {
    DevicesRequest::AllowRemote(RemoteChoice::new(Choice::Always, Choice::Always))
}

/// The other one sees this screen, or operates this computer, until `finish` says how it
/// ends.
fn show(finish: fn(&mut Both, Small) -> RemoteEnd) {
    for what in [What::See, What::Operate] {
        show_for(what, finish);
    }
}

fn show_for(what: What, finish: fn(&mut Both, Small) -> RemoteEnd) {
    let mut both = Both::new();
    both.ask(always_all());
    both.orders.clear();
    both.peer_asks(open(both.here, what));
    assert_eq!(both.orders, [ToManager::OpenRemote(what)]);
    let mut small = both.small(RemoteSide::Shown);
    let Some(SessionRequest::Start(start)) = next(&mut small) else {
        panic!("it starts");
    };
    assert_eq!(start.what, what);
    assert!(both.net.passed[0].is_empty(), "only once it works");
    small.send(&SessionEvent::Works).unwrap();
    both.settle();
    assert_eq!(both.net.passed.each_ref().map(Vec::len), [1, 1]);
    assert_eq!(both.ends(), [None]);
    both.pass(3);

    let end = finish(&mut both, small);
    both.settle();
    assert_eq!(both.ends(), [None, Some(end.clone())]);
    assert_eq!(both.orders.last(), Some(&ToManager::CloseRemote));
    both.machine.told.clear();
    both.ask(DevicesRequest::ReadVisits);
    let visits = both.machine.told.iter().find_map(|event| match event {
        DevicesEvent::Visits { visits, last: true } => Some(visits),
        _ => None,
    });
    let [visit] = &visits.unwrap()[..] else {
        panic!("one visit");
    };
    assert_eq!((visit.seconds, &visit.end), (Some(3), &Some(end)));
    assert_eq!(visit.what, what);
    assert!(visit.began.unwrap() > 1_800_000_100, "with the date");
    both.pass(5);
    let until = both.machine.cell.until;
    assert!(until.is_none_or(|until| until > now()), "it sleeps");
}

/// The manager of the cells has already ended the small cell then.
#[test]
fn a_stop_at_the_screen_counts_as_one() {
    show(|both, small| {
        let stopped = FromManager::RemoteStopped;
        both.machine.manager.send(&stopped).unwrap();
        drop(small);
        RemoteEnd::StoppedThere
    });
}

#[test]
fn a_small_cell_that_falls_over_ends_the_session() {
    show(|_, small| {
        drop(small);
        RemoteEnd::Fault
    });
}

#[test]
fn the_other_one_leaves() {
    show(|_, mut small| {
        let closed = SessionEvent::Ended(RemoteEnd::Closed);
        small.send(&closed).unwrap();
        drop(small);
        RemoteEnd::Closed
    });
}

#[test]
fn a_stop_in_the_chat_reaches_the_small_cell() {
    show(|both, mut small| {
        both.ask(DevicesRequest::CloseRemote(RemoteSide::Shown));
        let end = RemoteEnd::StoppedThere;
        assert_eq!(next(&mut small), Some(SessionRequest::End(end.clone())));
        small.send(&SessionEvent::Ended(end.clone())).unwrap();
        both.settle();
        assert!(small.receive().is_err(), "nobody needs it any more");
        end
    });
}

/// The X in the bar, with the mouse of the other computer.
#[test]
fn whoever_operates_closes_it_without_a_stop() {
    show_for(What::Operate, |both, mut small| {
        both.ask(DevicesRequest::CloseFromAfar);
        let end = RemoteEnd::Closed;
        assert_eq!(next(&mut small), Some(SessionRequest::End(end.clone())));
        small.send(&SessionEvent::Ended(end.clone())).unwrap();
        both.settle();
        assert!(small.receive().is_err(), "nobody needs it any more");
        end
    });
}

#[test]
fn less_than_at_the_start_ends_it() {
    show_for(What::Operate, |both, mut small| {
        // Seeing is still allowed, but this is more.
        both.ask(always());
        let end = RemoteEnd::Choice;
        assert_eq!(next(&mut small), Some(SessionRequest::End(end.clone())));
        small.send(&SessionEvent::Ended(end.clone())).unwrap();
        end
    });
}

/// The manager of the cells hears of it only if this computer allows it.
#[test]
fn whoever_may_only_see_never_gets_mouse_and_keyboard() {
    let mut both = Both::new();
    both.ask(always());
    both.orders.clear();
    both.peer_asks(open(both.here, What::Operate));
    both.pass(3);
    assert_eq!(both.orders, []);
    let refused = RemoteAway::Refused(RemoteRefusal::Never);
    let refused = DevicesEvent::Away {
        id: 4,
        state: refused,
    };
    assert!(both.peer.chat.contains(&refused), "{:?}", both.peer.chat);
}

/// It has the channel of Automation, and says there what others may say on theirs.
#[test]
fn an_intruder_can_neither_begin_nor_end_a_session() {
    for what in [What::See, What::Operate] {
        intrude(what);
    }
}

fn intrude(what: What) {
    let mut both = Both::new();
    both.ask(always_all());
    both.orders.clear();
    let attack = |both: &mut Both| {
        let control: Link<ControlRequest, ControlEvent> = both.machine.connect(Service::Control);
        let mut random = intruder::Random::new();
        let nonsense = intruder::nonsense(&mut random);
        let messages = nonsense.into_iter().chain(intruder::foreign());
        for message in messages.filter(|it| it.len() <= api::MAX_MESSAGE) {
            // It may close the channel, and then nothing arrives any more.
            let _ = control.handle().offer(&message, &mut None);
            both.settle();
        }
    };
    attack(&mut both);
    assert!(both.orders.is_empty() && both.ends().is_empty());
    both.peer_asks(open(both.here, what));
    let mut small = both.small(RemoteSide::Shown);
    assert!(matches!(next(&mut small), Some(SessionRequest::Start(_))));
    small.send(&SessionEvent::Works).unwrap();
    both.settle();
    attack(&mut both);
    assert_eq!(both.ends(), [None], "it goes on");
    assert_eq!(both.orders, [ToManager::OpenRemote(what)]);
    assert_eq!(next(&mut small), None);
}

#[test]
fn a_person_here_sees_the_other_one() {
    let mut both = Both::new();
    both.peer_asks(always());
    let mut old = both.small(RemoteSide::Looker);
    let mut view = both.small(RemoteSide::Looker);
    assert!(old.receive().is_err(), "the newer one counts");
    both.ask(see(both.there));
    assert_eq!(next(&mut view), None, "not before the other one says yes");
    let (shown, works) = (RemoteSide::Shown, SessionEvent::Works);
    let effects = both.peer.center.session_connected(shown, now());
    both.peer_does(effects);
    let effects = both.peer.center.session(shown, works, now());
    both.peer_does(effects);
    both.settle();
    assert!(matches!(next(&mut view), Some(SessionRequest::Start(_))));
    view.send(&SessionEvent::Works).unwrap();
    both.pass(2);
    drop(view);
    both.settle();
    let told = both.machine.told.iter();
    let away = told.filter_map(|event| match event {
        DevicesEvent::Away { id: 4, state } => Some(state.clone()),
        _ => None,
    });
    let expected = [
        RemoteAway::Calls,
        RemoteAway::Open(What::See),
        RemoteAway::Ended(RemoteEnd::Fault),
    ];
    assert_eq!(away.collect::<Vec<_>>(), expected);
}
