//! Connections for other cells.

use crate::sockets::Sockets;
use alloc::{collections::VecDeque, vec, vec::Vec};
use core::{
    net::{IpAddr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use evolos_device::PORT as DEVICE_PORT;
use evolos_protocol::{ConnectionEvent, FIRST_ACCEPTED, MAX_TEXT};
use smoltcp::{iface::Interface, iface::SocketHandle, socket::tcp};

pub const MOST: usize = 8;
/// Of those, so many can come from others. The rest is for the own ones.
pub const MOST_ACCEPTED: usize = 6;
/// How many others can connect in the same moment.
pub const LISTENERS: usize = 2;
/// How many numbers a line has for connections that others open.
const NUMBERS: u32 = 1 << 28;
/// For what this PC sends on most connections.
pub const SEND: usize = 32 << 10;
/// Most that may wait for a slow server.
pub const MOST_WAITING: usize = 128 << 10;
/// For a connection that was passed on. Its cell waits as long as so much is here.
const PASSED_WAITING: usize = 16 << 10;
/// How long the last words of such a connection may take.
pub const GOODBYE: Duration = Duration::from_secs(2);
/// Notices a server that was switched off.
const KEEP_ALIVE: smoltcp::time::Duration = smoltcp::time::Duration::from_secs(10);
const TIMEOUT: smoltcp::time::Duration = smoltcp::time::Duration::from_secs(30);

/// The servers at home that other cells may reach, because the user agreed.
#[derive(Default)]
pub struct Allowed(VecDeque<SocketAddrV4>);

impl Allowed {
    const MOST: usize = 64;

    /// Never adds a server in the internet.
    pub fn add(&mut self, server: SocketAddrV4) {
        if server.ip().is_private() && server.port() != 0 && !self.contains(server) {
            if self.0.len() == Self::MOST {
                self.0.pop_front();
            }
            self.0.push_back(server);
        }
    }

    pub fn contains(&self, server: SocketAddrV4) -> bool {
        self.0.contains(&server)
    }
}

/// Whether a device with EvolOS can be there.
pub fn is_place_of_device(to: SocketAddr) -> bool {
    is_place(to, DEVICE_PORT)
}

/// Whether this is at home and at this port. With IPv6, only addresses that are
/// valid inside the own network count.
pub fn is_place(to: SocketAddr, port: u16) -> bool {
    let is_home = match to {
        SocketAddr::V4(to) => to.ip().is_private(),
        SocketAddr::V6(to) => to.ip().is_unicast_link_local(),
    };
    is_home && to.port() == port
}

struct Connection {
    id: u32,
    to: SocketAddr,
    socket: SocketHandle,
    since: Duration,
    is_open: bool,
    waiting: VecDeque<u8>,
    /// Another cell has it now.
    passed: Option<Passed>,
}

#[derive(Default)]
struct Passed {
    /// This side has said everything.
    is_ending: bool,
    /// It ends soon in any case.
    fades: bool,
    until: Option<Duration>,
}

pub struct Connections {
    /// Size of the memory for what the other side sends, and for what this one does.
    buffers: (usize, usize),
    /// How long a server may take to answer.
    connect_limit: Duration,
    all: Vec<Connection>,
    /// The port that others can connect to.
    port: Option<u16>,
    listeners: Vec<SocketHandle>,
    /// Counts the connections that others opened.
    first_accepted: u32,
    accepted: u32,
    /// Who connected since [`Connections::take_callers`].
    callers: Vec<(u32, IpAddr)>,
    events: VecDeque<ConnectionEvent>,
}

impl Connections {
    pub fn new(buffers: (usize, usize), connect_limit: Duration) -> Connections {
        Connections {
            buffers,
            connect_limit,
            all: Vec::new(),
            port: None,
            listeners: Vec::new(),
            first_accepted: FIRST_ACCEPTED,
            accepted: 0,
            callers: Vec::new(),
            events: VecDeque::new(),
        }
    }

    /// Gives the connections of others numbers that no other line uses.
    pub fn numbered(mut self, line: u8) -> Connections {
        self.first_accepted = FIRST_ACCEPTED + u32::from(line) * NUMBERS;
        self
    }

    pub fn open(
        &mut self,
        id: u32,
        to: SocketAddr,
        interface: &mut Interface,
        sockets: &mut Sockets,
        now: Duration,
    ) {
        let is_known = self.all.iter().any(|connection| connection.id == id);
        if is_known || id >= FIRST_ACCEPTED || self.all.len() >= MOST {
            return self.refuse(id);
        }
        let Some(socket) = sockets.connect(interface, to, self.buffers) else {
            return self.refuse(id);
        };
        set_up(sockets.get(socket));
        self.all.push(Connection {
            id,
            to,
            socket,
            since: now,
            is_open: false,
            waiting: VecDeque::new(),
            passed: None,
        });
    }

    /// From now on, others at home can connect.
    pub fn listen(&mut self, port: u16, sockets: &mut Sockets) {
        self.port = Some(port);
        self.fill(sockets);
    }

    /// Also ends what others opened. What was passed on has time for a goodbye.
    pub fn stop_listening(&mut self, sockets: &mut Sockets) {
        self.port = None;
        self.listeners.drain(..).for_each(|one| sockets.end(one));
        self.close_some(sockets, |one| {
            one.id >= FIRST_ACCEPTED && one.passed.is_none()
        });
        let of_others = self.all.iter_mut().filter(|one| one.id >= FIRST_ACCEPTED);
        for passed in of_others.filter_map(|one| one.passed.as_mut()) {
            passed.fades = true;
        }
    }

    fn fill(&mut self, sockets: &mut Sockets) {
        while let Some(port) = self.port
            && self.listeners.len() < LISTENERS
        {
            let Some(socket) = sockets.wait(port, self.buffers) else {
                return;
            };
            set_up(sockets.get(socket));
            self.listeners.push(socket);
        }
    }

    /// Takes whoever connected. Others are not let in from outside the home.
    fn accept(&mut self, sockets: &mut Sockets, now: Duration) {
        let mut arrived = Vec::new();
        self.listeners.retain(|&socket| {
            let stream = sockets.get(socket);
            let from = stream.remote_endpoint().map(|from| from.addr.into());
            match stream.state() {
                tcp::State::Listen | tcp::State::SynReceived => true,
                _ => {
                    arrived.push((socket, from));
                    false
                }
            }
        });
        for (socket, from) in arrived {
            let accepted = |one: &&Connection| one.id >= FIRST_ACCEPTED;
            let has_room = self.all.iter().filter(accepted).count() < MOST_ACCEPTED;
            let is_open = sockets.get(socket).may_recv();
            let to = from.map(|ip| SocketAddr::new(ip, 0));
            let to = to.filter(|to| is_place(*to, 0) && has_room && is_open);
            let Some(to) = to.filter(|_| self.all.len() < MOST) else {
                sockets.end(socket);
                continue;
            };
            let id = self.first_accepted + self.accepted;
            self.accepted = (self.accepted + 1) % NUMBERS;
            self.all.push(Connection {
                id,
                to,
                socket,
                since: now,
                is_open: true,
                waiting: VecDeque::new(),
                passed: None,
            });
            self.callers.push((id, to.ip()));
            self.events.push_back(ConnectionEvent::Opened { id });
        }
        self.fill(sockets);
    }

    /// The numbers of the connections that others opened since the last call, and
    /// where they come from. Ask after each [`Connections::poll`].
    pub fn take_callers(&mut self) -> Vec<(u32, IpAddr)> {
        core::mem::take(&mut self.callers)
    }

    pub fn refuse(&mut self, id: u32) {
        self.tell(ConnectionEvent::Closed { id });
    }

    pub fn tell(&mut self, event: ConnectionEvent) {
        self.events.push_back(event);
    }

    pub fn send(&mut self, id: u32, data: Vec<u8>, sockets: &mut Sockets) {
        let Some(connection) = self.all.iter_mut().find(|connection| connection.id == id) else {
            return;
        };
        if connection.waiting.len() + data.len() > MOST_WAITING {
            self.close(id, sockets);
            self.refuse(id);
        } else {
            connection.waiting.extend(data);
        }
    }

    /// Whether whoever sends should wait, before a connection has to end.
    pub fn is_busy(&self) -> bool {
        let mut all = self.all.iter();
        all.any(|connection| connection.waiting.len() > MOST_WAITING / 2)
    }

    pub fn close(&mut self, id: u32, sockets: &mut Sockets) {
        self.all.retain(|connection| {
            if connection.id == id {
                sockets.end(connection.socket);
            }
            connection.id != id
        });
    }

    pub fn close_all(&mut self, sockets: &mut Sockets) {
        self.close_some(sockets, |_| true);
    }

    /// The own address of IPv4 changed. What uses IPv6 goes on.
    pub fn close_ipv4(&mut self, sockets: &mut Sockets) {
        self.close_some(sockets, |one| one.to.is_ipv4());
    }

    fn close_some(&mut self, sockets: &mut Sockets, ends: impl Fn(&Connection) -> bool) {
        for Connection { id, socket, .. } in self.all.extract_if(.., |one| ends(one)) {
            sockets.end(socket);
            self.events.push_back(ConnectionEvent::Closed { id });
        }
    }

    pub fn is_connecting(&self) -> bool {
        self.all.iter().any(|connection| !connection.is_open)
    }

    pub fn poll(&mut self, sockets: &mut Sockets, now: Duration) {
        self.accept(sockets, now);
        let events = &mut self.events;
        let connect_limit = self.connect_limit;
        self.all.retain_mut(|connection| {
            let socket = sockets.get(connection.socket);
            let state = socket.state();
            if !connection.is_open {
                let id = connection.id;
                let has_failed = state == tcp::State::Closed
                    || state == tcp::State::SynSent && now >= connection.since + connect_limit;
                if has_failed {
                    sockets.end(connection.socket);
                    events.push_back(ConnectionEvent::Closed { id });
                    return false;
                }
                if state == tcp::State::SynSent {
                    return true;
                }
                connection.is_open = true;
                events.push_back(ConnectionEvent::Opened { id });
            }
            while !connection.waiting.is_empty() && socket.can_send() {
                let (part, _) = connection.waiting.as_slices();
                let Ok(count) = socket.send_slice(part) else {
                    break;
                };
                connection.waiting.drain(..count);
            }
            let Some(passed) = &mut connection.passed else {
                return true;
            };
            if passed.is_ending && connection.waiting.is_empty() {
                socket.close();
            }
            if passed.is_ending || passed.fades {
                passed.until.get_or_insert(now + GOODBYE);
            }
            // In these states, the other side has everything or will never get it.
            let has_all = matches!(
                socket.state(),
                tcp::State::FinWait2 | tcp::State::TimeWait | tcp::State::Closed
            );
            let is_over = passed.is_ending && has_all;
            if is_over || passed.until.is_some_and(|until| now >= until) {
                let id = connection.id;
                sockets.end(connection.socket);
                events.push_back(ConnectionEvent::Closed { id });
                return false;
            }
            true
        });
    }

    /// At most this many messages. What was not taken stays with the server,
    /// so a slow cell needs no memory here.
    pub fn take_events(&mut self, sockets: &mut Sockets, most: usize) -> Vec<ConnectionEvent> {
        let count = most.min(self.events.len());
        let mut events: Vec<ConnectionEvent> = self.events.drain(..count).collect();
        self.all.retain(
            |&Connection {
                 id,
                 socket,
                 is_open,
                 ref passed,
                 ..
             }| {
                if !is_open || passed.is_some() || !self.events.is_empty() {
                    return true;
                }
                let stream = sockets.get(socket);
                while stream.can_recv() {
                    if events.len() >= most {
                        return true;
                    }
                    let mut data = vec![0; MAX_TEXT];
                    let count = stream.recv_slice(&mut data).unwrap_or(0);
                    data.truncate(count);
                    events.push(ConnectionEvent::Data { id, data });
                }
                if stream.may_recv() || events.len() >= most {
                    return true;
                }
                events.push(ConnectionEvent::Closed { id });
                sockets.end(socket);
                false
            },
        );
        events
    }
}

#[cfg(test)]
impl Connections {
    pub fn count(&self) -> usize {
        self.all.len()
    }
}

/// For the cell that got a connection from the one that opened it.
impl Connections {
    /// From now on, its data is only for [`Connections::take_passed`]. False if there is
    /// no such connection, or if somebody has it already.
    pub fn pass(&mut self, id: u32) -> bool {
        let is_it = |one: &&mut Connection| one.id == id && one.is_open && one.passed.is_none();
        let connection = self.all.iter_mut().find(is_it);
        connection
            .map(|one| one.passed = Some(Passed::default()))
            .is_some()
    }

    fn passed(&self, id: u32) -> Option<&Connection> {
        let mut all = self.all.iter();
        all.find(|one| one.id == id && one.passed.is_some())
    }

    pub fn has_passed(&self, id: u32) -> bool {
        self.passed(id).is_some()
    }

    /// Whether it can carry more. Otherwise, whoever sends has to wait.
    pub fn takes(&self, id: u32) -> bool {
        self.passed(id)
            .is_some_and(|one| one.waiting.len() < PASSED_WAITING)
    }

    /// What arrived next. The rest stays with the other side.
    pub fn take_passed(&mut self, id: u32, sockets: &mut Sockets) -> Option<Vec<u8>> {
        let stream = sockets.get(self.passed(id)?.socket);
        let mut data = vec![0; MAX_TEXT];
        let count = stream
            .recv_slice(&mut data)
            .ok()
            .filter(|count| *count > 0)?;
        data.truncate(count);
        Some(data)
    }

    /// Whether the other side says nothing more. What it said before can still be here.
    pub fn has_left(&self, id: u32, sockets: &mut Sockets) -> bool {
        use tcp::State::{Established, FinWait1, FinWait2};
        self.passed(id).is_none_or(|one| {
            let state = sockets.get(one.socket).state();
            !matches!(state, Established | FinWait1 | FinWait2)
        })
    }

    /// This side says nothing more. What it said still leaves, for [`GOODBYE`] at most,
    /// and then [`ConnectionEvent::Closed`] comes.
    pub fn finish(&mut self, id: u32) {
        let connection = self.all.iter_mut().find(|one| one.id == id);
        if let Some(passed) = connection.and_then(|one| one.passed.as_mut()) {
            passed.is_ending = true;
        }
    }
}

fn set_up(socket: &mut tcp::Socket) {
    socket.set_keep_alive(Some(KEEP_ALIVE));
    socket.set_timeout(Some(TIMEOUT));
    socket.set_nagle_enabled(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_only_at_home_and_at_their_port() {
        for (place, is_fine) in [
            ("192.168.1.40:48630", true),
            ("10.0.0.7:48630", true),
            ("192.168.1.40:443", false),
            ("203.0.113.7:48630", false),
            ("127.0.0.1:48630", false),
            ("[fe80::1]:48630", true),
            ("[fe80::1]:443", false),
            ("[2001:db8::7]:48630", false),
            ("[ff02::1]:48630", false),
            ("[::1]:48630", false),
            ("[::ffff:192.168.1.40]:48630", false),
        ] {
            let place = place.parse().unwrap();
            assert_eq!(is_place_of_device(place), is_fine, "{place}");
        }
    }

    #[test]
    fn only_servers_at_home_can_be_allowed() {
        let mut allowed = Allowed::default();
        for (server, is_fine) in [
            ("192.168.1.30:11434", true),
            ("10.0.2.2:1234", true),
            ("172.20.0.5:8000", true),
            ("192.168.1.30:0", false),
            ("203.0.113.7:443", false),
            ("127.0.0.1:80", false),
            ("255.255.255.255:80", false),
        ] {
            let server = server.parse().unwrap();
            allowed.add(server);
            assert_eq!(allowed.contains(server), is_fine, "{server}");
        }
        assert!(!allowed.contains("192.168.1.30:22".parse().unwrap()));
        for port in 1..=1000 {
            allowed.add(SocketAddrV4::new([10, 0, 0, 9].into(), port));
        }
        assert_eq!(allowed.0.len(), Allowed::MOST);
        assert!(allowed.contains("10.0.0.9:1000".parse().unwrap()));
    }
}
