//! The devices that belong to this EvolOS: microcontrollers with EvolOS Embedded
//! and, later, other computers with EvolOS.
//!
//! No message contains a key that has to stay secret, and none gives the chat
//! a way to a device around the rights. The key of a device tells which one it
//! is, because names and addresses can change.

use alloc::{string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Caution, Function, PublicKey, Refusal, Right, Rights};
use serde::{Deserialize, Serialize};

use crate::{Saving, Tag};

/// Many homes and offices have hundreds.
pub const MAX_DEVICES: usize = 500;
/// Folders inside of each other.
pub const MAX_FOLDERS: usize = 3;

/// The storage keeps the list for the cell `devices` and does not read it. A
/// list comes in parts of at most [`crate::MAX_TEXT`] bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceListEvent {
    /// What is on the stick, empty on a new one. Can come late, and comes again
    /// only to a new cell. Before that, nothing can be saved.
    Content {
        data: Vec<u8>,
        last: bool,
    },
    Saving(Saving),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceListRequest {
    Save { data: Vec<u8>, last: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    /// A microcontroller with EvolOS Embedded.
    Embedded,
    /// A computer with EvolOS. None can be paired yet.
    Computer,
}

/// What a device can be used for. The view shows a part for each, so it does not
/// have to know the kinds. A screen, programs and secrets will follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offers {
    /// Named things that can be read or switched.
    pub functions: bool,
}

/// Characters in what a person says about a function.
pub const MAX_SAID: usize = 40;

/// What EvolOS uses of a device right after pairing. Only a person gives more,
/// never a model.
pub const FIRST_RIGHTS: Rights = Rights {
    observe: true,
    control: false,
    develop: false,
};

/// What a person says about a function. The device cannot know it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// What is connected. At most [`MAX_SAID`] characters.
    pub about: String,
    pub harm: Harm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Harm {
    /// Nobody said anything, so it counts as harmful.
    #[default]
    Unknown,
    Harmless,
    /// Such as a motor or a heater.
    Possible,
}

/// Asks the service for devices. A number belongs to one wish and comes back
/// with its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevicesRequest {
    Read {
        id: u32,
        device: PublicKey,
        function: String,
    },
    Switch {
        id: u32,
        device: PublicKey,
        function: String,
        on: bool,
        /// The person agreed to exactly this.
        agreed: bool,
    },
    /// Replaces the whole description. Only after a person agreed to it.
    Describe {
        id: u32,
        device: PublicKey,
        functions: Vec<Function>,
    },
    /// Replaces all tags. They only sort and give no rights.
    Tag {
        device: PublicKey,
        tags: Vec<Tag>,
    },
    /// The groups of tags that make folders, at most [`MAX_FOLDERS`].
    Folders(Vec<String>),
    /// Only a person may cause this and everything below, never a model.
    Allow {
        device: PublicKey,
        rights: Rights,
    },
    Rename {
        device: PublicKey,
        name: String,
    },
    Say {
        device: PublicKey,
        function: String,
        said: Said,
    },
    /// The person has seen these functions of the device and accepts them.
    Accept {
        device: PublicKey,
        functions: Vec<Function>,
    },
    Remove {
        device: PublicKey,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevicesEvent {
    /// The groups that make folders. Sent first and after every change.
    Folders(Vec<String>),
    /// Sent first for each device and after every change. As many
    /// [`DevicesEvent::Function`] as it says follow.
    Device(DeviceInfo),
    Function {
        device: PublicKey,
        index: u8,
        function: FunctionInfo,
    },
    /// The device has other functions than a person accepted. Nothing works
    /// until a person accepts these.
    Changed {
        device: PublicKey,
        functions: Vec<Function>,
    },
    Removed(PublicKey),
    /// Measured at the pin.
    State {
        id: u32,
        on: bool,
    },
    /// The device uses the new description. These pins have a second task.
    Described {
        id: u32,
        cautions: Vec<Caution>,
    },
    Failed {
        id: u32,
        problem: DeviceProblem,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub key: PublicKey,
    pub kind: DeviceKind,
    pub offers: Offers,
    pub name: String,
    pub tags: Vec<Tag>,
    pub rights: Rights,
    /// The last visit worked.
    pub is_connected: bool,
    /// Somebody answers at its address, but not as this device, or it does not
    /// know this EvolOS any more.
    pub is_refused: bool,
    /// Where it was reached last.
    pub address: Option<SocketAddr>,
    /// On the steady clock of all cells. `None` if it was not reached since
    /// EvolOS started.
    pub last_contact: Option<Duration>,
    /// As the device says. Empty until then.
    pub chip: String,
    pub firmware: String,
    pub functions: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub function: Function,
    pub said: Said,
    /// The last measured state, `None` if it is not known.
    pub on: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceProblem {
    UnknownDevice,
    UnknownFunction,
    NotAnOutput,
    /// A person has to give this right first.
    Missing(Right),
    /// A person has to agree first.
    Consent,
    /// The device has other functions than a person accepted.
    Changed,
    /// It was not reached, so nothing happened.
    Unreachable,
    /// It got the wish, but nobody knows what became of it.
    Unconfirmed,
    /// Too many wishes at once.
    Busy,
    /// More functions than a device can have.
    TooMany,
    /// The device does not want it.
    Refused(Refusal),
    /// The answer of the device makes no sense.
    Nonsense,
}
