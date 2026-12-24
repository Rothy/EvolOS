//! Connections that this PC opens, and ends without leaving traces.

use alloc::{vec, vec::Vec};
use core::net::SocketAddrV4;
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    socket::{tcp, udp},
    wire::IpAddress,
};

pub const FIRST_PORT: u16 = 49152;

pub struct Sockets {
    pub set: SocketSet<'static>,
    /// Still have to tell the other side that they are over.
    ending: Vec<SocketHandle>,
    port: u16,
}

impl Sockets {
    pub fn new(seed: u64) -> Sockets {
        Sockets {
            set: SocketSet::new(vec![]),
            ending: Vec::new(),
            port: (seed >> 16) as u16,
        }
    }

    pub fn connect(
        &mut self,
        interface: &mut Interface,
        to: SocketAddrV4,
        (receive, send): (usize, usize),
    ) -> Option<SocketHandle> {
        let own = self.next_port();
        let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
        let mut socket = tcp::Socket::new(buffer(receive), buffer(send));
        let to = (IpAddress::Ipv4(*to.ip()), to.port());
        socket.connect(interface.context(), to, own).ok()?;
        Some(self.set.add(socket))
    }

    /// Opens a port of its own for a few packets of this size.
    pub fn listen(&mut self, size: usize) -> Option<SocketHandle> {
        const PACKETS: usize = 4;
        let buffer = || {
            udp::PacketBuffer::new(
                vec![udp::PacketMetadata::EMPTY; PACKETS],
                vec![0; PACKETS * size],
            )
        };
        let mut socket = udp::Socket::new(buffer(), buffer());
        socket.bind(self.next_port()).ok()?;
        Some(self.set.add(socket))
    }

    fn next_port(&mut self) -> u16 {
        self.port = self.port.wrapping_add(1);
        FIRST_PORT + self.port % (u16::MAX - FIRST_PORT)
    }

    pub fn get(&mut self, handle: SocketHandle) -> &mut tcp::Socket<'static> {
        self.set.get_mut(handle)
    }

    pub fn end(&mut self, handle: SocketHandle) {
        self.get(handle).abort();
        self.ending.push(handle);
    }

    /// Call it after the interface had a chance to send.
    pub fn clean(&mut self) {
        for handle in self.ending.drain(..) {
            self.set.remove(handle);
        }
    }
}
