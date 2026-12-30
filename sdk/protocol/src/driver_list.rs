//! A driver from the signed list: a person decides, the cell `updates` loads it,
//! and the manager checks it. After that it is like a driver that the person
//! built.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::{Bus, DeviceIds};

/// From the chat to the manager, which works on one at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverWish {
    /// Loads the list and looks in it for all devices without a driver.
    Find {
        /// The number of the newest list that this EvolOS ever saw.
        seen: u32,
    },
    /// A person agreed to exactly this one.
    Load { name: String, version: u32 },
}

/// From the manager to the chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverNews {
    /// One for each such device that the list has a driver for.
    Found(ListedDriver),
    /// That was all. The number of the list is the newest one from now on.
    Checked { number: u32 },
    /// Comes with memory that begins with the program and is empty after it. It
    /// is what the list says.
    Loaded { bytes: u32 },
    /// The end of the wish.
    Failed(DriverProblem),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedDriver {
    pub name: String,
    pub version: u32,
    /// Who signed the list.
    pub publisher: String,
    /// The device that it was found for.
    pub bus: Bus,
    pub vendor: u16,
    pub product: u16,
    pub bytes: u32,
    /// The version of EvolOS that a person used it with, and it worked.
    pub tested: Option<String>,
    /// Only a newer EvolOS can run it.
    pub needs_newer: bool,
}

impl ListedDriver {
    pub const fn ids(&self) -> DeviceIds {
        DeviceIds {
            bus: self.bus,
            vendor: self.vendor,
            product: self.product,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverProblem {
    /// This PC has no way into the internet.
    Offline,
    Unreachable,
    /// The time is wrong, so nobody can check who the server is.
    Clock,
    /// The list is not signed by somebody this version trusts.
    Signature,
    /// The list is signed, but this version does not understand it.
    Unusable,
    /// The list is older than one that this EvolOS saw before.
    Older,
    /// The program is not what the list says.
    WrongFile,
    /// Something else loads just now.
    Busy,
    /// Only between `updates` and the manager: there is no list yet.
    NoList,
}
