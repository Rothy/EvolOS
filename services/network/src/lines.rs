//! All lines into the network at the same time. Each one has its own address and
//! neighbours, and nothing that arrives on one is passed on to another.

mod routes;

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{
    net::{IpAddr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use evolos_protocol::{
    Addressing, Announcement, CardState, MAX_LINES, NetworkCard, NetworkStage, NetworkState,
    TimeServerEvent, UnitConnectionEvent,
};

use crate::{
    Side,
    choice::{Candidate, Card, Choice, Reach},
    line::{IDLE, Lease, Line},
    readable, without_driver, without_line,
};
use routes::Route;

/// Which card of which driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineId {
    pub driver: u32,
    pub card: u8,
}

pub(crate) struct Entry {
    pub(crate) line: Line,
    id: LineId,
    /// No other line has it.
    number: u8,
    card: NetworkCard,
    speed: Option<u32>,
    /// What the known places on this line belong to.
    seen: (bool, Option<Lease>),
}

/// A card that does not work.
struct Fault {
    index: u8,
    card: NetworkCard,
    problem: String,
}

pub struct Network {
    pub(crate) all: Vec<Entry>,
    faults: Vec<Fault>,
    cards: Vec<NetworkCard>,
    empty_since: Duration,
    addressing: Addressing,
    /// The card that a fixed address belongs to.
    fixed: Option<Card>,
    announced: Option<Announcement>,
    /// Others can connect also without an announcement.
    is_listening: bool,
    choice: Choice,
    routes: Vec<Route>,
    /// On which line somebody was found or reached.
    places: VecDeque<(SocketAddr, LineId)>,
    /// Searches that are not over.
    searches: Vec<(Side, LineId)>,
    found_servers: Vec<SocketAddrV4>,
    found_units: Vec<(Announcement, SocketAddr)>,
    /// Events that do not come from a line.
    ready: Vec<(Side, UnitConnectionEvent)>,
    /// Counts up, so that each line is the first one to be asked for events.
    turn: usize,
    now: Duration,
}

impl Network {
    pub fn new(now: Duration) -> Network {
        Network {
            all: Vec::new(),
            faults: Vec::new(),
            cards: Vec::new(),
            empty_since: now,
            addressing: Addressing::Automatic,
            fixed: None,
            announced: None,
            is_listening: false,
            choice: Choice::default(),
            routes: Vec::new(),
            places: VecDeque::new(),
            searches: Vec::new(),
            found_servers: Vec::new(),
            found_units: Vec::new(),
            ready: Vec::new(),
            turn: 0,
            now,
        }
    }

    /// All cards of this PC, with or without a driver.
    pub fn set_cards(&mut self, cards: Vec<NetworkCard>) {
        self.cards = cards;
    }

    /// The driver tells about a card. `seed` makes ports and transactions hard
    /// to guess.
    pub fn set_card(&mut self, id: LineId, state: &CardState, seed: u64, now: Duration) {
        self.now = now;
        let card = self.card(state.vendor, state.device);
        self.faults
            .retain(|fault| (fault.index, fault.card) != (id.card, card));
        let is_known = |one: &Entry| one.id == id && one.line.hardware_address() == state.address;
        if !self.all.iter().any(is_known) {
            self.remove(id);
            // Two lines with one hardware address would answer each other's
            // questions.
            let twin = self
                .all
                .iter()
                .find(|one| one.line.hardware_address() == state.address);
            if let Some(twin) = twin.map(|one| one.id) {
                self.fail(twin, None, "has the same hardware address as another card");
            }
            if !self.add(id, card, state.address, seed) {
                return;
            }
        }
        if let Some(entry) = self.entry(id) {
            entry.speed = state.speed;
            entry.line.set_cable(state.cable, now);
        }
        self.choice.update(&self.candidates(), now);
        self.assign();
    }

    fn add(&mut self, id: LineId, card: NetworkCard, address: Card, seed: u64) -> bool {
        let is_free = |number: &u8| self.all.iter().all(|one| one.number != *number);
        let Some(number) = (0..MAX_LINES as u8).find(is_free) else {
            return false;
        };
        let mut line = Line::new(address, number, seed, self.now);
        line.announce(self.announced.clone(), self.now);
        line.listen(self.is_listening);
        self.all.push(Entry {
            line,
            id,
            number,
            card,
            speed: None,
            seen: (false, None),
        });
        true
    }

    /// A card does not work. Without `card`, it is the one of the line.
    pub fn fail(&mut self, id: LineId, card: Option<(u16, u16)>, problem: &str) {
        let known = self.entry(id).map(|one| one.card);
        let told = card.map(|(vendor, device)| self.card(vendor, device));
        self.remove(id);
        if let Some(card) = told.or(known) {
            self.faults
                .retain(|fault| (fault.index, fault.card) != (id.card, card));
            self.faults.push(Fault {
                index: id.card,
                card,
                problem: readable(problem),
            });
            if self.faults.len() > MAX_LINES {
                self.faults.remove(0);
            }
        }
    }

    /// A driver is gone, and so are its lines. Why it gave up stays known.
    pub fn remove_driver(&mut self, driver: u32, now: Duration) {
        self.now = now;
        let gone = self.all.iter().map(|one| one.id);
        let gone: Vec<LineId> = gone.filter(|id| id.driver == driver).collect();
        gone.into_iter().for_each(|id| self.remove(id));
        if self.all.is_empty() {
            self.empty_since = now;
        }
    }

    fn remove(&mut self, id: LineId) {
        let Some(place) = self.all.iter().position(|one| one.id == id) else {
            return;
        };
        // Whatever is not open yet goes on with the lines that are left.
        let mut entry = self.all.remove(place);
        for side in Side::ALL {
            entry.line.disconnect(side);
            for event in entry.line.take(side, usize::MAX) {
                let event = self.translate(id, side, event);
                self.ready.extend(event.map(|event| (side, event)));
            }
        }
        self.places.retain(|(_, line)| *line != id);
        self.assign();
    }

    fn card(&self, vendor: u16, device: u16) -> NetworkCard {
        let is_it = |card: &&NetworkCard| (card.vendor, card.device) == (vendor, device);
        let card = self.cards.iter().find(is_it).copied();
        card.unwrap_or(NetworkCard {
            vendor,
            device,
            wireless: false,
            has_driver: true,
        })
    }

    fn entry(&mut self, id: LineId) -> Option<&mut Entry> {
        self.all.iter_mut().find(|one| one.id == id)
    }

    /// A fixed address belongs to one card. Without one, the first card with a
    /// cable gets it. Settings that no computer can use are ignored.
    pub fn set(&mut self, addressing: Addressing, card: Option<Card>, now: Duration) {
        if addressing.is_usable() {
            self.now = now;
            (self.addressing, self.fixed) = (addressing, card);
            self.assign();
        }
    }

    /// Two lines never get the same fixed address.
    fn assign(&mut self) {
        let card = |one: &Entry| one.line.hardware_address();
        if self.fixed.is_none() {
            let with_cable = self.all.iter().find(|one| one.line.has_cable());
            self.fixed = with_cable.map(card);
        }
        let owner = self.fixed.or(self.all.first().map(card));
        for one in &mut self.all {
            let addressing = match owner == Some(card(one)) {
                true => self.addressing,
                false => Addressing::Automatic,
            };
            if one.line.addressing() != addressing {
                one.line.set(addressing, self.now);
            }
        }
    }

    /// Checks the ways into the internet again.
    pub fn check(&mut self, now: Duration) {
        self.all.iter_mut().for_each(|one| one.line.check(now));
    }

    fn candidates(&self) -> Vec<Candidate> {
        let candidate = |one: &Entry| Candidate {
            card: one.line.hardware_address(),
            reach: one.line.reach(),
            is_doubted: one.line.is_doubted(),
            speed: one.speed.filter(|_| one.line.has_cable()),
        };
        self.all.iter().map(candidate).collect()
    }

    /// All lines, the preferred one first.
    fn in_order(&self) -> impl Iterator<Item = &Entry> {
        let order = self.choice.order(&self.candidates(), self.now);
        order.into_iter().map(|place| &self.all[place])
    }

    /// The preferred line comes first, cards that do not work come last.
    pub fn states(&self, now: Duration) -> Vec<NetworkState> {
        let lines = self
            .in_order()
            .map(|one| one.line.state(one.card, one.speed, now));
        let faults = self.faults.iter().map(|Fault { card, problem, .. }| {
            without_line(NetworkStage::NoDriver, Some(*card), Some(problem.clone()))
        });
        let mut states: Vec<_> = lines.chain(faults).take(MAX_LINES).collect();
        if states.is_empty() {
            let waited = now.saturating_sub(self.empty_since);
            states.push(without_driver(&self.cards, waited));
        }
        states
    }

    /// Sends a packet to a time server, unless that one was asked just now.
    pub fn ask_time(&mut self, server: u8, packet: Vec<u8>, now: Duration) {
        let line = self.in_order().find(|one| one.line.lease().is_some());
        if let Some(id) = line.map(|one| one.id)
            && let Some(entry) = self.entry(id)
        {
            entry.line.ask_time(server, packet, now);
        }
    }

    pub fn take_times(&mut self) -> Vec<TimeServerEvent> {
        let events = self.all.iter_mut().map(|one| one.line.take_times());
        events.flatten().collect()
    }

    /// Drops what the clock asked for.
    pub fn forget_time(&mut self) {
        self.all.iter_mut().for_each(|one| one.line.forget_time());
    }

    pub fn is_online(&self) -> bool {
        self.all.iter().any(|one| one.line.is_online())
    }

    /// Whether a network is reached without Wi-Fi.
    pub fn has_cable(&self) -> bool {
        let mut lines = self.all.iter().filter(|one| !one.card.wireless);
        lines.any(|one| one.line.has_cable() && one.line.lease().is_some())
    }

    /// Whether the servers on the internet are slower than the fetcher.
    pub fn is_internet_busy(&self) -> bool {
        self.all.iter().any(|one| one.line.is_internet_busy())
    }

    pub fn receive(&mut self, id: LineId, frame: Vec<u8>) {
        if let Some(entry) = self.entry(id) {
            entry.line.receive(frame);
        }
    }

    /// Frames to send, each only on its line.
    pub fn take_frames(&mut self) -> Vec<(LineId, Vec<u8>)> {
        let frames = self.all.iter_mut().flat_map(|one| {
            let id = one.id;
            let frames = one.line.take_frames().into_iter();
            frames.map(move |frame| (id, frame))
        });
        frames.collect()
    }

    /// Does everything that is due.
    pub fn poll(&mut self, now: Duration) {
        self.now = now;
        let own: Vec<IpAddr> = self.all.iter().flat_map(|one| one.line.own()).collect();
        for one in &mut self.all {
            one.line.poll(&own, now);
            let seen = (one.line.has_cable(), one.line.lease());
            if one.seen != seen {
                one.seen = seen;
                self.places.retain(|(_, line)| *line != one.id);
            }
        }
        self.choice.update(&self.candidates(), now);
    }

    /// How long nothing has to be done unless a frame arrives.
    pub fn time_to_wait(&mut self, now: Duration) -> Duration {
        let times = self.all.iter_mut().map(|one| one.line.time_to_wait(now));
        times.min().unwrap_or(IDLE)
    }

    /// Whether there is any way to somebody at this address.
    fn is_usable(one: &Entry, with_ipv4: bool) -> bool {
        match with_ipv4 {
            true => one.line.reach() >= Reach::Network,
            false => one.line.has_cable(),
        }
    }
}

#[cfg(test)]
mod tests;
