//! What Automation may ask of device management. There is no other way from it to
//! a device, see docs/adr/0056-automation-beside-devices.md
//!
//! No message contains a key, an address or a password, not even a public key.
//! Whoever takes over Automation learns names and states, and can switch only
//! what a person called harmless on a device with the right to control.

use alloc::string::String;
use serde::{Deserialize, Serialize};

use crate::Harm;

/// Something a person would name, such as a lamp or a window contact.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ThingId {
    /// What it belongs to, such as a device. Stays the same when that gets
    /// another name or address, and says nothing about its key.
    pub owner: [u8; 16],
    /// Its name there.
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThingKind {
    /// Can be switched on and off.
    Output,
    /// Only says whether it is on.
    Contact,
}

/// A function that a person accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceThing {
    pub id: ThingId,
    pub kind: ThingKind,
    /// What a person said is connected there. Often empty.
    pub about: String,
    pub harm: Harm,
    /// The name of the device.
    pub device: String,
    /// The tag of the group "Room".
    pub room: Option<String>,
    /// Measured at the pin. `None` if it is not known now.
    pub on: Option<bool>,
    /// The last visit worked.
    pub is_reached: bool,
    /// The rights of the device allow it, and nothing changed there.
    pub may_switch: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlRequest {
    /// What can do harm waits until a person agreed. Device management asks
    /// them itself and believes nobody else about it.
    Switch { id: u32, thing: ThingId, on: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlEvent {
    /// Sent first and with every change: whether this EvolOS uses the devices.
    /// A passive manager only keeps a copy, so it knows no states.
    Active(bool),
    /// Sent for each thing at the beginning, and after every change.
    Thing(DeviceThing),
    /// It does not exist any more. A device that is only away keeps its things.
    Gone(ThingId),
    /// All things were sent once.
    Complete,
    /// A person is asked now. Another answer follows.
    Waiting {
        id: u32,
    },
    /// Measured after the wish. Can be something else than the wish.
    Switched {
        id: u32,
        on: bool,
    },
    Failed {
        id: u32,
        problem: ControlProblem,
    },
}

/// Why something was not switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlProblem {
    /// The thing does not exist.
    Unknown,
    /// It cannot be switched.
    NotAnOutput,
    /// The rights of the device do not allow it, or the device has other
    /// functions than a person accepted.
    NotAllowed,
    /// A person said no, or did not answer in time.
    Declined,
    /// Nothing happened.
    Unreachable,
    /// The device got the wish, but nobody knows what became of it.
    Unconfirmed,
    /// Too much at once, or a person is asked about something else.
    Busy,
    /// Only the active manager of the unit can do it.
    Passive,
    /// The device did not want it, or its answer made no sense.
    Refused,
}
