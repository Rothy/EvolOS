//! What Automation may ask of device management. There is no other way from it to
//! a device, see docs/adr/0056-automation-beside-devices.md
//!
//! No message contains a key, an address or a password, not even a public key.
//! Whoever takes over Automation learns names and states, and can switch only
//! what a person called harmless on a device with the right to control.
//!
//! These messages also travel between two EvolOS, which can have different
//! versions. So everything here keeps its form, and new ones stand at the end.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Harm, NetDevice};

/// Something a person would name, such as a lamp or a window contact.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ThingId {
    /// What it belongs to, such as a device. Stays the same when that gets
    /// another name or address, and says nothing about its key.
    pub owner: [u8; 16],
    /// Its name there.
    pub name: String,
}

/// Names the device to Automation. The same on every EvolOS of a unit and after
/// each start, and the way back to the key is closed.
pub fn owner(key: &PublicKey) -> [u8; 16] {
    let mut hash = Sha256::new();
    hash.update(b"EvolOS names a device for automations 1");
    hash.update(key.0);
    let hash: [u8; 32] = hash.finalize().into();
    *hash.first_chunk().expect("a hash has 32 bytes")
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
    /// Measured at the pin. `None` if it is not known, and without the right to
    /// observe.
    pub on: Option<bool>,
    /// Set while a device that is reached waits for its next visit: when it was
    /// measured last, on the steady clock of all cells. Until then, nobody knows
    /// whether it is still so. `None` means that it is measured all the time.
    pub measured: Option<Duration>,
    /// The last visit worked.
    pub is_reached: bool,
    /// The rights of the device allow it, and nothing changed there.
    pub may_switch: bool,
}

/// One value that a part on the bus of a device measures, such as a temperature.
/// Only with the right to observe and a description that a person accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSensor {
    /// Its name is the address of the part, a colon and `what`, such as
    /// "5F:temperature". No function has a colon in its name.
    pub id: ThingId,
    /// The name of its manufacturer for the part, such as "HTS221".
    pub part: String,
    /// The part said what it is. Otherwise, only the address fits.
    pub is_certain: bool,
    pub what: String,
    pub unit: String,
    /// Thousandths of the unit. `None` if the part does not answer, or if nobody
    /// may know it.
    pub thousandths: Option<i32>,
    /// When it was measured, on the steady clock of all cells and right within about
    /// ten seconds. While the network to another EvolOS with the devices fails, a value
    /// can come up to half a minute late, and looks that much newer. `None` if nobody
    /// knows how old it is.
    pub measured: Option<Duration>,
    /// The name of the device.
    pub device: String,
    /// The tag of the group "Room".
    pub room: Option<String>,
    /// The last visit worked. The value stays if the next one does not.
    pub is_reached: bool,
}

/// What a device does by itself with one of its outputs, also while EvolOS is off. An output
/// has at most one, see docs/adr/0046-desired-and-reported.md
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputRule {
    /// Otherwise the device keeps it, but it switches nothing.
    pub runs: bool,
    pub when: RuleWhen,
    /// Milliseconds that the output may be out of its safe state at a time. It holds for
    /// everybody, also for a person who switches it by hand.
    pub longest: Option<u32>,
}

/// Times are in milliseconds, and values in thousandths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleWhen {
    /// On for this time when the input goes on. Each time that it goes on again, the time
    /// begins anew, as at EvolOS. A device that cannot do that gets no such rule, and the
    /// answer is [`ControlProblem::TooOld`].
    Pressed { input: ThingId, time: u32 },
    /// On from `on` in the direction away from `off`, until it is back at `off`.
    Measured { sensor: ThingId, on: i32, off: i32 },
    /// Again and again.
    Repeat { on: u32, off: u32 },
    /// Something that this form cannot say, such as a value that is no sensor here. It is
    /// shown and never replaced, and nobody can ask for it.
    Other,
}

/// Wishes of Automation without an answer, for all devices together. More get
/// [`ControlProblem::Busy`]. These are fewer than the lines to devices, so the chat
/// always gets one.
pub const MAX_WISHES: usize = 4;

/// The first byte of what Automation of this version keeps with
/// [`ControlRequest::Keep`]. With another one, it is from another version, and
/// Automation does not write over it.
pub const STATE_FORM: u8 = 6;

/// From this one up to [`STATE_FORM`], this version reads them all.
pub const OLDEST_STATE_FORM: u8 = 1;

/// A number belongs to one wish on one channel and comes back with its answer. A
/// new channel ends all of them: their answers are dropped, and a question to the
/// person is taken back. What a device was told already still happens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlRequest {
    /// What can do harm waits until a person agreed. Device management asks
    /// them itself and believes nobody else about it.
    Switch { id: u32, thing: ThingId, on: bool },
    /// What Automation has to remember, as a whole and in parts of at most
    /// [`crate::MAX_TEXT`] bytes. Only while it is active and after
    /// [`ControlEvent::Complete`]. Begins with one from [`OLDEST_STATE_FORM`] to
    /// [`STATE_FORM`], or it does not count.
    /// Nobody but Automation reads the rest. Each one with `last` gets one
    /// [`ControlEvent::Kept`].
    ///
    /// Usually, the stick gets a new one every ten seconds. With `at_once` on any of its
    /// parts, it does not wait. Only for what a person wrote: after six of them in a
    /// row, they wait like all others.
    Keep {
        data: Vec<u8>,
        last: bool,
        at_once: bool,
    },
    /// The device shall do this by itself from now on, or nothing any more with `None`. Only
    /// for an output that cannot do harm, with a start on the same device, and with the
    /// right to develop. Removing one is possible for every output.
    ///
    /// The answer is [`ControlEvent::Ruled`] or [`ControlEvent::Failed`].
    KeepRule {
        id: u32,
        output: ThingId,
        rule: Option<OutputRule>,
        /// The one of the last [`ControlEvent::Rule`]. If the device has another one by
        /// now, nothing changes, and [`ControlProblem::Changed`] comes after the new one.
        instead_of: Option<OutputRule>,
    },
    /// Somebody switched this output, and since then its rule waits. Now the rule counts
    /// again, at once. What its input started before is over, or a lamp that a person has
    /// just turned off would go on again. The answers are the same as with
    /// [`ControlRequest::KeepRule`].
    Resume { id: u32, output: ThingId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlEvent {
    /// Sent first and with every change, but not before the list was read from the
    /// stick: whether this EvolOS uses the devices. A passive manager only keeps
    /// a copy, so it knows no states.
    Active(bool),
    /// Sent for each thing at the beginning, and after every change.
    Thing(DeviceThing),
    /// It does not exist any more. A device that is only away keeps its things.
    Gone(ThingId),
    /// All things were sent once on this channel. What was not among them does not
    /// exist any more. This does not count for sensors: after a start, nobody knows
    /// those of a device before its next visit. See [`ControlEvent::Bus`] for them.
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
    /// The last [`ControlRequest::Keep`], from this EvolOS or from another one.
    /// Comes right after `Active(true)`, and is empty if there is none. It does not come
    /// if nobody knows whether there is one, because the stick could not be read. An older
    /// EvolOS sends no empty one there either. Comes once more, also an empty one, if
    /// device management learns later what there is. Then what Automation noted since
    /// `Complete` is newer.
    State {
        data: Vec<u8>,
        last: bool,
    },
    /// Another EvolOS has the devices and cannot be reached. After that,
    /// everything comes once more, as on a new channel.
    Away,
    /// Those that are known come before `Complete`. After that, it comes with every
    /// change and each time it was measured, also if the number is the same. Only the
    /// newest one waits for an Automation that is slow.
    Sensor(DeviceSensor),
    /// The device was removed, or a person accepted a description without the bus.
    /// A part that is only gone keeps its sensors, without a value. If the device had
    /// more names than there is room for, one that a person accepted anew can also lose
    /// those that it does not measure any more.
    SensorGone(ThingId),
    /// Whether the device with this [`ThingId::owner`] has a bus that a person accepted.
    /// Each one that has comes before `Complete`, and then each change. Without one, the
    /// device has no sensors, also none that Automation knows from an earlier channel.
    Bus {
        owner: [u8; 16],
        is_accepted: bool,
    },
    /// What became of a [`ControlRequest::Keep`] with `last`. Each of them gets exactly
    /// one, in their order, also after `Away` and `Active(false)`. So whoever counts them
    /// knows which one is meant. Only a new channel ends them all. Do not count anew after
    /// `Away`: a state can cross it on its way, and nobody could say which side of it an
    /// answer belongs to.
    ///
    /// `Ok`: the stick where the devices are managed has it, or one that Automation sent
    /// after it. It can take long if the storage says nothing, so do not make a person
    /// wait for it without a limit.
    Kept(Result<(), NotKept>),
    /// A device that a person paired, also without any function. Each one comes before
    /// `Complete`, and then after every change of its name or its tags. An older EvolOS
    /// sends none.
    Device(NetDevice),
    /// The device was removed.
    DeviceGone([u8; 16]),
    /// What the device says that it does with this output by itself. `None` means that it
    /// said that there is nothing. As long as none of these came, nobody knows it, also
    /// after [`ControlEvent::Complete`]. After a start, each output gets one before the
    /// first [`ControlEvent::Thing`] that says that its device is reached, unless a person
    /// does not let EvolOS see what the device does.
    ///
    /// It comes again with each change, and after each [`ControlEvent::Ruled`] and
    /// [`ControlProblem::Unconfirmed`] for this output as soon as the device was asked, also
    /// if nothing changed. So the last one always counts. Each time, the
    /// [`ControlEvent::Thing`] that was read together with it follows, also if that is as
    /// before.
    Rule {
        output: ThingId,
        rule: Option<OutputRule>,
        /// Somebody else has switched the output, such as a person or a neighbor. The rule
        /// does nothing until [`ControlRequest::Resume`].
        waits: bool,
    },
    /// The device keeps the rule, or it counts again.
    Ruled {
        id: u32,
    },
}

/// Why nobody can say that the stick has a state. It can still get there later. The same
/// one again is no work for the stick, and gets a yes as soon as it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotKept {
    /// The stick where the devices are managed takes nothing, or there is none.
    Stick,
    /// The EvolOS with the devices is not reached, or something moved in between.
    Unreachable,
    /// Automation runs on another EvolOS.
    Passive,
    /// The EvolOS with the devices has to be updated, because it cannot say it.
    TooOld,
    /// It is too long, or does not begin like one of this version. Or the one that is
    /// there does not, and nothing but [`crate::DevicesRequest::StartAutomationOver`]
    /// replaces that.
    Unfit,
    /// Too much at once.
    Busy,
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
    /// The device has another rule than Automation believed.
    Changed,
    /// The device or the EvolOS that reaches it is too old for that.
    TooOld,
    /// The device has no room for one more rule.
    Full,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notes of Automation are saved under these names, so they can never change. The
    /// value was calculated without this code.
    #[test]
    fn a_device_keeps_its_name_for_automation() {
        let name = [
            0xA9, 0x03, 0xC2, 0x93, 0xC6, 0x6A, 0xA8, 0xA5, 0xE6, 0x7A, 0x32, 0x4E, 0xDA, 0x9F,
            0x6C, 0x77,
        ];
        assert_eq!(owner(&PublicKey([3; 32])), name);
    }
}
