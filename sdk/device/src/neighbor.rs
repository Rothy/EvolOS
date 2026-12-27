//! Devices that talk directly to each other. EvolOS introduces them, and is not
//! needed after that.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use heapless::Vec;
use serde::{Deserialize, Serialize};

use crate::{By, Name, PublicKey};

pub const MAX_PERMITS: usize = 4;
pub const MAX_TARGETS: usize = 3;
pub const MAX_EVENTS: usize = 12;

pub type Permits = Vec<Permit, MAX_PERMITS>;
pub type Targets = Vec<Target, MAX_TARGETS>;
pub type Events = Vec<Event, MAX_EVENTS>;

/// Another device may read and switch this one function, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permit {
    pub key: PublicKey,
    pub function: Name,
}

/// An output of another device. Rules use it under its name here, like an
/// output of their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub name: Name,
    /// Who has to answer, whatever the address is.
    pub key: PublicKey,
    /// Only valid inside the home network. It never changes.
    pub ipv6: Option<Ipv6Addr>,
    pub ipv4: Option<Ipv4Addr>,
    /// Its name on the other device.
    pub function: Name,
    /// What a rule without a value wants there.
    pub safe: bool,
}

impl Target {
    /// Where to look for it, the best place first.
    pub fn places(&self) -> impl Iterator<Item = IpAddr> {
        let first = self.ipv6.map(IpAddr::V6);
        first.into_iter().chain(self.ipv4.map(IpAddr::V4))
    }
}

/// An output changed, or somebody wanted it to. A device keeps the last ones
/// until it starts again, for an EvolOS that was off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Grows by one with each event since the start.
    pub number: u32,
    /// Seconds since the start.
    pub time: u32,
    pub output: Name,
    pub desired: bool,
    pub by: By,
    /// At the pin, or as the other device says it. `None` if it did not say
    /// anything yet.
    pub reported: Option<bool>,
}
