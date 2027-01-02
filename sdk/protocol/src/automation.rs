//! What Automation shows: one list of things, wherever they come from, see
//! docs/adr/0056-automation-beside-devices.md

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use serde::{Deserialize, Serialize};

use crate::{
    ControlProblem, Harm, KnownPlan, MAX_DEVICES, NetDevice, Plan, RoomView, Sensor, ThingId,
    ThingKind, Use,
};

/// Whoever receives more ignores them.
pub const MAX_THINGS: usize = MAX_DEVICES * evolos_device::MAX_FUNCTIONS;
/// The same for measured values.
pub const MAX_SENSORS: usize = MAX_DEVICES * evolos_device::MAX_PARTS;

/// A number belongs to one wish on one channel and comes back with its answer. A
/// new channel ends all of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationRequest {
    /// A person or an order in the chat wants this.
    Switch {
        id: u32,
        thing: ThingId,
        on: bool,
    },
    /// A person said what this sensor is for. `None` ends its automation, and the
    /// question is there again.
    Choose {
        id: u32,
        sensor: ThingId,
        what_for: Option<Use>,
    },
    /// A person holds this sensor in the hand now. Its next state says what comes
    /// of it.
    Prove(ThingId),
    /// Whether a person wants to hear of this sensor by itself.
    Quiet {
        sensor: ThingId,
        is_quiet: bool,
    },
    /// A person made a group, or changed the one with this number. The parts of a
    /// [`crate::Group`], see [`crate::in_parts`]. The answer to the last one is as for
    /// `Choose`.
    SaveGroup {
        id: u32,
        number: Option<u32>,
        data: Vec<u8>,
        last: bool,
    },
    /// Its members stay. The answer is as for `Choose`.
    RemoveGroup {
        id: u32,
        number: u32,
    },
    /// A person made a net, or changed the one with this number. As for `SaveGroup`, with
    /// the parts of a [`crate::Net`].
    SaveNet {
        id: u32,
        number: Option<u32>,
        data: Vec<u8>,
        last: bool,
    },
    /// Its plans go with it. The last net stays, so for that one the answer is a no.
    RemoveNet {
        id: u32,
        number: u32,
    },
    /// A person agreed to this plan, or changed the one with this number. The answer is as
    /// for `Choose`.
    SavePlan {
        id: u32,
        number: Option<u32>,
        plan: Plan,
    },
    RemovePlan {
        id: u32,
        number: u32,
    },
    /// A person wants to see now what the plan does, whatever time it is. Nothing answers
    /// it, but the plan has a new last run. A plan that a person stopped does it too.
    TryPlan(u32),
    /// The IANA name of the time zone that a person chose, such as `Europe/Berlin`. Sent
    /// first on each channel and after every change. Automation remembers it.
    Zone(String),
    /// A person wants to keep this view of the rooms, or changed the one with this number.
    /// The answer is as for `Choose`.
    SaveView {
        id: u32,
        number: Option<u32>,
        view: RoomView,
    },
    RemoveView {
        id: u32,
        number: u32,
    },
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
    /// Sent for each sensor at the beginning, and after every change.
    Sensor(Sensor),
    SensorGone(ThingId),
    /// What a person chose is saved. Nothing is promised before that.
    Chosen {
        id: u32,
    },
    /// It is not saved, so nothing has changed.
    NotChosen {
        id: u32,
    },
    /// Whether another version wrote what is saved, so that this one cannot read it and
    /// saves nothing new. Sent when that changes, and it is not so at the beginning. The
    /// way out is [`crate::DevicesRequest::StartAutomationOver`].
    Unreadable(bool),
    /// Sent for each group at the beginning, and after every change. Before the
    /// `Chosen` of the request that made it. The parts of a [`crate::KnownGroup`], see
    /// [`crate::in_parts`].
    Group {
        data: Vec<u8>,
        last: bool,
    },
    GroupGone(u32),
    /// As `Group`, with the parts of a number and its [`crate::Net`]. There is always at
    /// least one net.
    Net {
        data: Vec<u8>,
        last: bool,
    },
    /// Its plans are gone as well, and each of them comes as `PlanGone` before that.
    NetGone(u32),
    /// Sent for each plan at the beginning, and after every change. Its net is there
    /// before.
    Plan(KnownPlan),
    PlanGone(u32),
    /// Sent for each device at the beginning, and after every change.
    NetDevice(NetDevice),
    NetDeviceGone([u8; 16]),
    /// Sent for each view at the beginning, and after every change. Its net is there
    /// before. Automation gives the number, and no other view gets it.
    View {
        number: u32,
        view: RoomView,
    },
    /// Comes before `NetGone`, if it went with its net.
    ViewGone(u32),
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
    /// What Automation wants. `None` until a wish of it was carried out, and again
    /// once something else was measured after that.
    pub desired: Option<bool>,
    /// Only what was measured. `None` if it is not known.
    pub reported: Option<bool>,
    /// As in [`crate::DeviceThing::measured`]: set if the reported state can be old.
    pub measured: Option<Duration>,
    /// When EvolOS noticed that it is no longer as Automation left it, on the
    /// steady clock of all cells. It can have happened earlier, and nobody knows
    /// why: somebody switched it, a rule did, or the device started again.
    pub changed_elsewhere: Option<Duration>,
    pub is_reached: bool,
    pub may_switch: bool,
}
