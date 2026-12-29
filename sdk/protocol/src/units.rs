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
