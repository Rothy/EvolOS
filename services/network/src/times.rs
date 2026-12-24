//! Single packets between the clock and a few time servers. Only the clock
//! reads them.

use crate::{
    internet::{NAMES_LIMIT, public_address},
    sockets::Sockets,
};
use alloc::vec::Vec;
use core::{mem, net::Ipv4Addr, task::Poll, time::Duration};
use evolos_protocol::{TIME_SERVERS, TimeServerEvent};
use smoltcp::{
    iface::{Interface, SocketHandle},
    socket::{dns, udp},
    wire::{DnsQueryType, IpAddress, IpEndpoint},
};

/// The reasons are in `abilities/time/README.md`.
pub const SERVERS: [&str; TIME_SERVERS as usize] = [
    "time.cloudflare.com",
    "ptbtime1.ptb.de",
    "ptbtime4.ptb.de",
    "ntp.se",
];
pub const PORT: u16 = 123;
const PACKET: usize = 48;
/// How long a question may take. Until then its server is not asked again.
const LIMIT: Duration = Duration::from_secs(8);

struct Question {
    server: u8,
    since: Duration,
    /// Known as soon as the packet is on its way.
    to: Option<IpEndpoint>,
    step: Step,
}

enum Step {
    Name {
        query: dns::QueryHandle,
        packet: Vec<u8>,
    },
    Answer {
        socket: SocketHandle,
        sent: Duration,
    },
    Over,
}

pub struct Times {
    names: SocketHandle,
    questions: Vec<Question>,
    events: Vec<TimeServerEvent>,
}

impl Times {
    pub fn new(names: SocketHandle) -> Times {
        Times {
            names,
            questions: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn ask(
        &mut self,
        server: u8,
        packet: Vec<u8>,
        names: Ipv4Addr,
        interface: &mut Interface,
        sockets: &mut Sockets,
        now: Duration,
    ) {
        self.poll(sockets, now);
        let is_asked = self.questions.iter().any(|other| other.server == server);
        let Some(name) = SERVERS.get(usize::from(server)) else {
            return;
        };
        if is_asked || packet.len() != PACKET {
            return;
        }
        let socket = sockets.set.get_mut::<dns::Socket>(self.names);
        socket.update_servers(&[IpAddress::Ipv4(names)]);
        if let Ok(query) = socket.start_query(interface.context(), name, DnsQueryType::A) {
            self.questions.push(Question {
                server,
                since: now,
                to: None,
                step: Step::Name { query, packet },
            });
        }
    }

    pub fn stop(&mut self, sockets: &mut Sockets) {
        self.events.clear();
        for question in self.questions.drain(..) {
            question.step.end(self.names, sockets);
        }
    }

    pub fn take_events(&mut self) -> Vec<TimeServerEvent> {
        mem::take(&mut self.events)
    }

    pub fn poll(&mut self, sockets: &mut Sockets, now: Duration) {
        for index in 0..self.questions.len() {
            let Question { since, to, .. } = self.questions[index];
            let step = mem::replace(&mut self.questions[index].step, Step::Over);
            self.questions[index].step = match step {
                Step::Name { query, packet } => {
                    let socket = sockets.set.get_mut::<dns::Socket>(self.names);
                    match public_address(socket, query, now < since + NAMES_LIMIT) {
                        Poll::Pending => Step::Name { query, packet },
                        Poll::Ready(None) => Step::Over,
                        Poll::Ready(Some(address)) => {
                            self.send(index, address, &packet, sockets, now)
                        }
                    }
                }
                Step::Answer { socket, sent } => {
                    let mut answer = None;
                    let port = sockets.set.get_mut::<udp::Socket>(socket);
                    while let (None, Ok((packet, from))) = (&answer, port.recv()) {
                        if Some(from.endpoint) == to && packet.len() == PACKET {
                            answer = Some(packet.to_vec());
                        }
                    }
                    match answer {
                        None => Step::Answer { socket, sent },
                        Some(packet) => {
                            sockets.set.remove(socket);
                            self.events.push(TimeServerEvent::Answer {
                                server: self.questions[index].server,
                                sent,
                                received: now,
                                packet,
                            });
                            Step::Over
                        }
                    }
                }
                Step::Over => Step::Over,
            };
        }
        let names = self.names;
        let over = self
            .questions
            .extract_if(.., |question| now >= question.since + LIMIT);
        over.for_each(|question| question.step.end(names, sockets));
    }

    fn send(
        &mut self,
        index: usize,
        address: Ipv4Addr,
        packet: &[u8],
        sockets: &mut Sockets,
        now: Duration,
    ) -> Step {
        let to = IpEndpoint::new(address.into(), PORT);
        // One server behind two names must not count as two.
        if self.questions.iter().any(|other| other.to == Some(to)) {
            return Step::Over;
        }
        let Some(socket) = sockets.listen(PACKET) else {
            return Step::Over;
        };
        let port = sockets.set.get_mut::<udp::Socket>(socket);
        if port.send_slice(packet, to).is_err() {
            sockets.set.remove(socket);
            return Step::Over;
        }
        self.questions[index].to = Some(to);
        Step::Answer { socket, sent: now }
    }
}

impl Step {
    fn end(self, names: SocketHandle, sockets: &mut Sockets) {
        match self {
            Step::Name { query, .. } => sockets
                .set
                .get_mut::<dns::Socket>(names)
                .cancel_query(query),
            Step::Answer { socket, .. } => {
                sockets.set.remove(socket);
            }
            Step::Over => {}
        }
    }
}
