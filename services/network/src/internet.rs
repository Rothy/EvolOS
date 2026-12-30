//! Connections to servers in the internet, and the few that EvolOS uses itself.

use crate::{
    connections::{Connections, MOST, SEND},
    sockets::Sockets,
};
use alloc::vec::Vec;
use core::{
    net::{Ipv4Addr, SocketAddrV4},
    task::Poll,
    time::Duration,
};
use evolos_protocol::is_cloud;
use smoltcp::{
    iface::{Interface, SocketHandle},
    socket::dns,
    wire::{DnsQueryType, IpAddress},
};

/// Where the files of the project and the language models are, and at the second
/// what people share. GitHub sends downloads on to the third. Models of the
/// providers in [`is_cloud`] can be asked as well.
const SERVERS: &[&str] = &[
    "github.com",
    "api.github.com",
    "release-assets.githubusercontent.com",
    "raw.githubusercontent.com",
    "huggingface.co",
];
/// Hugging Face sends downloads on to a server below this name, such as
/// `us.aws.cdn.hf.co`. Which one depends on the place and can change.
const DOWNLOADS: &str = ".cdn.hf.co";
/// Encrypted connections only.
const PORT: u16 = 443;
const RECEIVE: usize = 64 << 10;
const CONNECT_LIMIT: Duration = Duration::from_secs(10);
pub const NAMES_LIMIT: Duration = Duration::from_secs(6);

struct Question {
    id: u32,
    query: dns::QueryHandle,
    since: Duration,
}

pub struct Internet {
    names: SocketHandle,
    questions: Vec<Question>,
    pub connections: Connections,
}

impl Internet {
    pub fn new(names: SocketHandle) -> Internet {
        Internet {
            names,
            questions: Vec::new(),
            connections: Connections::new((RECEIVE, SEND), CONNECT_LIMIT),
        }
    }

    /// Asks for the address of the server first. Whether it is allowed is known
    /// before.
    pub fn open(
        &mut self,
        id: u32,
        server: &str,
        names: Ipv4Addr,
        interface: &mut Interface,
        sockets: &mut Sockets,
        now: Duration,
    ) {
        let is_asked = self.questions.iter().any(|question| question.id == id);
        if is_asked || self.questions.len() >= MOST {
            return self.connections.refuse(id);
        }
        let socket = sockets.set.get_mut::<dns::Socket>(self.names);
        socket.update_servers(&[IpAddress::Ipv4(names)]);
        match socket.start_query(interface.context(), server, DnsQueryType::A) {
            Ok(query) => self.questions.push(Question {
                id,
                query,
                since: now,
            }),
            Err(_) => self.connections.refuse(id),
        }
    }

    pub fn close(&mut self, id: u32, sockets: &mut Sockets) {
        let socket = sockets.set.get_mut::<dns::Socket>(self.names);
        self.questions.retain(|question| {
            if question.id == id {
                socket.cancel_query(question.query);
            }
            question.id != id
        });
        self.connections.close(id, sockets);
    }

    pub fn close_all(&mut self, sockets: &mut Sockets) {
        let socket = sockets.set.get_mut::<dns::Socket>(self.names);
        for Question { id, query, .. } in self.questions.drain(..) {
            socket.cancel_query(query);
            self.connections.refuse(id);
        }
        self.connections.close_all(sockets);
    }

    pub fn is_connecting(&self) -> bool {
        !self.questions.is_empty() || self.connections.is_connecting()
    }

    pub fn poll(&mut self, interface: &mut Interface, sockets: &mut Sockets, now: Duration) {
        let mut index = 0;
        while let Some(&Question { id, query, since }) = self.questions.get(index) {
            let socket = sockets.set.get_mut::<dns::Socket>(self.names);
            let Poll::Ready(address) = public_address(socket, query, now < since + NAMES_LIMIT)
            else {
                index += 1;
                continue;
            };
            self.questions.remove(index);
            match address {
                Some(address) => {
                    let to = SocketAddrV4::new(address, PORT);
                    self.connections
                        .open(id, to.into(), interface, sockets, now);
                }
                None => self.connections.refuse(id),
            }
        }
        self.connections.poll(sockets, now);
    }
}

/// Whether EvolOS uses this server.
pub fn is_known(server: &str) -> bool {
    let is_label = |label: &str| {
        let is_fine = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        !label.is_empty() && label.bytes().all(is_fine)
    };
    let below = server.strip_suffix(DOWNLOADS);
    SERVERS.contains(&server)
        || is_cloud(server)
        || below.is_some_and(|below| below.split('.').all(is_label))
}

/// The answer to a question for a name, which ends without patience.
pub fn public_address(
    socket: &mut dns::Socket,
    query: dns::QueryHandle,
    has_patience: bool,
) -> Poll<Option<Ipv4Addr>> {
    Poll::Ready(match socket.get_query_result(query) {
        Err(dns::GetQueryResultError::Pending) if has_patience => return Poll::Pending,
        Err(dns::GetQueryResultError::Pending) => {
            socket.cancel_query(query);
            None
        }
        Err(dns::GetQueryResultError::Failed) => None,
        Ok(addresses) => addresses
            .iter()
            .filter_map(|address| match address {
                IpAddress::Ipv4(address) => Some(*address),
                // It was not asked for.
                IpAddress::Ipv6(_) => None,
            })
            .find(|&address| is_public(address)),
    })
}

/// Whoever answers for a name must not lead EvolOS to a device at home.
fn is_public(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    let is_shared = first == 100 && second & 0xC0 == 64;
    let is_reserved = first == 0 || first >= 240;
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || is_shared
        || is_reserved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_servers() {
        for (address, is_fine) in [
            ("140.82.121.3", true),
            ("185.199.108.133", true),
            ("100.63.0.1", true),
            ("100.128.0.1", true),
            ("172.32.0.1", true),
            ("0.0.0.0", false),
            ("10.1.2.3", false),
            ("100.64.0.1", false),
            ("100.127.255.255", false),
            ("127.0.0.1", false),
            ("169.254.1.1", false),
            ("172.16.0.1", false),
            ("192.168.1.1", false),
            ("224.0.0.1", false),
            ("240.0.0.1", false),
            ("255.255.255.255", false),
        ] {
            assert_eq!(is_public(address.parse().unwrap()), is_fine, "{address}");
        }
    }

    #[test]
    fn only_a_few_servers_are_known() {
        for server in [
            "github.com",
            "api.github.com",
            "huggingface.co",
            "us.aws.cdn.hf.co",
            "eu.aws.cdn.hf.co",
            "cas-bridge.cdn.hf.co",
            "api.mistral.ai",
            "evolos.openai.azure.com",
            "evolos.services.ai.azure.com",
        ] {
            assert!(is_known(server), "{server}");
        }
        for server in [
            "",
            "github.com.",
            "gist.github.com",
            "uploads.github.com",
            "example.com",
            "hf.co",
            "cdn.hf.co",
            ".cdn.hf.co",
            "us..cdn.hf.co",
            ".us.cdn.hf.co",
            "us.aws.cdn.hf.co.",
            "evilcdn.hf.co",
            "us.evilcdn.hf.co",
            "cdn-hf.co",
            "example.com/.cdn.hf.co",
            "us.aws.cdn.hf.co.example.com",
            "mistral.ai",
            "a.b.openai.azure.com",
            "openai.azure.com",
            "evolos.openai.azure.com.example.com",
        ] {
            assert!(!is_known(server), "{server}");
        }
    }
}
