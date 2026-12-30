//! Several EvolOS in one home network without a router.

use super::{Line, link_local};
use crate::{Side, lines::Network};
use core::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};
use evolos_protocol::{
    Address, Addressing, Announcement, ConnectionEvent, FIRST_ACCEPTED, UNIT_PORT,
    UnitConnectionEvent as Event,
};

mod passed;

const STEP: Duration = Duration::from_millis(50);

/// The first part of an address says who it is.
fn hardware(who: u8) -> [u8; 6] {
    [2, 0, 0, 0, 1, who]
}

fn four(who: u8) -> Ipv4Addr {
    Ipv4Addr::new(192, 168, 1, who)
}

fn six_of(who: u8) -> SocketAddr {
    SocketAddr::new(link_local(hardware(who)).into(), UNIT_PORT)
}

fn four_of(who: u8) -> SocketAddr {
    SocketAddr::new(four(who).into(), UNIT_PORT)
}

struct Home {
    all: Vec<Network>,
    now: Duration,
    /// Frames that carry UDP to the port of multicast DNS.
    said: usize,
}

impl Home {
    /// Numbered from 1 on, each with both kinds of addresses.
    fn new(count: u8) -> Home {
        let start = |who| {
            let addressing = Addressing::Fixed {
                address: Address {
                    ip: four(who),
                    prefix: 24,
                },
                router: None,
                names: None,
            };
            let mut one = Network::single(hardware(who), who.into());
            one.set(addressing, None, Duration::ZERO);
            one.set_cable(true, Duration::ZERO);
            one
        };
        let mut home = Home {
            all: (1..=count).map(start).collect(),
            now: Duration::ZERO,
            said: 0,
        };
        home.pass(1);
        home
    }

    fn one(&mut self, who: u8) -> &mut Network {
        &mut self.all[usize::from(who) - 1]
    }

    fn pass(&mut self, seconds: u64) {
        self.pass_for(Duration::from_secs(seconds));
    }

    fn pass_for(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.now += STEP;
            for at in 0..self.all.len() {
                self.all[at].poll(self.now);
                for frame in self.all[at].frames() {
                    let port = 5353u16.to_be_bytes();
                    let is_said = frame.get(36..38) == Some(&port[..])
                        || frame[12..14] == [0x86, 0xDD] && frame.get(56..58) == Some(&port[..]);
                    self.said += usize::from(is_said);
                    // Like a card that lets through all groups.
                    for (_, other) in self.all.iter_mut().enumerate().filter(|(it, _)| *it != at) {
                        let is_for_it =
                            frame[0] & 1 == 1 || frame[..6] == other.all[0].line.hardware_address;
                        if is_for_it {
                            other.hear(frame.clone());
                        }
                    }
                }
            }
        }
    }

    fn events(&mut self, who: u8) -> Vec<Event> {
        self.one(who).take_unit_events(usize::MAX)
    }

    fn announce(&mut self, who: u8, unit: Option<Announcement>) {
        let now = self.now;
        self.one(who).announce(unit, now);
    }

    fn listen(&mut self, who: u8, is_wanted: bool) {
        self.one(who).listen(is_wanted);
    }

    fn find(&mut self, who: u8) -> Vec<Event> {
        let now = self.now;
        self.one(who).find_units(now);
        self.pass(4);
        self.events(who)
    }

    /// What `to` learns about a new connection from `from`.
    fn connect(&mut self, from: u8, id: u32, to: SocketAddr) -> Vec<Event> {
        let now = self.now;
        self.one(from).open_unit(id, to, now);
        self.pass(1);
        self.events(from)
    }
}

fn unit(name: &str) -> Announcement {
    Announcement {
        id: [7; 16],
        name: name.into(),
        number: 3,
    }
}

fn opened(id: u32) -> Event {
    Event::Connection(ConnectionEvent::Opened { id })
}

/// What comes first when somebody else has connected from there.
fn came(id: u32, from: SocketAddr) -> [Event; 2] {
    [Event::CameFrom { id, at: from.ip() }, opened(id)]
}

fn closed(id: u32) -> Event {
    Event::Connection(ConnectionEvent::Closed { id })
}

fn data(id: u32, data: &[u8]) -> Event {
    let data = data.into();
    Event::Connection(ConnectionEvent::Data { id, data })
}

fn is_open(network: &Network) -> bool {
    let sockets = network.all[0].line.sockets.set.iter();
    sockets
        .filter(|(_, socket)| match socket {
            smoltcp::socket::Socket::Tcp(socket) => socket.is_open(),
            smoltcp::socket::Socket::Udp(socket) => socket.endpoint().port == 5353,
            _ => false,
        })
        .count()
        > 0
}

#[test]
fn a_unit_is_found_with_ipv6_and_ipv4() {
    let mut home = Home::new(3);
    home.announce(1, Some(unit("Our home")));
    home.pass(3);
    let found = home.find(2);
    let found_at = |at| Event::Found {
        unit: unit("Our home"),
        at,
    };
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.contains(&found_at(six_of(1))));
    assert!(found.contains(&found_at(four_of(1))));
    assert_eq!(found[2], Event::Searched);
    // Nobody else hears about it, and not the unit itself.
    assert_eq!(home.events(1), []);
    assert_eq!(home.events(3), []);
}

#[test]
fn a_new_name_counts_at_once_and_an_ended_unit_is_gone() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Old")));
    home.pass(3);
    home.announce(1, Some(unit("New")));
    let found = home.find(2);
    assert!(matches!(&found[0], Event::Found { unit, .. } if unit.name == "New"));
    home.announce(1, None);
    home.pass(1);
    assert_eq!(home.find(2), [Event::Searched]);
}

#[test]
fn many_questions_get_few_answers() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    home.pass(5);
    home.said = 0;
    for _ in 0..100 {
        let now = home.now;
        home.one(2).find_units(now);
        home.all[1].poll(now);
        home.now += STEP;
        home.all[0].poll(home.now);
        for at in [1, 0] {
            for frame in home.all[at].frames() {
                let is_answer = at == 0 && frame.len() > 120;
                home.said += usize::from(is_answer);
                home.all[1 - at].hear(frame);
            }
        }
    }
    // Five seconds, both kinds of addresses.
    assert!((8..=14).contains(&home.said), "{}", home.said);
}

#[test]
fn two_managers_talk_to_each_other() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    home.pass(1);
    for (id, to, from) in [(1, six_of(1), six_of(2)), (2, four_of(1), four_of(2))] {
        let accepted = FIRST_ACCEPTED + id - 1;
        assert_eq!(home.connect(2, id, to), [opened(id)]);
        assert_eq!(home.events(1), came(accepted, from));
        home.one(2).send(Side::Units, id, b"question".into());
        home.one(1).send(Side::Units, accepted, b"answer".into());
        home.pass(1);
        assert_eq!(home.events(1), [data(accepted, b"question")]);
        assert_eq!(home.events(2), [data(id, b"answer")]);
        home.one(2).close(Side::Units, id);
        home.pass(1);
        assert_eq!(home.events(1), [closed(accepted)]);
    }
}

#[test]
fn without_a_unit_no_port_is_open() {
    let mut home = Home::new(2);
    assert!(!is_open(home.one(1)));
    assert_eq!(home.connect(2, 1, six_of(1)), [closed(1)]);
    home.announce(1, Some(unit("Home")));
    home.pass(1);
    assert!(is_open(home.one(1)));
    assert_eq!(home.connect(2, 2, six_of(1)), [opened(2)]);
    home.events(1);
    // The cell that knows the unit is gone.
    home.one(1).disconnect(Side::Units);
    home.pass(1);
    assert_eq!(home.events(1), [closed(FIRST_ACCEPTED)]);
    assert_eq!(home.events(2), [closed(2)]);
    assert!(!is_open(home.one(1)));
    assert_eq!(home.connect(2, 3, six_of(1)), [closed(3)]);
    // A search needs a port only until it is over.
    home.find(2);
    assert!(!is_open(home.one(2)));
}

#[test]
fn whoever_listens_can_be_called_but_not_found() {
    let mut home = Home::new(2);
    home.listen(1, true);
    home.pass(3);
    assert_eq!(home.said, 0, "nobody has to know about it");
    assert_eq!(home.find(2), [Event::Searched]);
    assert_eq!(home.connect(2, 1, six_of(1)), [opened(1)]);
    assert_eq!(home.events(1), came(FIRST_ACCEPTED, six_of(2)));
    // Once more changes nothing.
    home.listen(1, true);
    home.pass(1);
    assert_eq!((home.events(1), home.events(2)), (vec![], vec![]));

    home.listen(1, false);
    home.pass(1);
    assert_eq!(home.events(1), [closed(FIRST_ACCEPTED)]);
    assert_eq!(home.events(2), [closed(1)]);
    assert!(!is_open(home.one(1)));
    assert_eq!(home.connect(2, 2, six_of(1)), [closed(2)]);
}

/// The active manager becomes a passive one.
#[test]
fn an_announcement_can_end_while_calls_go_on() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    home.listen(1, true);
    home.pass(3);
    home.connect(2, 1, six_of(1));
    home.events(1);

    home.said = 0;
    home.announce(1, None);
    home.pass(1);
    assert!(home.said > 0, "it says goodbye");
    assert_eq!((home.events(1), home.events(2)), (vec![], vec![]));
    home.one(2).send(Side::Units, 1, b"question".into());
    home.one(1)
        .send(Side::Units, FIRST_ACCEPTED, b"answer".into());
    home.pass(1);
    assert_eq!(home.events(1), [data(FIRST_ACCEPTED, b"question")]);
    assert_eq!(home.events(2), [data(1, b"answer")]);
    assert_eq!(home.connect(2, 2, four_of(1)), [opened(2)]);
    assert_eq!(home.events(1), came(FIRST_ACCEPTED + 1, four_of(2)));
    assert_eq!(home.find(2), [Event::Searched]);
}

#[test]
fn an_announced_unit_can_be_called_without_more() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    home.listen(1, true);
    home.pass(1);
    home.connect(2, 1, six_of(1));
    home.events(1);
    home.listen(1, false);
    home.pass(1);
    assert_eq!((home.events(1), home.events(2)), (vec![], vec![]));
    // The announcement was the last reason for an open port.
    home.announce(1, None);
    home.pass(1);
    assert_eq!(home.events(1), [closed(FIRST_ACCEPTED)]);
    assert_eq!(home.events(2), [closed(1)]);
    assert!(!is_open(home.one(1)));
}

#[test]
fn without_the_cell_that_listens_no_port_is_open() {
    let mut home = Home::new(2);
    home.listen(1, true);
    home.pass(1);
    assert_eq!(home.connect(2, 1, six_of(1)), [opened(1)]);
    home.one(1).disconnect(Side::Units);
    home.pass(1);
    assert_eq!(home.events(2), [closed(1)]);
    assert!(!is_open(home.one(1)));
    home.events(1);
    // The next cell is no active manager. That must not open the port again.
    home.announce(1, None);
    home.pass(1);
    assert!(!is_open(home.one(1)));
    assert_eq!(home.connect(2, 2, six_of(1)), [closed(2)]);
}

/// However few messages fit, and also if the connection is over by then.
#[test]
fn where_somebody_comes_from_is_told_first() {
    let mut home = Home::new(3);
    home.listen(1, true);
    home.pass(1);
    for (who, to) in [(2, six_of(1)), (3, four_of(1))] {
        assert_eq!(home.connect(who, 1, to), [opened(1)]);
    }
    home.one(2).send(Side::Units, 1, b"question".into());
    home.one(3).close(Side::Units, 1);
    home.pass(1);
    let mut events = Vec::new();
    loop {
        let next = home.one(1).take_unit_events(1);
        assert!(next.len() <= 1, "more than there is room for");
        if next.is_empty() {
            break;
        }
        events.extend(next);
    }
    let place = |wanted: &Event| {
        let found = events.iter().filter(|event| *event == wanted).count();
        assert_eq!(found, 1, "{wanted:?} in {events:?}");
        events.iter().position(|event| event == wanted)
    };
    for (id, from) in [(0, six_of(2)), (1, four_of(3))] {
        let [came, opened] = came(FIRST_ACCEPTED + id, from);
        assert!(place(&came) < place(&opened));
    }
    assert_eq!(events.len(), 6, "{events:?}");
}

#[test]
fn only_other_managers_at_home_can_be_reached() {
    let mut home = Home::new(2);
    let device = SocketAddr::new(four(1).into(), 48630);
    for (id, to) in [
        (1, device),
        (2, "203.0.113.7:48631".parse().unwrap()),
        (3, "[2001:db8::7]:48631".parse().unwrap()),
    ] {
        assert_eq!(home.connect(2, id, to), [closed(id)]);
    }
    home.announce(1, Some(unit("Home")));
    // This number belongs to those who come from outside.
    let id = FIRST_ACCEPTED;
    assert_eq!(home.connect(2, id, six_of(1)), [closed(id)]);
}

#[test]
fn whoever_comes_from_the_internet_is_not_let_in() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    let address = Address {
        ip: [203, 0, 113, 2].into(),
        prefix: 8,
    };
    let now = home.now;
    // Both think that they are in one network, so the frames do arrive.
    for (who, ip) in [(1, [203, 0, 113, 1]), (2, address.ip.octets())] {
        let address = Address {
            ip: ip.into(),
            ..address
        };
        let (router, names) = (None, None);
        home.one(who).set(
            Addressing::Fixed {
                address,
                router,
                names,
            },
            None,
            now,
        );
    }
    home.pass(1);
    let Line {
        units,
        interface,
        sockets,
        ..
    } = &mut home.one(2).all[0].line;
    let to = "203.0.113.1:48631".parse().unwrap();
    units.connections.open(1, to, interface, sockets, now);
    home.pass(2);
    assert_eq!(home.events(1), []);
    let events = home.one(2).all[0].line.take(Side::Units, usize::MAX);
    assert_eq!(events.last(), Some(&closed(1)));
}

#[test]
fn others_cannot_take_all_connections() {
    let mut home = Home::new(3);
    home.announce(1, Some(unit("Home")));
    home.pass(1);
    for id in 0..8 {
        home.connect(2, id, six_of(1));
    }
    let events = home.events(1);
    let count = events
        .iter()
        .filter(|event| matches!(event, Event::Connection(ConnectionEvent::Opened { .. })));
    assert_eq!(count.count(), 6);
    // The own way out is still free, and so is the way in afterwards.
    home.announce(3, Some(unit("Other")));
    home.pass(1);
    assert_eq!(home.connect(1, 1, six_of(3)), [opened(1)]);
    home.one(2).disconnect(Side::Units);
    home.pass(1);
    home.events(1);
    home.events(2);
    assert_eq!(home.connect(2, 9, six_of(1)), [opened(9)]);
}

#[test]
fn a_search_without_a_cable_finds_nothing_at_once() {
    let mut home = Home::new(1);
    let now = home.now;
    home.one(1).set_cable(false, now);
    home.one(1).find_units(now);
    assert_eq!(home.events(1), [Event::Searched]);
    home.one(1).open_unit(1, six_of(2), now);
    let offline = ConnectionEvent::Offline { id: 1 };
    assert_eq!(home.events(1), [Event::Connection(offline)]);
}

#[test]
fn after_a_new_address_the_unit_is_found_there() {
    let mut home = Home::new(2);
    home.announce(1, Some(unit("Home")));
    home.pass(3);
    let now = home.now;
    let address = Address {
        ip: four(77),
        prefix: 24,
    };
    let (router, names) = (None, None);
    home.one(1).set(
        Addressing::Fixed {
            address,
            router,
            names,
        },
        None,
        now,
    );
    let found = home.find(2);
    let is_there = |event: &Event| matches!(event, Event::Found { at, .. } if *at == four_of(77));
    assert!(found.iter().any(is_there), "{found:?}");
}

/// Nobody has to tell the network about it again.
#[test]
fn after_a_new_address_or_a_new_cable_it_still_listens() {
    let mut home = Home::new(2);
    home.listen(1, true);
    for cable in [false, true] {
        let now = home.now;
        home.one(1).set_cable(cable, now);
        home.pass(1);
    }
    assert_eq!(home.connect(2, 1, six_of(1)), [opened(1)]);
    assert_eq!(home.connect(2, 2, four_of(1)), [opened(2)]);
}

/// Two that both announce the same unit have to hear of each other, so that the
/// older one steps back.
#[test]
fn two_active_managers_of_one_unit_find_each_other() {
    let mut home = Home::new(2);
    let newer = Announcement {
        number: 4,
        ..unit("Home")
    };
    home.announce(1, Some(unit("Home")));
    home.announce(2, Some(newer.clone()));
    home.pass(3);
    let found = |unit: &Announcement, who| {
        [six_of(who), four_of(who)].map(|at| Event::Found {
            unit: unit.clone(),
            at,
        })
    };
    for (who, unit, at) in [(1, newer, 2), (2, unit("Home"), 1)] {
        let mut events = home.find(who);
        assert_eq!(events.pop(), Some(Event::Searched));
        assert_eq!(events, found(&unit, at), "only the other one");
    }
}
