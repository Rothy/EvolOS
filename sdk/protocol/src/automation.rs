//! What Automation shows: one list of things, wherever they come from, see
//! docs/adr/0056-automation-beside-devices.md

use alloc::string::String;
use core::time::Duration;
use serde::{Deserialize, Serialize};

use crate::{ControlProblem, Harm, ThingId, ThingKind};

/// Numbers belong to one wish and come back with its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationRequest {
    /// A person or an order in the chat wants this.
    Switch { id: u32, thing: ThingId, on: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationEvent {
    /// Sent first and with every change.
    Devices(DevicesState),
    /// Sent for each thing at the beginning, and after every change.
    Thing(Thing),
    Gone(ThingId),
    /// A person has to agree first. Another answer follows.
    Waiting {
        id: u32,
    },
    Switched {
        id: u32,
        on: bool,
    },
    Failed {
        id: u32,
        problem: ControlProblem,
    },
}

/// Whether the things of device management can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevicesState {
    /// Device management does not answer, or has not told everything yet.
    #[default]
    Missing,
    /// Another EvolOS of the unit uses the devices.
    Passive,
    Active,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    pub id: ThingId,
    pub kind: ThingKind,
    /// What a person said about it. Often empty.
    pub about: String,
    pub harm: Harm,
    /// Where it comes from, such as the name of a device.
    pub from: String,
    pub room: Option<String>,
    /// What Automation wants. `None` until it wanted something, and again once
    /// it was switched elsewhere.
    pub desired: Option<bool>,
    /// Only what was measured. `None` if it is not known now.
    pub reported: Option<bool>,
    /// When somebody else switched it, on the steady clock of all cells.
    pub switched_elsewhere: Option<Duration>,
    pub is_reached: bool,
    pub may_switch: bool,
}
