//! What EvolOS and a microcontroller with EvolOS Embedded say to each other.
//!
//! The device only answers, it never starts to talk. [`frame`] describes how a
//! message travels. Nothing here needs a heap, so it fits on small chips.
#![cfg_attr(not(test), no_std)]

pub mod frame;
mod network;

pub use network::{Access, Change, Link, NetworkName, NetworkProblem, NetworkStatus, Password};

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

/// Changes when an old device or an old EvolOS would misunderstand a message.
pub const VERSION: u8 = 1;

pub const MAX_NAME: usize = 24;
pub const MAX_FUNCTIONS: usize = 16;

pub type Name = String<MAX_NAME>;
pub type Functions = Vec<Function, MAX_FUNCTIONS>;

/// Something that is connected to a pin, under the name a person gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Function {
    pub name: Name,
    pub pin: u8,
    pub kind: Kind,
}

/// `active_low` means that the function is on while the pin is low.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Output {
        active_low: bool,
        /// Its state after every start, also after a crash.
        safe: bool,
    },
    Input {
        active_low: bool,
        pull: Pull,
    },
}

/// The resistor inside the chip that holds an open input at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pull {
    None,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::large_enum_variant, reason = "there is no heap")]
pub enum Request {
    About,
    Functions,
    /// Replaces the whole description and keeps it. All outputs go to their
    /// safe state.
    Describe(Functions),
    Switch {
        name: Name,
        on: bool,
    },
    Read {
        name: Name,
    },
    Network,
    /// Tries another network and keeps it only if that works.
    Join(Access),
    /// Forgets the network.
    Leave,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    About(About),
    Functions(Functions),
    /// Saved and in use. The pins with these names have a second task.
    Described(Vec<Caution, MAX_FUNCTIONS>),
    /// Measured at the pin, so it can differ from what was asked for.
    State {
        on: bool,
    },
    Refused(Refusal),
    Network(NetworkStatus),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub chip: String<16>,
    pub firmware: String<16>,
    /// From the factory. It tells devices apart, but proves nothing.
    pub id: [u8; 6],
    pub uptime_seconds: u32,
    pub free_memory: u32,
    pub start: Start,
    pub description: Kept,
}

/// Why the device started the last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    Power,
    /// Asked for over the cable, for example after installing.
    Cable,
    /// The firmware found an error and started again.
    Crash,
    /// The firmware no longer reacted.
    Hang,
    LowVoltage,
    Other,
}

/// What the device found in its memory when it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kept {
    Nothing,
    Description,
    /// It cannot be used, so no pin was touched.
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caution {
    pub name: Name,
    pub task: Task,
}

/// What a chip uses a pin for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    /// Its level at the start decides how the chip starts.
    Start,
    /// The chip writes messages there while it starts.
    StartMessages,
    Flash,
    Usb,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// The frame was complete, but its content is no request.
    NotUnderstood,
    /// The device speaks another [`VERSION`], which is in its frame.
    OtherVersion,
    UnknownName,
    NotAnOutput,
    /// The function with this number, and nothing was changed.
    Description {
        index: u8,
        problem: Problem,
    },
    /// The memory of the device did not take it, and nothing was changed.
    NotSaved,
    /// No network has such a name or password.
    Access,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    /// Empty, or with characters other than letters, digits, spaces, `-` and `_`.
    Name,
    NameTwice,
    NoSuchPin,
    PinTwice,
    /// The chip cannot work without this pin.
    PinNeeded(Task),
}
