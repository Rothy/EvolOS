//! Looks for servers with models close to this PC. Runs only if the user asks
//! for it, and only once.

use crate::{arp, frames::Frames, sockets::Sockets};
use alloc::{collections::VecDeque, vec::Vec};
use core::{
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};
use evolos_protocol::{Address, MODEL_PORTS};
use smoltcp::{
    iface::{Interface, SocketHandle},
    socket::tcp,
    wire::EthernetAddress,
};

/// Larger networks are searched only around the own address.
const SMALLEST_PREFIX: u8 = 24;
/// Some devices sleep and miss the first question.
const ROUNDS: usize = 2;
const QUESTIONS_AT_ONCE: usize = 16;
const PAUSE: Duration = Duration::from_millis(100);
const LAST_ANSWERS: Duration = Duration::from_millis(800);
const PROBES_AT_ONCE: usize = 32;
const PROBE_LIMIT: Duration = Duration::from_millis(1500);
/// Nobody has more, unless a device pretends to be everybody.
const MOST_SERVERS: usize = 16;

pub struct Search {
    hardware_address: EthernetAddress,
    own: Ipv4Addr,
    all: Vec<Ipv4Addr>,
    questions: VecDeque<Ipv4Addr>,
    next: Duration,
    neighbours: Vec<Ipv4Addr>,
    /// Known once every question has been asked.
    waiting: Option<VecDeque<SocketAddrV4>>,
    probes: Vec<Probe>,
    found: usize,
}

struct Probe {
    socket: SocketHandle,
    server: SocketAddrV4,
    until: Duration,
}

impl Search {
    pub fn new(hardware_address: [u8; 6], address: Address, now: Duration) -> Search {
        let all = neighbours(address);
        let questions = (0..ROUNDS).flat_map(|_| all.clone()).collect();
        Search {
            hardware_address: EthernetAddress(hardware_address),
            own: address.ip,
            all,
            questions,
            next: now,
            neighbours: Vec::new(),
            waiting: None,
            probes: Vec::new(),
            found: 0,
        }
    }

    /// Somebody has this address.
    pub fn answered(&mut self, ip: Ipv4Addr) {
        if self.waiting.is_none() && self.all.contains(&ip) && !self.neighbours.contains(&ip) {
            self.neighbours.push(ip);
        }
    }

    pub fn is_over(&self) -> bool {
        let nothing_waits = self.waiting.as_ref().is_some_and(VecDeque::is_empty);
        nothing_waits && self.probes.is_empty() || self.found >= MOST_SERVERS
    }

    /// Returns servers with an open port.
    pub fn poll(
        &mut self,
        interface: &mut Interface,
        sockets: &mut Sockets,
        frames: &mut Frames,
        now: Duration,
    ) -> Vec<SocketAddrV4> {
        let Some(waiting) = &mut self.waiting else {
            self.ask(frames, now);
            return Vec::new();
        };
        let mut found = Vec::new();
        self.probes.retain(|probe| {
            let is_open = match sockets.get(probe.socket).state() {
                tcp::State::SynSent if now < probe.until => return true,
                tcp::State::SynSent | tcp::State::Closed => false,
                _ => true,
            };
            if is_open {
                found.push(probe.server);
            }
            sockets.end(probe.socket);
            false
        });
        while self.probes.len() < PROBES_AT_ONCE {
            let Some(server) = waiting.pop_front() else {
                break;
            };
            if let Some(socket) = sockets.connect(interface, server.into(), (64, 64)) {
                self.probes.push(Probe {
                    socket,
                    server,
                    until: now + PROBE_LIMIT,
                });
            }
        }
        self.found += found.len();
        found
    }

    fn ask(&mut self, frames: &mut Frames, now: Duration) {
        if now < self.next {
            return;
        }
        if self.questions.is_empty() {
            let servers = self.neighbours.iter().flat_map(|ip| {
                let on = |port| SocketAddrV4::new(*ip, port);
                MODEL_PORTS.map(on)
            });
            self.waiting = Some(servers.collect());
            return;
        }
        let count = QUESTIONS_AT_ONCE.min(self.questions.len());
        for wanted in self.questions.drain(..count) {
            frames.send(arp::question(self.hardware_address, self.own, wanted));
        }
        let is_last = self.questions.is_empty();
        self.next = now + if is_last { LAST_ANSWERS } else { PAUSE };
    }

    pub fn stop(self, sockets: &mut Sockets) {
        for probe in self.probes {
            sockets.end(probe.socket);
        }
    }
}

fn neighbours(address: Address) -> Vec<Ipv4Addr> {
    let prefix = address.prefix.clamp(SMALLEST_PREFIX, 32);
    let size = 1u32 << (32 - prefix);
    let first = address.ip.to_bits() & !(size - 1);
    let hosts = if size > 2 { 1..size - 1 } else { 0..size };
    hosts
        .map(|host| Ipv4Addr::from_bits(first + host))
        .filter(|ip| *ip != address.ip)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_network_is_asked() {
        let all = |ip: [u8; 4], prefix| {
            neighbours(Address {
                ip: ip.into(),
                prefix,
            })
        };
        let home = all([192, 168, 1, 50], 24);
        assert_eq!(home.len(), 253);
        assert_eq!(home[0], Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(home[252], Ipv4Addr::new(192, 168, 1, 254));
        assert!(!home.contains(&Ipv4Addr::new(192, 168, 1, 50)));
        assert_eq!(all([10, 7, 3, 9], 8).len(), 253, "a large network");
        assert_eq!(all([10, 7, 3, 9], 8)[0], Ipv4Addr::new(10, 7, 3, 1));
        assert_eq!(all([10, 0, 0, 1], 30), [Ipv4Addr::new(10, 0, 0, 2)]);
        assert_eq!(all([10, 0, 0, 1], 31), [Ipv4Addr::new(10, 0, 0, 0)]);
        assert!(all([10, 0, 0, 1], 32).is_empty());
    }
}
