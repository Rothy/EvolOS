//! Connections of other cells and the line that each of them takes. An open one
//! stays where it is, one that cannot be opened tries the next line.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{
    cmp::Reverse,
    net::{IpAddr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use evolos_protocol::{
    Announcement, ConnectionEvent, FIRST_ACCEPTED, UNIT_PORT, UnitConnectionEvent,
};
use smoltcp::wire::Ipv4Cidr;

use super::{Entry, Line, LineId, Network};
use crate::{
    Allowed, Side, Sites,
    choice::Reach,
    connections::{MOST, MOST_ACCEPTED, MOST_WAITING, is_place, is_place_of_device},
    internet::is_known,
    line::Place,
};

const MOST_PLACES: usize = 64;

pub struct Route {
    side: Side,
    id: u32,
    line: LineId,
    /// Nowhere else to go for what others opened.
    place: Option<Place>,
    /// Lines that are left to try.
    next: VecDeque<LineId>,
    failed: Vec<LineId>,
    is_open: bool,
    /// Somebody said more than that there is no network.
    is_refused: bool,
    /// Data for a server that is not reached yet.
    waiting: Vec<u8>,
}

impl Network {
    /// Opens a connection to a server at home.
    pub fn open(&mut self, id: u32, to: SocketAddrV4, allowed: &Allowed, now: Duration) {
        let place = Place::Address(to.into());
        self.start(Side::Home, id, place, allowed.contains(to), now);
    }

    /// Opens a connection to a device with EvolOS.
    pub fn open_device(&mut self, id: u32, to: SocketAddr, now: Duration) {
        let is_fine = is_place_of_device(to);
        self.start(Side::Devices, id, Place::Address(to), is_fine, now);
    }

    /// Opens a connection to another manager.
    pub fn open_unit(&mut self, id: u32, to: SocketAddr, now: Duration) {
        let is_fine = is_place(to, UNIT_PORT);
        self.start(Side::Units, id, Place::Address(to), is_fine, now);
    }

    /// Opens an encrypted connection to a server in the internet, if EvolOS
    /// knows it.
    pub fn open_internet(&mut self, id: u32, server: &str, now: Duration) {
        let place = Place::Name(String::from(server));
        self.start(Side::Internet, id, place, is_known(server), now);
    }

    /// The same for a server of a web page, if a person agreed to it.
    pub fn open_site(&mut self, id: u32, server: &str, sites: &Sites, now: Duration) {
        let place = Place::Name(String::from(server));
        self.start(Side::Sites, id, place, sites.contains(server), now);
    }

    fn start(&mut self, side: Side, id: u32, place: Place, is_allowed: bool, now: Duration) {
        self.now = now;
        let mut next = self.ways(&place);
        let mut on_side = self.routes.iter().filter(|route| route.side == side);
        let is_full = on_side.clone().count() >= MOST;
        let is_known = on_side.any(|route| route.id == id);
        let event = match next.pop_front() {
            None if side != Side::Home => ConnectionEvent::Offline { id },
            Some(line) if is_allowed && !is_known && !is_full && id < FIRST_ACCEPTED => {
                self.routes.push(Route {
                    side,
                    id,
                    line,
                    place: Some(place.clone()),
                    next,
                    failed: Vec::new(),
                    is_open: false,
                    is_refused: false,
                    waiting: Vec::new(),
                });
                if let Some(entry) = self.entry(line) {
                    entry.line.open(side, id, &place, now);
                }
                return;
            }
            _ => ConnectionEvent::Closed { id },
        };
        self.ready
            .push((side, UnitConnectionEvent::Connection(event)));
    }

    /// The lines that may lead there, the best one first.
    fn ways(&self, place: &Place) -> VecDeque<LineId> {
        let with_ipv4 = !matches!(place, Place::Address(SocketAddr::V6(_)));
        let mut usable: Vec<&Entry> = self
            .in_order()
            .filter(|one| Self::is_usable(one, with_ipv4))
            .collect();
        match place {
            Place::Name(_) => {
                let is_proven = |one: &&Entry| one.line.reach() == Reach::Internet;
                if usable.iter().any(is_proven) {
                    usable.retain(is_proven);
                }
            }
            Place::Address(to) => {
                let known = self.places.iter().find(|(place, _)| place == to);
                let is_there = |one: &&Entry| known.is_some_and(|(_, line)| *line == one.id);
                let prefix = |one: &&Entry| own_network(one, to.ip());
                if usable.iter().any(is_there) {
                    // Another line can have somebody else at this address.
                    usable.retain(is_there);
                } else if usable.iter().any(|one| prefix(one).is_some()) {
                    usable.retain(|one| prefix(one).is_some());
                    usable.sort_by_key(|one| Reverse(prefix(one)));
                }
            }
        }
        usable.into_iter().map(|one| one.id).collect()
    }

    pub fn send(&mut self, side: Side, id: u32, data: Vec<u8>) {
        let is_it = |route: &&mut Route| (route.side, route.id) == (side, id);
        let Some(route) = self.routes.iter_mut().find(is_it) else {
            return;
        };
        if route.is_open {
            let line = route.line;
            if let Some(entry) = self.entry(line) {
                entry.line.send(side, id, data);
            }
        } else if route.waiting.len() + data.len() <= MOST_WAITING {
            route.waiting.extend(data);
        } else {
            self.close(side, id);
            let closed = UnitConnectionEvent::Connection(ConnectionEvent::Closed { id });
            self.ready.push((side, closed));
        }
    }

    pub fn close(&mut self, side: Side, id: u32) {
        let is_it = |route: &Route| (route.side, route.id) == (side, id);
        if let Some(place) = self.routes.iter().position(is_it) {
            let route = self.routes.swap_remove(place);
            if let Some(entry) = self.entry(route.line) {
                entry.line.close(side, id);
            }
        }
    }

    /// From now on, another cell has this connection of [`Side::Units`]. Only its end is
    /// still told to the one that opened it. False if there is none, or if somebody has it
    /// already.
    pub fn pass(&mut self, id: u32) -> bool {
        self.unit_line(id)
            .is_some_and(|line| line.units().0.pass(id))
    }

    /// Whether it is still there. All the following ones are for such a connection.
    pub fn has_passed(&mut self, id: u32) -> bool {
        self.unit_line(id)
            .is_some_and(|line| line.units().0.has_passed(id))
    }

    /// Whether it can carry more.
    pub fn takes(&mut self, id: u32) -> bool {
        self.unit_line(id)
            .is_some_and(|line| line.units().0.takes(id))
    }

    pub fn take_passed(&mut self, id: u32) -> Option<Vec<u8>> {
        let (connections, sockets) = self.unit_line(id)?.units();
        connections.take_passed(id, sockets)
    }

    /// Whether the other side says nothing more. What it said before can still be here.
    pub fn has_left(&mut self, id: u32) -> bool {
        self.unit_line(id).is_none_or(|line| {
            let (connections, sockets) = line.units();
            connections.has_left(id, sockets)
        })
    }

    /// Nothing more leaves after what was sent, and then the connection ends.
    pub fn finish(&mut self, id: u32) {
        if let Some(line) = self.unit_line(id) {
            line.units().0.finish(id);
        }
    }

    /// Ends it at once, and says so to the one that opened it.
    pub fn give_up(&mut self, id: u32) {
        if self.has_passed(id) {
            self.close(Side::Units, id);
            let closed = UnitConnectionEvent::Connection(ConnectionEvent::Closed { id });
            self.ready.push((Side::Units, closed));
        }
    }

    fn unit_line(&mut self, id: u32) -> Option<&mut Line> {
        let mut routes = self.routes.iter();
        let route = routes.find(|route| (route.side, route.id) == (Side::Units, id))?;
        let line = route.line;
        self.entry(line).map(|entry| &mut entry.line)
    }

    /// Ends everything that runs on this side for another cell.
    pub fn disconnect(&mut self, side: Side) {
        for route in self.routes.iter_mut().filter(|route| route.side == side) {
            route.place = None;
        }
        if side == Side::Units {
            self.announced = None;
            self.is_listening = false;
        }
        for one in &mut self.all {
            one.line.disconnect(side);
        }
        let events = self.take(side, usize::MAX).into_iter();
        self.ready.extend(events.map(|event| (side, event)));
    }

    /// Tells the home network about this unit and lets others connect to it,
    /// until there is none any more.
    pub fn announce(&mut self, unit: Option<Announcement>, now: Duration) {
        for one in &mut self.all {
            one.line.announce(unit.clone(), now);
        }
        self.announced = unit;
    }

    /// Lets others connect also without an announcement, on all lines, until
    /// nobody wants it any more.
    pub fn listen(&mut self, is_wanted: bool) {
        for one in &mut self.all {
            one.line.listen(is_wanted);
        }
        self.is_listening = is_wanted;
    }

    /// Looks for units on all lines. One [`UnitConnectionEvent::Searched`] tells
    /// that it is over.
    pub fn find_units(&mut self, now: Duration) {
        self.found_units.clear();
        self.search_with(Side::Units, |one| one.line.find_units(now));
    }

    /// The same for servers with models close to this PC.
    pub fn search(&mut self, now: Duration) {
        self.found_servers.clear();
        self.search_with(Side::Home, |one| one.line.search(now));
    }

    fn search_with(&mut self, side: Side, start: impl Fn(&mut Entry)) {
        for one in &mut self.all {
            self.searches.push((side, one.id));
            start(one);
        }
        if self.all.is_empty() {
            self.ready.push((side, searched(side)));
        }
    }

    /// What happened to the connections, at most this many messages. For
    /// [`Side::Units`], there is [`Network::take_unit_events`].
    pub fn take_events(&mut self, side: Side, most: usize) -> Vec<ConnectionEvent> {
        let events = self.take(side, most).into_iter();
        let events = events.filter_map(|event| match event {
            UnitConnectionEvent::Connection(event) => Some(event),
            _ => None,
        });
        events.collect()
    }

    pub fn take_unit_events(&mut self, most: usize) -> Vec<UnitConnectionEvent> {
        self.take(Side::Units, most)
    }

    fn take(&mut self, side: Side, most: usize) -> Vec<UnitConnectionEvent> {
        let ready = self.ready.extract_if(.., |(of, _)| *of == side);
        let mut events: Vec<_> = ready.take(most).map(|(_, event)| event).collect();
        let mut lines: Vec<LineId> = self.all.iter().map(|one| one.id).collect();
        if !lines.is_empty() {
            self.turn = (self.turn + 1) % lines.len();
            lines.rotate_left(self.turn);
        }
        loop {
            let mut is_quiet = true;
            for &id in &lines {
                let left = most - events.len();
                let Some(entry) = self.entry(id).filter(|_| left > 0) else {
                    continue;
                };
                for event in entry.line.take(side, left) {
                    is_quiet = false;
                    events.extend(self.translate(id, side, event));
                }
            }
            if is_quiet {
                return events;
            }
        }
    }

    /// What an event of a line means for the other cell, if anything.
    pub(super) fn translate(
        &mut self,
        line: LineId,
        side: Side,
        event: UnitConnectionEvent,
    ) -> Option<UnitConnectionEvent> {
        use UnitConnectionEvent as Event;
        match event {
            Event::Found { unit, at } => {
                self.remember(at, line);
                let found = (unit, at);
                let is_new = !self.found_units.contains(&found);
                is_new.then(|| {
                    self.found_units.push(found.clone());
                    let (unit, at) = found;
                    Event::Found { unit, at }
                })
            }
            Event::Connection(ConnectionEvent::Found(server)) => {
                self.remember(server.into(), line);
                let is_new = !self.found_servers.contains(&server);
                is_new.then(|| {
                    self.found_servers.push(server);
                    event
                })
            }
            // Its `Opened` follows and decides. Whoever calls back has to take the
            // same line.
            Event::CameFrom { at, .. } => {
                self.remember(SocketAddr::new(at, UNIT_PORT), line);
                Some(event)
            }
            Event::Searched | Event::Connection(ConnectionEvent::Searched) => {
                let is_it = |search: &(Side, LineId)| *search == (side, line);
                let place = self.searches.iter().position(is_it)?;
                self.searches.swap_remove(place);
                let is_over = self.searches.iter().all(|(of, _)| *of != side);
                is_over.then_some(event)
            }
            Event::Connection(ConnectionEvent::Opened { id }) => {
                let is_fine = match id >= FIRST_ACCEPTED {
                    true => self.accept(line, side, id),
                    false => self.opened(line, side, id),
                };
                is_fine.then_some(event)
            }
            Event::Connection(ConnectionEvent::Data { id, .. }) => {
                self.route(line, side, id).map(|_| event)
            }
            Event::Connection(ConnectionEvent::Closed { id }) => {
                let place = self.route(line, side, id)?;
                self.routes[place].is_refused = true;
                self.ended(place)
            }
            Event::Connection(ConnectionEvent::Offline { id }) => {
                let place = self.route(line, side, id)?;
                self.ended(place)
            }
        }
    }

    /// Events of a line that a connection has left mean nothing any more.
    fn route(&self, line: LineId, side: Side, id: u32) -> Option<usize> {
        let is_it = |route: &Route| (route.line, route.side, route.id) == (line, side, id);
        self.routes.iter().position(is_it)
    }

    /// Somebody else connected. The limits count for all lines together.
    fn accept(&mut self, line: LineId, side: Side, id: u32) -> bool {
        let on_side = self.routes.iter().filter(|route| route.side == side);
        let accepted = on_side.clone().filter(|route| route.id >= FIRST_ACCEPTED);
        let has_room = accepted.count() < MOST_ACCEPTED && on_side.count() < MOST;
        if has_room {
            self.routes.push(Route {
                side,
                id,
                line,
                place: None,
                next: VecDeque::new(),
                failed: Vec::new(),
                is_open: true,
                is_refused: false,
                waiting: Vec::new(),
            });
        } else if let Some(entry) = self.entry(line) {
            entry.line.close(side, id);
        }
        has_room
    }

    fn opened(&mut self, line: LineId, side: Side, id: u32) -> bool {
        let Some(place) = self.route(line, side, id) else {
            return false;
        };
        let route = &mut self.routes[place];
        route.is_open = true;
        let waiting = core::mem::take(&mut route.waiting);
        let failed = core::mem::take(&mut route.failed);
        match route.place.clone() {
            Some(Place::Address(to)) => self.remember(to, line),
            Some(Place::Name(_)) => self.doubt(&failed),
            None => {}
        }
        if let Some(entry) = self.entry(line)
            && !waiting.is_empty()
        {
            entry.line.send(side, id, waiting);
        }
        true
    }

    /// Goes on with the next line, or tells that the connection is over.
    fn ended(&mut self, place: usize) -> Option<UnitConnectionEvent> {
        let now = self.now;
        let route = &mut self.routes[place];
        let (side, id, before) = (route.side, route.id, route.line);
        if let Some(to) = route.place.clone().filter(|_| !route.is_open) {
            route.failed.push(before);
            while let Some(line) = route.next.pop_front() {
                if let Some(entry) = self.all.iter_mut().find(|one| one.id == line) {
                    route.line = line;
                    entry.line.open(side, id, &to, now);
                    return None;
                }
            }
        }
        let route = self.routes.swap_remove(place);
        if let Some(Place::Name(_)) = route.place {
            self.doubt(&route.failed);
        }
        let event = match route.is_refused {
            true => ConnectionEvent::Closed { id },
            false => ConnectionEvent::Offline { id },
        };
        Some(UnitConnectionEvent::Connection(event))
    }

    /// A server in the internet was not reached there. With a single line,
    /// there is nothing to choose, so nothing is checked.
    fn doubt(&mut self, lines: &[LineId]) {
        let now = self.now;
        let with_address = self.all.iter().filter(|one| Self::is_usable(one, true));
        if with_address.count() > 1 {
            let failed = self.all.iter_mut().filter(|one| lines.contains(&one.id));
            failed.for_each(|one| one.line.doubt(now));
        }
    }

    /// The first line where somebody was seen counts, until that line changes.
    fn remember(&mut self, at: SocketAddr, line: LineId) {
        if self.places.iter().all(|(place, _)| *place != at) {
            if self.places.len() == MOST_PLACES {
                self.places.pop_front();
            }
            self.places.push_back((at, line));
        }
    }
}

fn searched(side: Side) -> UnitConnectionEvent {
    match side {
        Side::Units => UnitConnectionEvent::Searched,
        _ => UnitConnectionEvent::Connection(ConnectionEvent::Searched),
    }
}

/// How close somebody is: the length of the own network that contains them.
fn own_network(one: &Entry, ip: IpAddr) -> Option<u8> {
    let (IpAddr::V4(ip), Some(lease)) = (ip, one.line.lease()) else {
        return None;
    };
    let network = Ipv4Cidr::new(lease.address.ip, lease.address.prefix);
    network.contains_addr(&ip).then_some(lease.address.prefix)
}
