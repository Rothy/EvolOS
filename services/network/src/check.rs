//! Walks the way into the internet step by step: router, names, connection.

use crate::{arp, frames::Frames, line::Lease, sockets::FIRST_PORT};
use alloc::vec;
use core::{net::Ipv4Addr, time::Duration};
use evolos_protocol::NetworkStage;
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    socket::{dns, tcp},
    wire::{DnsQueryType, EthernetAddress, IpAddress},
};

/// Reserved for examples by IANA, so it belongs to no company and stays.
const NAME: &str = "example.com";
const PORT: u16 = 443;

const ROUTER_LIMIT: Duration = Duration::from_millis(3500);
const NAMES_LIMIT: Duration = Duration::from_secs(6);
const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// How often to ask for the router.
const REPEAT: Duration = Duration::from_secs(1);

enum Step {
    Idle,
    Router {
        since: Duration,
        next: Duration,
    },
    Names {
        since: Duration,
        query: dns::QueryHandle,
    },
    Connect {
        since: Duration,
    },
}

pub struct Check {
    step: Step,
    names: SocketHandle,
    connection: SocketHandle,
    hardware_address: EthernetAddress,
    port: u16,
    router_answered: bool,
}

impl Check {
    pub fn new(
        sockets: &mut SocketSet,
        names: SocketHandle,
        hardware_address: [u8; 6],
        seed: u64,
    ) -> Check {
        let buffer = || tcp::SocketBuffer::new(vec![0; 512]);
        Check {
            step: Step::Idle,
            names,
            connection: sockets.add(tcp::Socket::new(buffer(), buffer())),
            hardware_address: EthernetAddress(hardware_address),
            port: (seed >> 32) as u16,
            router_answered: false,
        }
    }

    pub fn start(&mut self, now: Duration) {
        self.router_answered = false;
        self.step = Step::Router {
            since: now,
            next: now,
        };
    }

    pub fn stop(&mut self, sockets: &mut SocketSet) {
        if let Step::Names { query, .. } = self.step {
            sockets
                .get_mut::<dns::Socket>(self.names)
                .cancel_query(query);
        }
        sockets.get_mut::<tcp::Socket>(self.connection).abort();
        self.step = Step::Idle;
    }

    pub fn is_running(&self) -> bool {
        !matches!(self.step, Step::Idle)
    }

    /// Recognizes the answer of the router.
    pub fn look_at(&mut self, frame: &[u8], router: Option<Ipv4Addr>) {
        self.router_answered |= router.is_some() && arp::answer(frame) == router;
    }

    /// Returns the result once it is known.
    pub fn poll(
        &mut self,
        lease: &Lease,
        interface: &mut Interface,
        sockets: &mut SocketSet,
        frames: &mut Frames,
        now: Duration,
    ) -> Option<NetworkStage> {
        let result = self.advance(lease, interface, sockets, frames, now);
        if result.is_some() {
            self.stop(sockets);
        }
        result
    }

    fn advance(
        &mut self,
        lease: &Lease,
        interface: &mut Interface,
        sockets: &mut SocketSet,
        frames: &mut Frames,
        now: Duration,
    ) -> Option<NetworkStage> {
        match &mut self.step {
            Step::Idle => None,
            Step::Router { since, next } => {
                let Some(router) = lease.router else {
                    return Some(NetworkStage::NoRouter);
                };
                if !self.router_answered {
                    if now >= *next {
                        *next = now + REPEAT;
                        frames.send(arp::question(
                            self.hardware_address,
                            lease.address.ip,
                            router,
                        ));
                    }
                    return (now >= *since + ROUTER_LIMIT).then_some(NetworkStage::RouterSilent);
                }
                let Some(server) = lease.names else {
                    return Some(NetworkStage::NamesFail);
                };
                let socket = sockets.get_mut::<dns::Socket>(self.names);
                socket.update_servers(&[IpAddress::Ipv4(server)]);
                let query = socket.start_query(interface.context(), NAME, DnsQueryType::A);
                match query {
                    Ok(query) => self.step = Step::Names { since: now, query },
                    Err(_) => return Some(NetworkStage::NamesFail),
                }
                None
            }
            Step::Names { since, query } => {
                let socket = sockets.get_mut::<dns::Socket>(self.names);
                let address = match socket.get_query_result(*query) {
                    Err(dns::GetQueryResultError::Pending) => {
                        return (now >= *since + NAMES_LIMIT).then_some(NetworkStage::NamesFail);
                    }
                    Err(dns::GetQueryResultError::Failed) => None,
                    Ok(addresses) => addresses.first().copied(),
                };
                // The query is over, so `stop` must not end it once more.
                self.step = Step::Connect { since: now };
                let Some(address) = address else {
                    return Some(NetworkStage::NamesFail);
                };
                self.port = self.port.wrapping_add(1);
                let own = FIRST_PORT + self.port % (u16::MAX - FIRST_PORT);
                let socket = sockets.get_mut::<tcp::Socket>(self.connection);
                socket
                    .connect(interface.context(), (address, PORT), own)
                    .is_err()
                    .then_some(NetworkStage::NoInternet)
            }
            Step::Connect { since } => {
                match sockets.get_mut::<tcp::Socket>(self.connection).state() {
                    tcp::State::SynSent if now < *since + CONNECT_LIMIT => None,
                    tcp::State::SynSent | tcp::State::Closed => Some(NetworkStage::NoInternet),
                    _ => Some(NetworkStage::Online),
                }
            }
        }
    }
}
