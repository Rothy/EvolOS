//! What EvolOS and a microcontroller with EvolOS Embedded say to each other.
//!
//! A device never calls EvolOS, it only answers. It calls other devices with the
//! same messages if EvolOS introduced them. [`frame`] describes how a
//! message travels over a cable or an encrypted connection. Nothing here needs a heap, so it fits on small chips.
#![cfg_attr(not(test), no_std)]

pub mod frame;
mod helper;
mod manager;
mod neighbor;
mod network;
mod owner;
pub mod package;
mod part;
mod rule;
mod update;

pub use helper::{
    ABOVE, BELOW, Contact, Ear, HEARD_PART, Heard, LISTENING_PIN, MEASURING_PIN, MOST_MILLIVOLTS,
    SPEEDS, Voltage, readable,
};
pub use manager::{MAX_STEP, Managers};
pub use neighbor::{
    Event, Events, MAX_EVENTS, MAX_PERMITS, MAX_TARGETS, Permit, Permits, Target, Targets,
};
pub use network::{
    Access, Addresses, Change, Failed, Link, NetworkName, NetworkProblem, NetworkStatus, Networks,
    Password, Trouble, Used,
};
pub use owner::{MAX_OWNERS, Owner, Owners, PublicKey, Right, Rights};
pub use part::{
    AllHealth, Found, Health, MAX_PARTS, MAX_VALUES, PICTURE_PART, Part, Picture, Value, Values,
};
pub use rule::{By, Desired, MAX_RULES, Rule, Rules, Status, Stopped, TIMES, When};
pub use update::{Firmware, LastUpdate, MAX_PUBLISHERS, Offer, PART, Publisher, Publishers};

use heapless::{String, Vec};
use serde::{Deserialize, Serialize};

/// Changes when an old device or an old EvolOS would misunderstand a message.
pub const VERSION: u8 = 3;

pub const MAX_NAME: usize = 24;
pub const MAX_FUNCTIONS: usize = 16;

/// Where a device waits for the connections of its owners, over TCP. Before
/// each message, its length comes in two bytes, the higher one first.
pub const PORT: u16 = 48630;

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
    /// Two wires (I2C) for many parts. The pin of the function carries the
    /// data. A device has at most one.
    Bus {
        clock: u8,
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
pub enum Request {
    About,
    Functions,
    /// Replaces the whole description and keeps it. All outputs go to their
    /// safe state. Rules for something that changed are removed.
    Describe(Functions),
    Switch {
        name: Name,
        on: bool,
    },
    Read {
        name: Name,
    },
    Network,
    /// Tries another network and keeps it only if that works. It becomes the
    /// only one.
    Join(Access),
    /// Forgets all networks.
    Leave,
    /// Gives the device a name.
    Rename(Name),
    /// The key of the device and its owners.
    Owners,
    /// Also changes the owner with this key. Only over the cable.
    AddOwner(Owner),
    /// Only over the cable.
    RemoveOwner(PublicKey),
    /// Forgets everything, also its own key. Only over the cable.
    Forget,
    /// Whose firmware the device takes.
    Publishers,
    /// Only over the cable.
    Trust(Publisher),
    /// Only over the cable.
    Distrust(PublicKey),
    /// Starts to send a firmware, or goes on with the same one.
    Update(Offer),
    /// The next bytes of it.
    Part {
        start: u32,
        data: Vec<u8, PART>,
    },
    /// Starts the firmware on trial once all of it is there.
    Install,
    /// Which known parts are on the bus now.
    Search,
    /// What the part at this address measured last.
    Measure(u8),
    /// What the screen shows, from this byte.
    Picture {
        start: u16,
    },
    /// What an output should do, and what it does.
    Status(Name),
    Rules,
    /// Also replaces the rule that the output has. The output goes to its safe
    /// state first.
    SetRule(Rule),
    /// Removes the rule of this output, which goes to its safe state.
    RemoveRule(Name),
    /// Gives an output that somebody switched back to its rule.
    Resume(Name),
    /// Which other devices may do what here.
    Permits,
    Permit(Permit),
    Forbid(Permit),
    /// Which outputs of other devices this one uses.
    Targets,
    /// Also replaces the one with this name.
    SetTarget(Target),
    /// Also removes its rule. The other device keeps its state.
    RemoveTarget(Name),
    /// What happened after the event with this number, 0 for everything. All of
    /// it comes too if the number is not known, because the device started again.
    Events(u32),
    /// Which EvolOS manage the device together, and which one leads.
    Managers,
    /// Replaces the list. Whoever is no longer in it loses all access. Over the
    /// network only from the leader, with the same number and a higher counter,
    /// and it can give nobody more rights than it has. An empty list ends the
    /// unit, only over the cable.
    SetManagers(Managers),
    /// The manager who asks wants to lead with this number.
    Lead(u32),
    /// How each part on the bus is doing that worked since the device started.
    /// Firmware before 0.8.0 does not understand it.
    Health,
    /// How high the voltage at a free pin is. Firmware before 0.9.0 understands
    /// neither this nor the next two.
    Voltage(u8),
    /// Listens to the serial port of another device, or stops with it. A new
    /// description ends it if it needs the pin, and so does a start.
    Listen(Option<Ear>),
    /// What was heard, from the character with this number.
    Heard(u32),
    /// Both networks that the device keeps, and which one it uses. Firmware
    /// before 0.10.0 understands neither this nor the next three.
    Networks,
    /// Keeps a second network and stays in the first. It can have the same name
    /// and another password.
    Prepare(Access),
    /// Goes to another network and comes back, unless [`Request::Confirm`]
    /// arrives there in time. Nothing is saved before.
    Move(Access),
    /// The device was reached in this network, so it becomes the first. Never
    /// over the cable, which proves nothing.
    Confirm {
        which: Used,
        /// Whether the other one stays as the second. After a trial, that is the
        /// one from before.
        keep_other: bool,
    },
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
    Renamed,
    Owners {
        /// `None` until the device had secure random numbers to make one.
        key: Option<PublicKey>,
        owners: Owners,
    },
    Forgotten,
    Publishers(Publishers),
    /// The device waits for the part that starts here.
    Next(u32),
    /// The device starts again at once, with the new firmware.
    Installing,
    Found(Found),
    /// Empty if the part has not measured anything yet, or never does.
    Measured(Values),
    Picture(Picture),
    Status(Status),
    Rules(Rules),
    Permits(Permits),
    Targets(Targets),
    /// The oldest first.
    Events(Events),
    Managers(Managers),
    Health(AllHealth),
    Voltage(Voltage),
    /// Whether the device listens now.
    Listening(bool),
    Heard(Heard),
    Networks(Networks),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    /// Empty until somebody gives it one.
    pub name: Name,
    pub chip: String<16>,
    pub firmware: String<16>,
    /// From the factory. It tells devices apart, but proves nothing.
    pub id: [u8; 6],
    pub uptime_seconds: u32,
    pub free_memory: u32,
    pub start: Start,
    pub description: Kept,
    pub update: LastUpdate,
}

/// Why the device started the last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    Power,
    /// Asked for over the cable, for example after installing.
    Cable,
    /// For a new firmware.
    Update,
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
    /// The memory of the device did not take it, and nothing was changed. After
    /// [`Request::Forget`], a part can be forgotten already, and after
    /// [`Request::Describe`], rules for something that would have changed.
    NotSaved,
    /// No network has such a name or password.
    Access,
    /// A name is empty, or has characters that are not allowed, see
    /// [`Problem::Name`].
    Name,
    /// The owner does not have this right.
    NotAllowed(Right),
    /// Only whoever holds the cable may do this.
    OnlyCable,
    /// This key cannot belong to anybody.
    Key,
    TooManyOwners,
    TooManyPublishers,
    /// The device trusts no publisher with this key, or the signature is wrong.
    Signature,
    /// The firmware is for another chip.
    OtherChip,
    /// There is no room for a firmware of this length.
    Length,
    /// There is no update to which this belongs. Start it again.
    NoUpdate,
    /// What arrived is not what was signed. Start again.
    Damaged,
    /// The bootloader could not go back to the old firmware. The device needs
    /// the cable once.
    Bootloader,
    /// This function is a bus, which can neither be switched nor read.
    Bus,
    NoBus,
    /// No part that works is at this address.
    NoSuchPart,
    /// There is no screen, or it shows nothing yet.
    NoScreen,
    /// This output has no rule.
    NoRule,
    /// A rule waits for something that is no input.
    NotAnInput,
    /// A time in a rule is not in [`TIMES`].
    Time,
    /// The values for on and off are the same.
    SameValues,
    TooManyRules,
    TooManyPermits,
    TooManyTargets,
    /// This function belongs to another device.
    NotHere,
    /// Another manager leads, with this number. The own one was lower, or more
    /// than [`MAX_STEP`] higher.
    NotLeading {
        number: u32,
    },
    /// The list of managers is not newer or does not fit together, or whoever
    /// asks may not change it like this.
    ManagerList,
    /// Something else needs this pin, or the chip has no such pin.
    PinInUse,
    /// This chip cannot measure at this pin, or not at all.
    CannotMeasure,
    /// It is not one of [`SPEEDS`].
    Speed,
    NotListening,
    /// The device is on trial in another network or uses its second one. That has
    /// to be confirmed or over first.
    NotConfirmed,
    /// The device is not in this network now.
    NotInUse,
    /// This is only possible over the network.
    OnlyNetwork,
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
    SecondBus,
}
