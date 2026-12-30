//! Units of managers in the home network: finds them, tells about the own one
//! and lets others connect to this computer.

use alloc::{collections::VecDeque, vec::Vec};
use core::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use evolos_protocol::{Announcement, UNIT_PORT, UnitConnectionEvent};
use smoltcp::{
    iface::{Interface, SocketHandle},
    socket::udp,
    wire::IpEndpoint,
};

use crate::{
    connections::{Connections, is_place},
    line::CONNECT_LIMIT,
    mdns::{self, Packet},
    sockets::Sockets,
};

/// In both directions. With less, the picture of another computer needs three times as
/// long, measured in QEMU.
pub const BUFFERS: (usize, usize) = (64 << 10, 64 << 10);
/// Of multicast DNS.
const PORT: u16 = 5353;
const ALL_SIX: Ipv6Addr = Ipv6Addr::new(0xFF02, 0, 0, 0, 0, 0, 0, 0xFB);
const ALL_FOUR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// When a search asks, and when it is over.
const QUESTIONS: [Duration; 2] = [Duration::ZERO, Duration::from_secs(1)];
const SEARCH: Duration = Duration::from_secs(3);
/// The same thing must not be said more often than this.
const PAUSE: Duration = Duration::from_secs(1);
/// Of a search. Whoever invents more units is not heard.
const MOST_FOUND: usize = 64;
const PACKETS: usize = 8;

/// The own addresses.
#[derive(Clone, Copy)]
pub struct Places {
    pub six: Ipv6Addr,
    pub four: Option<Ipv4Addr>,
}

struct Own {
    unit: Announcement,
    /// When to tell about it next.
    due: Option<Duration>,
    /// Without a question.
    left: u8,
    told: Option<Duration>,
}

struct Search {
    since: Duration,
    asked: usize,
    found: Vec<(Announcement, SocketAddr)>,
}

pub struct Units {
    pub connections: Connections,
    own: Option<Own>,
    /// Others can connect also without an announcement.
    is_listening: bool,
    search: Option<Search>,
    /// Open only while there is something to tell or to find.
    socket: Option<SocketHandle>,
    events: VecDeque<UnitConnectionEvent>,
}

impl Units {
    pub fn new(line: u8) -> Units {
        Units {
            connections: Connections::new(BUFFERS, CONNECT_LIMIT).numbered(line),
            own: None,
            is_listening: false,
            search: None,
            socket: None,
            events: VecDeque::new(),
        }
    }

    pub fn announce(
        &mut self,
        unit: Option<Announcement>,
        places: Places,
        sockets: &mut Sockets,
        now: Duration,
    ) {
        if self.own.as_ref().map(|own| &own.unit) == unit.as_ref() {
            return;
        }
        let is_same = |own: &Own| unit.as_ref().is_some_and(|unit| unit.id == own.unit.id);
        if let Some(own) = self.own.take_if(|own| !is_same(own)) {
            self.send(sockets, places, &|four| {
                mdns::answer(&own.unit, places.six, four, true)
            });
        }
        self.own = unit.map(|unit| Own {
            unit,
            due: Some(now),
            left: 2,
            told: None,
        });
        self.open_or_close_port(sockets);
    }

    pub fn listen(&mut self, is_wanted: bool, sockets: &mut Sockets) {
        self.is_listening = is_wanted;
        self.open_or_close_port(sockets);
    }

    /// Closing it also ends what others opened.
    fn open_or_close_port(&mut self, sockets: &mut Sockets) {
        if self.own.is_some() || self.is_listening {
            self.connections.listen(UNIT_PORT, sockets);
        } else {
            self.connections.stop_listening(sockets);
        }
    }

    /// The own addresses are new.
    pub fn moved(&mut self, now: Duration) {
        if let Some(own) = &mut self.own {
            (own.due, own.left) = (Some(now), 2);
        }
    }

    /// Each search ends with one [`UnitConnectionEvent::Searched`].
    pub fn find(&mut self, now: Duration) {
        self.stop_search();
        self.search = Some(Search {
            since: now,
            asked: 0,
            found: Vec::new(),
        });
    }

    /// Without a network, a search finds nothing.
    pub fn stop_search(&mut self) {
        if self.search.take().is_some() {
            self.events.push_back(UnitConnectionEvent::Searched);
        }
    }

    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// `own` are the addresses of all lines.
    pub fn poll(
        &mut self,
        places: Places,
        own: &[IpAddr],
        interface: &mut Interface,
        sockets: &mut Sockets,
        now: Duration,
    ) {
        self.connections.poll(sockets, now);
        // These events leave before all those of the connections.
        let callers = self.connections.take_callers().into_iter();
        self.events
            .extend(callers.map(|(id, at)| UnitConnectionEvent::CameFrom { id, at }));
        self.open_or_close(interface, sockets);
        self.hear(own, sockets, now);
        if let Some(search) = &mut self.search {
            let is_due = |time: &Duration| now >= search.since + *time;
            if QUESTIONS.get(search.asked).is_some_and(is_due) {
                search.asked += 1;
                self.send(sockets, places, &|_| mdns::question());
            } else if now >= search.since + SEARCH {
                self.stop_search();
            }
        }
        if let Some(own) = &mut self.own
            && own.due.is_some_and(|due| now >= due)
        {
            own.left = own.left.saturating_sub(1);
            own.due = (own.left > 0).then_some(now + PAUSE);
            own.told = Some(now);
            let unit = own.unit.clone();
            self.send(sockets, places, &|four| {
                mdns::answer(&unit, places.six, four, false)
            });
        }
    }

    fn open_or_close(&mut self, interface: &mut Interface, sockets: &mut Sockets) {
        let is_needed = self.own.is_some() || self.search.is_some();
        match self.socket {
            None if is_needed => {
                self.socket = sockets.bind(PORT, PACKETS, mdns::LONGEST);
                let _ = interface.join_multicast_group(ALL_SIX);
                let _ = interface.join_multicast_group(ALL_FOUR);
            }
            // The goodbye has to leave first.
            Some(socket) if !is_needed && sockets.has_sent(socket) => {
                self.socket = None;
                sockets.set.remove(socket);
                let _ = interface.leave_multicast_group(ALL_SIX);
                let _ = interface.leave_multicast_group(ALL_FOUR);
            }
            _ => {}
        }
    }

    fn hear(&mut self, own: &[IpAddr], sockets: &mut Sockets, now: Duration) {
        let Some(socket) = self.socket else {
            return;
        };
        let socket = sockets.set.get_mut::<udp::Socket>(socket);
        while let Ok((packet, from)) = socket.recv() {
            let IpEndpoint { addr, port: PORT } = from.endpoint else {
                continue;
            };
            // Only where the packet really came from. An address inside it
            // could lead anywhere.
            let at = SocketAddr::new(IpAddr::from(addr), UNIT_PORT);
            // Some networks send back what was said here, and another line can
            // lead into the same network.
            if own.contains(&at.ip()) || !is_place(at, UNIT_PORT) {
                continue;
            }
            match (mdns::read(packet), &mut self.own, &mut self.search) {
                (Some(Packet::Question), Some(own), _) if own.due.is_none() => {
                    own.due = Some(own.told.map_or(now, |told| now.max(told + PAUSE)));
                }
                (Some(Packet::Units(units)), _, Some(search)) => {
                    for unit in units {
                        let is_new = !search.found.iter().any(|old| *old == (unit.clone(), at));
                        let has_room = search.found.len() < MOST_FOUND;
                        if is_new && has_room {
                            search.found.push((unit.clone(), at));
                            self.events
                                .push_back(UnitConnectionEvent::Found { unit, at });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn send(
        &self,
        sockets: &mut Sockets,
        places: Places,
        packet: &dyn Fn(Option<Ipv4Addr>) -> Vec<u8>,
    ) {
        let Some(socket) = self.socket else {
            return;
        };
        let socket = sockets.set.get_mut::<udp::Socket>(socket);
        let packet = packet(places.four);
        // Whoever misses one gets the next.
        let _ = socket.send_slice(&packet, (ALL_SIX, PORT));
        if places.four.is_some() {
            let _ = socket.send_slice(&packet, (ALL_FOUR, PORT));
        }
    }

    pub fn take_events(&mut self, sockets: &mut Sockets, most: usize) -> Vec<UnitConnectionEvent> {
        let count = most.min(self.events.len());
        let mut events: Vec<_> = self.events.drain(..count).collect();
        let others = self.connections.take_events(sockets, most - count);
        events.extend(others.into_iter().map(UnitConnectionEvent::Connection));
        events
    }
}
