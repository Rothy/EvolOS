//! Connections that this PC opens, and ends without leaving traces.

use alloc::{vec, vec::Vec};
use core::net::SocketAddr;
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    socket::{tcp, udp},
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
        to: SocketAddr,
        (receive, send): (usize, usize),
    ) -> Option<SocketHandle> {
        let own = self.next_port();
        let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
        let mut socket = tcp::Socket::new(buffer(receive), buffer(send));
        socket.connect(interface.context(), to, own).ok()?;
        Some(self.set.add(socket))
    }

    /// Opens a port of its own for a few packets of this size.
    pub fn listen(&mut self, size: usize) -> Option<SocketHandle> {
        const PACKETS: usize = 4;
        let port = self.next_port();
        self.bind(port, PACKETS, size)
    }

    /// Opens this port for so many packets of this size.
    pub fn bind(&mut self, port: u16, packets: usize, size: usize) -> Option<SocketHandle> {
        let buffer = || {
            udp::PacketBuffer::new(
                vec![udp::PacketMetadata::EMPTY; packets],
                vec![0; packets * size],
            )
        };
        let mut socket = udp::Socket::new(buffer(), buffer());
        socket.bind(port).ok()?;
        // Nobody behind a router can send with it, see RFC 6762, 11.
        socket.set_hop_limit(Some(255));
        Some(self.set.add(socket))
    }

    /// Whether every packet has left this port.
    pub fn has_sent(&self, handle: SocketHandle) -> bool {
        self.set.get::<udp::Socket>(handle).send_queue() == 0
    }

    /// Waits for one connection at this port. `None` if that cannot be a port.
    pub fn wait(&mut self, port: u16, (receive, send): (usize, usize)) -> Option<SocketHandle> {
        let buffer = |size| tcp::SocketBuffer::new(vec![0; size]);
        let mut socket = tcp::Socket::new(buffer(receive), buffer(send));
        socket.listen(port).ok()?;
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
