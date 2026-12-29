//! A home network for the tests: a router that assigns addresses, knows names
//! and also plays the internet behind it.

use crate::{frames::Frames, instant, line::link_local, times};
use alloc::collections::{BTreeMap, BTreeSet};
use core::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddrV4},
    time::Duration,
};
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    socket::{tcp, udp},
    wire::{
        DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpCidr, IpEndpoint, Ipv4Cidr,
        Ipv6Cidr,
    },
};

/// Address of the server that every name leads to.
pub const INTERNET: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 7);

/// Time servers in the internet.
pub const TIMES: [Ipv4Addr; 4] = [
    Ipv4Addr::new(203, 0, 113, 11),
    Ipv4Addr::new(203, 0, 113, 12),
    Ipv4Addr::new(203, 0, 113, 13),
    Ipv4Addr::new(203, 0, 113, 14),
];

/// A server on the router that sends back what it receives.
pub const MODELS: SocketAddrV4 = SocketAddrV4::new(Router::ADDRESS, 11434);

pub struct Router {
    pub is_on: bool,
    /// Its own address in this network.
    pub own: Ipv4Addr,
    /// Whether the server ends its connections.
    pub closes: bool,
    /// Whose addresses somebody asked for.
    pub questions: BTreeSet<Ipv4Addr>,
    pub models: SocketHandle,
    /// A device with EvolOS that takes one connection and says nothing.
    pub device: SocketHandle,
    pub has_device: bool,
    pub assigns: bool,
    pub knows_names: bool,
    /// What the name server says for every other name.
    pub answer: Ipv4Addr,
    pub addresses: BTreeMap<String, Ipv4Addr>,
    pub given: Ipv4Addr,
    /// Other addresses than that, by card.
    pub clients: BTreeMap<[u8; 6], Ipv4Addr>,
    /// How often somebody tried to connect.
    pub connections: usize,
    pub interface: Interface,
    pub frames: Frames,
    pub sockets: SocketSet<'static>,
    pub dhcp: SocketHandle,
    pub names: SocketHandle,
    /// The first of them.
    pub server: SocketHandle,
    pub servers: [SocketHandle; 4],
    /// On the port of time servers and on the next one.
    pub times: [SocketHandle; 2],
}

impl Router {
    pub const ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
    /// Only valid inside this network.
    pub const DEVICE: Ipv6Addr = Ipv6Addr::new(0xFE80, 0, 0, 0, 0, 0xFF, 0xFE00, 1);
    pub const GIVEN: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);

    pub fn receive(&mut self, frame: Vec<u8>) {
        if !self.is_on {
            return;
        }
        if frame[12..14] == [8, 6] && frame[21] == 1 {
            let ip: [u8; 4] = frame[38..42].try_into().unwrap();
            self.questions.insert(ip.into());
        }
        const TCP: u8 = 6;
        const SYN: u8 = 2;
        if frame.len() > 47 && frame[12..14] == [8, 0] && frame[23] == TCP && frame[47] == SYN {
            self.connections += 1;
        }
        self.frames.arrived(frame);
    }

    /// Returns the answers.
    pub fn poll(&mut self, now: Duration) -> Vec<Vec<u8>> {
        let time = instant(now);
        self.interface
            .poll(time, &mut self.frames, &mut self.sockets);
        self.serve_dhcp();
        self.serve_names();
        self.serve_models();
        let device = self.sockets.get_mut::<tcp::Socket>(self.device);
        if !self.has_device {
            device.abort();
        } else if !device.is_open() {
            device.listen(evolos_device::PORT).unwrap();
        }
        for server in self.servers {
            let server = self.sockets.get_mut::<tcp::Socket>(server);
            if !server.is_open() {
                server.listen((INTERNET, 443)).unwrap();
            }
        }
        self.interface
            .poll(time, &mut self.frames, &mut self.sockets);
        self.frames.take_outgoing()
    }

    fn serve_models(&mut self) {
        let socket = self.sockets.get_mut::<tcp::Socket>(self.models);
        if !socket.is_open() {
            socket.listen(MODELS.port()).unwrap();
        }
        let room = socket.send_capacity() - socket.send_queue();
        if socket.can_recv() {
            let data = socket.recv(|data| {
                let count = data.len().min(room);
                (count, data[..count].to_vec())
            });
            socket.send_slice(&data.unwrap()).unwrap();
        }
        if socket.is_active() && (self.closes || socket.state() == tcp::State::CloseWait) {
            socket.close();
        }
    }

    fn serve_dhcp(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket>(self.dhcp);
        while let Ok((data, _)) = socket.recv() {
            let packet = DhcpPacket::new_checked(data).unwrap();
            let question = DhcpRepr::parse(&packet).unwrap();
            if !self.assigns {
                continue;
            }
            let given = self.clients.get(&question.client_hardware_address.0);
            let answer = DhcpRepr {
                message_type: match question.message_type {
                    DhcpMessageType::Discover => DhcpMessageType::Offer,
                    _ => DhcpMessageType::Ack,
                },
                client_ip: Ipv4Addr::UNSPECIFIED,
                your_ip: *given.unwrap_or(&self.given),
                server_ip: self.own,
                router: Some(self.own),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                broadcast: true,
                requested_ip: None,
                client_identifier: None,
                server_identifier: Some(self.own),
                parameter_request_list: None,
                dns_servers: Some([self.own].into_iter().collect()),
                max_size: None,
                lease_duration: Some(86400),
                ..question
            };
            let mut data = vec![0; answer.buffer_len()];
            answer
                .emit(&mut DhcpPacket::new_unchecked(&mut data[..]))
                .unwrap();
            let all = IpEndpoint::new(Ipv4Addr::BROADCAST.into(), 68);
            socket.send_slice(&data, all).unwrap();
        }
    }

    fn serve_names(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket>(self.names);
        while let Ok((data, sender)) = socket.recv() {
            if !self.knows_names {
                continue;
            }
            let mut answer = data.to_vec();
            answer[2..4].copy_from_slice(&[0x81, 0x80]);
            answer[6..8].copy_from_slice(&[0, 1]);
            // The name of the question, an address, one minute.
            answer.extend([0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
            let mut labels = Vec::new();
            let mut rest = &data[12..];
            while let [length @ 1..=63, after @ ..] = rest {
                let (label, after) = after.split_at(usize::from(*length));
                labels.push(str::from_utf8(label).unwrap());
                rest = after;
            }
            let address = self.addresses.get(&labels.join("."));
            answer.extend(address.unwrap_or(&self.answer).octets());
            socket.send_slice(&answer, sender.endpoint).unwrap();
        }
    }
}

impl Default for Router {
    fn default() -> Router {
        Router::new([2, 0, 0, 0, 0, 1], Self::ADDRESS, Self::GIVEN)
    }
}

impl Router {
    pub fn new(hardware_address: [u8; 6], own: Ipv4Addr, given: Ipv4Addr) -> Router {
        let mut frames = Frames::default();
        let config = Config::new(EthernetAddress(hardware_address).into());
        let mut interface = Interface::new(config, &mut frames, instant(Duration::ZERO));
        interface.update_ip_addrs(|addresses| {
            let servers = TIMES.map(|address| (address, 32));
            for (address, prefix) in [(own, 24), (INTERNET, 32)].into_iter().chain(servers) {
                let cidr = IpCidr::Ipv4(Ipv4Cidr::new(address, prefix));
                addresses.push(cidr).unwrap();
            }
            let own = Ipv6Cidr::new(link_local(hardware_address), 64);
            addresses.push(IpCidr::Ipv6(own)).unwrap();
        });
        let mut sockets = SocketSet::new(vec![]);
        let mut port = |number: u16| {
            let buffer =
                || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 8], vec![0; 8192]);
            let mut socket = udp::Socket::new(buffer(), buffer());
            socket.bind(number).unwrap();
            sockets.add(socket)
        };
        let (dhcp, names) = (port(67), port(53));
        let times = [port(times::PORT), port(times::PORT + 1)];
        let buffer = || tcp::SocketBuffer::new(vec![0; 512]);
        let servers = [(); 4].map(|()| sockets.add(tcp::Socket::new(buffer(), buffer())));
        let buffer = || tcp::SocketBuffer::new(vec![0; 8192]);
        let models = sockets.add(tcp::Socket::new(buffer(), buffer()));
        let device = sockets.add(tcp::Socket::new(buffer(), buffer()));
        Router {
            is_on: true,
            own,
            closes: false,
            questions: BTreeSet::new(),
            models,
            device,
            has_device: true,
            assigns: true,
            knows_names: true,
            answer: INTERNET,
            addresses: times::SERVERS
                .map(String::from)
                .into_iter()
                .zip(TIMES)
                .collect(),
            given,
            clients: BTreeMap::new(),
            connections: 0,
            interface,
            frames,
            sockets,
            dhcp,
            names,
            server: servers[0],
            servers,
            times,
        }
    }
}
