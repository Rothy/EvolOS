//! The Wi-Fi of a device. Whoever may change it uses the same messages, over a
//! cable, over the network or on a screen of the device.

use core::{fmt, net::IpAddr};

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

pub type NetworkName = String<32>;
/// A device can have several at the same time.
pub type Addresses = Vec<IpAddr, 4>;

/// No message from the device ever contains it, and it cannot be printed by
/// mistake.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Password(pub String<63>);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password(hidden)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub name: NetworkName,
    /// Empty for a network without one.
    pub password: Password,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkStatus {
    /// The network the device goes back to after every start.
    pub kept: Option<NetworkName>,
    pub link: Link,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    /// The device knows no network.
    Off,
    /// With what went wrong the last time.
    Connecting(Option<NetworkProblem>),
    Connected {
        name: NetworkName,
        addresses: Addresses,
        /// In dBm. -50 is strong, -80 is weak.
        signal: i8,
    },
}

/// What became of the last wish for another network since the start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    None,
    Trying(NetworkName),
    /// It worked and is saved.
    Accepted(NetworkName),
    /// The device went back to the network it knew before.
    Failed(NetworkName, NetworkProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkProblem {
    NotFound,
    /// Most likely, because networks do not say it clearly.
    Password,
    /// Connected, but nobody assigned an address.
    NoAddress,
    NotSaved,
    Other,
    /// The network did not answer in time.
    Silent,
    /// Another reason, with its number in the standard for Wi-Fi (IEEE 802.11).
    /// From 200 on, the maker of the chip counts.
    Reason(u8),
}

/// Which of the networks that a device knows. The names are not enough, because
/// after a new password both can be the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Used {
    /// The device begins with it after every start.
    First,
    /// The one it tries if the first does not work.
    Second,
    /// Not saved. The device leaves it again unless somebody confirms it.
    Trial,
}

/// What the device knows about networks, never with a password.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Networks {
    pub first: Option<NetworkName>,
    pub second: Option<NetworkName>,
    /// The one it is in, or tries now.
    pub used: Option<Used>,
    /// In how many seconds the device goes back if nobody confirms the trial.
    pub back_in: Option<u32>,
    /// Gone as soon as this network works or somebody changes something.
    pub last: Option<Failed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    pub which: Used,
    pub name: NetworkName,
    pub trouble: Trouble,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
    Problem(NetworkProblem),
    /// It worked, but nobody confirmed it in time.
    NotConfirmed,
}
