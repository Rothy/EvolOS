//! How the managers of a unit find and reach each other:
//! docs/adr/0051-units.md

use crate::ConnectionEvent;
use alloc::{string::String, vec::Vec};
use core::net::{IpAddr, SocketAddr};
use serde::{Deserialize, Serialize};

/// The only port of EvolOS that others can connect to, and only after
/// [`UnitConnectionRequest::Announce`] or [`UnitConnectionRequest::Listen`]. It is
/// next to the one of EvolOS Embedded.
pub const UNIT_PORT: u16 = 48631;

/// Connections that others opened have numbers from this one on. The program
/// uses smaller ones.
pub const FIRST_ACCEPTED: u32 = 1 << 31;

/// Everything that anybody in the home network may know about a unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub id: [u8; 16],
    pub name: String,
    /// Grows with each change of the active manager.
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitConnectionRequest {
    /// Tells the home network about this unit and accepts connections, until
    /// `None` comes. That also ends the connections others opened, except after
    /// [`UnitConnectionRequest::Listen`].
    Announce(Option<Announcement>),
    /// Looks for units for a few seconds.
    Find,
    /// Works only for [`UNIT_PORT`] and never leaves the home network.
    Open {
        id: u32,
        to: SocketAddr,
    },
    /// At most [`crate::MAX_TEXT`] bytes.
    Send {
        id: u32,
        data: Vec<u8>,
    },
    Close {
        id: u32,
    },
    /// With `true`, accepts connections also without announcing anything, until
    /// `false` comes. `Announce(None)` then only ends the announcement, and what
    /// others opened stays. `false` ends that too, unless a unit is announced. A new
    /// network cell has to be told again.
    Listen(bool),
    /// From now on, this connection belongs to whoever has the channel for
    /// [`crate::Service::PassedLine`]: that of [`crate::RemoteSide::Shown`] if somebody
    /// else opened it, so with a number from [`FIRST_ACCEPTED`] on, and that of
    /// [`crate::RemoteSide::Looker`] otherwise. A channel is for one connection. A new
    /// one waits for the next `Pass` of its side, and of two that wait, the newer one
    /// counts. If none is there yet, it has two seconds to come, or the connection ends.
    ///
    /// What was sent on it before still leaves first, and what arrives goes there and
    /// not here. Its end still comes here as `Closed`. `Close` ends it at once, so a
    /// goodbye that is still on its way gets lost. It is only for a small cell that does
    /// not end by itself.
    Pass {
        id: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnitConnectionEvent {
    /// Anybody can claim this. One unit can come several times, with other
    /// addresses.
    Found { unit: Announcement, at: SocketAddr },
    /// The search is over.
    Searched,
    /// `Opened` with a number from [`FIRST_ACCEPTED`] on means that somebody
    /// else opened the connection.
    Connection(ConnectionEvent),
    /// Where the connection with this number comes from. Before its `Opened`, and
    /// only if somebody else opened it. Messages about other connections can come
    /// between both. If no `Opened` follows, it means nothing.
    CameFrom { id: u32, at: IpAddr },
}

/// The small cell of a session has one connection and knows neither its number nor
/// where it leads. The channel can be there long before the connection, and what is
/// sent waits until then. If one of both ends, the other one ends too. Before that, what
/// was sent still leaves, and what arrived is still handed on, because the last message
/// is the goodbye. Whoever does not take it within two seconds gets no more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassedRequest {
    /// At most [`crate::MAX_TEXT`] bytes. The network takes no more from the channel
    /// than the connection can carry, so this also slows down whoever sends.
    Send(Vec<u8>),
}

/// See [`PassedRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PassedEvent {
    /// At most [`crate::MAX_TEXT`] bytes.
    Data(Vec<u8>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_TEXT, link::encode};
    use alloc::vec;
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn the_longest_ones_fit_into_a_message() {
        let data = vec![0xFF; MAX_TEXT];
        assert!(encode(&PassedRequest::Send(data.clone())).len() <= MAX_MESSAGE);
        assert!(encode(&PassedEvent::Data(data)).len() <= MAX_MESSAGE);
    }
}
