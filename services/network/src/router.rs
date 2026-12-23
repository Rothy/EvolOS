//! A home network for the tests: a router that assigns addresses, knows names
//! and also plays the internet behind it.

use crate::{frames::Frames, instant};
use core::{net::Ipv4Addr, time::Duration};
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    socket::{tcp, udp},
    wire::{DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, IpCidr, IpEndpoint, Ipv4Cidr},
};

/// Address of the server that every name leads to.
pub const INTERNET: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 7);

pub struct Router {
    pub assigns: bool,
    pub knows_names: bool,
    /// What the name server says for every name.
    pub answer: Ipv4Addr,
    pub given: Ipv4Addr,
    /// How often somebody tried to connect.
    pub connections: usize,
    pub interface: Interface,
    pub frames: Frames,
    pub sockets: SocketSet<'static>,
    pub dhcp: SocketHandle,
    pub names: SocketHandle,
    pub server: SocketHandle,
}

impl Router {
    pub const ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
    pub const GIVEN: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);

    pub fn receive(&mut self, frame: Vec<u8>) {
        const TCP: u8 = 6;
        const SYN: u8 = 2;
        if frame.len() > 47 && frame[23] == TCP && frame[47] == SYN {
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
        let server = self.sockets.get_mut::<tcp::Socket>(self.server);
        if !server.is_open() {
            server.listen((INTERNET, 443)).unwrap();
        }
        self.interface
            .poll(time, &mut self.frames, &mut self.sockets);
        self.frames.take_outgoing()
    }

    fn serve_dhcp(&mut self) {
        let socket = self.sockets.get_mut::<udp::Socket>(self.dhcp);
        while let Ok((data, _)) = socket.recv() {
            let packet = DhcpPacket::new_checked(data).unwrap();
            let question = DhcpRepr::parse(&packet).unwrap();
            if !self.assigns {
                continue;
            }
            let answer = DhcpRepr {
                message_type: match question.message_type {
                    DhcpMessageType::Discover => DhcpMessageType::Offer,
                    _ => DhcpMessageType::Ack,
                },
                client_ip: Ipv4Addr::UNSPECIFIED,
                your_ip: self.given,
                server_ip: Self::ADDRESS,
                router: Some(Self::ADDRESS),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                broadcast: true,
                requested_ip: None,
                client_identifier: None,
                server_identifier: Some(Self::ADDRESS),
                parameter_request_list: None,
                dns_servers: Some([Self::ADDRESS].into_iter().collect()),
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
            answer.extend(self.answer.octets());
            socket.send_slice(&answer, sender.endpoint).unwrap();
        }
    }
}

impl Default for Router {
    fn default() -> Router {
        let mut frames = Frames::default();
        let config = Config::new(EthernetAddress([2, 0, 0, 0, 0, 1]).into());
        let mut interface = Interface::new(config, &mut frames, instant(Duration::ZERO));
        interface.update_ip_addrs(|addresses| {
            for (address, prefix) in [(Self::ADDRESS, 24), (INTERNET, 32)] {
                let cidr = IpCidr::Ipv4(Ipv4Cidr::new(address, prefix));
                addresses.push(cidr).unwrap();
            }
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
        let buffer = || tcp::SocketBuffer::new(vec![0; 512]);
        let server = sockets.add(tcp::Socket::new(buffer(), buffer()));
        Router {
            assigns: true,
            knows_names: true,
            answer: INTERNET,
            given: Self::GIVEN,
            connections: 0,
            interface,
            frames,
            sockets,
            dhcp,
            names,
            server,
        }
    }
}
