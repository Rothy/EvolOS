//! What two managers say to each other so that a person can change devices at each of
//! them: docs/adr/0051-units.md. It arrives as an [`evolos_unit::Act::Message`] with
//! [`evolos_unit::PartName::Desk`], so it was encrypted and only a member of the unit can
//! have sent it.
//!
//! The side of the manager that keeps the list is [`Desk`], the other one is
//! [`crate::front::Front`].
#![allow(
    dead_code,
    unused_variables,
    reason = "both sides come next, and until then nobody says anything"
)]

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Function, PublicKey};
use evolos_protocol::{DeviceProblem, DeviceSetup, DevicesEvent, DevicesRequest};
use serde::{Deserialize, Serialize};

use crate::{devices::Devices, front::PairedHere};

#[cfg(test)]
mod bytes_tests;

/// Of the bytes of everything below, and of all variants that travel. Two computers with
/// different numbers do not try to understand each other. A test holds the bytes and says
/// when this has to go up.
pub const FORM: u16 = 1;
/// These bytes, as `bytes_tests` writes them.
#[cfg(test)]
const HASH: u64 = 0xe7c5_4370_fc1c_dd7c;
/// More events are not on their way at once, so a slow network piles up nothing.
pub const ON_WAY: u8 = 16;
/// Requests without a [`FromDesk::Took`].
pub const MOST_ASKED: usize = 8;
/// Requests of one manager that the other one took and that still wait for their answer.
pub const MOST_OPEN: usize = 16;

/// From a manager to the one that keeps the list.
///
/// `stream` counts up with each [`ToDesk::Open`]. What belongs to another one is not looked
/// at. `number` counts up with each request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToDesk {
    /// A new chat there wants everything from the start. Only after a [`FromDesk::Here`]
    /// with the same [`FORM`]. This variant keeps its form for ever.
    Open { stream: u32 },
    /// Exactly what the chat there asked, with its own `id`. Only [`Way::Desk`].
    ///
    /// `seen`: how many events of this line the chat had taken when the person asked. So the
    /// other side knows whether they saw the newest change of somebody else.
    Ask {
        stream: u32,
        number: u32,
        seen: u32,
        request: DevicesRequest,
    },
    /// So many more events of this line are done with: the chat took them, or they belonged
    /// to a stream that is over. Counts for the line and not for a stream.
    Heard { count: u8 },
    /// A person has the device with this key at the cable there and gives it a Wi-Fi. That
    /// goes before a move. Said at the beginning and at the end, without an answer.
    AtCable { stream: u32, device: PublicKey },
    /// This device was paired there and belongs to the unit already. The answer is
    /// [`DevicesEvent::Paired`] or [`DevicesEvent::NotPaired`] with this `id`. No
    /// [`FromDesk::Took`]. It is said again until the answer is there, and saying it twice
    /// is the same as saying it once.
    Paired {
        stream: u32,
        id: u32,
        device: PublicKey,
        name: String,
        /// A person typed the name. Otherwise a device that is in the list keeps its own.
        /// Only the first time: a repetition must not take back a newer name.
        is_typed: bool,
        /// At most two, the best one first.
        at: Vec<SocketAddr>,
        /// What the person has seen and accepted, see [`crate::Agreed::functions`].
        functions: Vec<Function>,
    },
}

/// From the manager that keeps the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromDesk {
    /// Once on each line, before anything else of the desk, as soon as the other side said
    /// that it has the newest list. Earlier, its list may still name another manager, and it
    /// would not listen. This variant keeps its form for ever, and what stands behind `form`
    /// is not looked at.
    Here { form: u16 },
    /// Something for the chat there, only [`Carry`] other than `Local`. At most [`ON_WAY`]
    /// of them on one line without a [`ToDesk::Heard`].
    Event {
        stream: u32,
        /// On the clock of the sender, only to know how long ago something was.
        sent: Duration,
        event: Box<DevicesEvent>,
    },
    /// The first word to each `number`. It leaves in the same step in which the request
    /// arrives, before any event that follows from it, and does not count as one.
    Took {
        stream: u32,
        number: u32,
        result: Taken,
    },
    /// Everything that is there was named. What the other side has beyond that is gone.
    Complete { stream: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Taken {
    /// It is done or has begun. With an `id`, an answer follows.
    Yes,
    /// Nothing happened, and no other answer follows. While the list changes hands, this is
    /// [`DeviceProblem::NotReached`].
    No(DeviceProblem),
}

impl ToDesk {
    /// `None` if it cannot be read.
    pub fn read(data: &[u8]) -> Option<ToDesk> {
        let (message, more) = postcard::take_from_bytes(data).ok()?;
        // A newer EvolOS may say more there.
        let is_open = matches!(message, ToDesk::Open { .. });
        (more.is_empty() || is_open).then_some(message)
    }
}

impl FromDesk {
    /// `None` if it cannot be read.
    pub fn read(data: &[u8]) -> Option<FromDesk> {
        let (message, more) = postcard::take_from_bytes(data).ok()?;
        // A newer EvolOS may say more there.
        let is_here = matches!(message, FromDesk::Here { .. });
        (more.is_empty() || is_here).then_some(message)
    }
}

/// Where a request of a person at a manager is done that does not keep the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// At the manager that keeps the list, through the desk.
    Desk,
    /// Where the person sits. From another computer, it does nothing.
    Here,
    /// The cable is here, the list is there. See [`ToDesk::Paired`].
    Cable,
    /// Only for a person at the manager that keeps the list. Elsewhere, the answer is
    /// [`DeviceProblem::Passive`].
    There,
}

/// Both sides ask this: the one that sends and the one that gets it. Without `_`, so a new
/// request does not compile without a decision.
pub fn way(request: &DevicesRequest) -> Way {
    match request {
        DevicesRequest::Read { .. }
        | DevicesRequest::Switch { .. }
        | DevicesRequest::Describe { .. }
        | DevicesRequest::Tag { .. }
        | DevicesRequest::Folders(_)
        | DevicesRequest::Allow { .. }
        | DevicesRequest::Rename { .. }
        | DevicesRequest::Say { .. }
        | DevicesRequest::Accept { .. }
        | DevicesRequest::Remove { .. }
        | DevicesRequest::Watch(_)
        | DevicesRequest::Setup {
            setup: DeviceSetup::Rename(_),
            ..
        }
        | DevicesRequest::RenameUnit(_)
        | DevicesRequest::RemoveManager(_)
        | DevicesRequest::Updates { .. }
        | DevicesRequest::Update { .. }
        | DevicesRequest::Introduce { .. }
        | DevicesRequest::EndIntroduction { .. }
        | DevicesRequest::SetWifi { .. }
        | DevicesRequest::StopMoving => Way::Desk,
        // From another computer, nobody can let somebody join yet.
        DevicesRequest::AllowJoin(_) | DevicesRequest::SameDigits | DevicesRequest::StopJoining => {
            Way::Here
        }
        DevicesRequest::Pair { .. } | DevicesRequest::Rejoin { .. } => Way::Cable,
        // They need a password, and no message between two computers has one.
        DevicesRequest::Setup {
            setup: DeviceSetup::Join(_),
            ..
        }
        | DevicesRequest::Move { .. }
        // See docs/adr/0056-automation-beside-devices.md
        | DevicesRequest::RunAutomation(_) => Way::There,
        DevicesRequest::Look { .. }
        | DevicesRequest::StopPairing
        | DevicesRequest::Probe { .. }
        | DevicesRequest::StopProbe
        | DevicesRequest::Install { .. }
        | DevicesRequest::StartUnit(_)
        | DevicesRequest::EndUnit
        | DevicesRequest::FindUnits
        | DevicesRequest::JoinUnit(_)
        | DevicesRequest::LeaveUnit
        | DevicesRequest::ChangeActive(_)
        | DevicesRequest::TakeOver
        | DevicesRequest::Answer { .. }
        | DevicesRequest::StartAutomationOver
        | DevicesRequest::AllowRemote(_)
        | DevicesRequest::MyState(_)
        | DevicesRequest::WatchPc(_)
        | DevicesRequest::OrderPc { .. }
        | DevicesRequest::AnswerRemote { .. }
        | DevicesRequest::OpenRemote { .. }
        | DevicesRequest::CloseRemote(_)
        | DevicesRequest::ReadVisits
        | DevicesRequest::CloseFromAfar => Way::Here,
    }
}

/// How an event of the manager that keeps the list gets to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// A state. The event itself only says that something is old. When there is room, the
    /// newest state is read and sent.
    State,
    /// The same, only for whoever has the page of this device open.
    Page,
    /// Only to the manager that asked, with its own `id`.
    Answer,
    /// Only to the manager that it is about.
    One,
    /// Stays on its computer. If it arrives, it is dropped.
    Local,
}

/// Both sides ask this as well.
pub fn carry(event: &DevicesEvent) -> Carry {
    match event {
        DevicesEvent::Folders(_)
        | DevicesEvent::Device(_)
        | DevicesEvent::Function { .. }
        | DevicesEvent::Changed { .. }
        | DevicesEvent::Removed(_)
        | DevicesEvent::Introduced(_)
        | DevicesEvent::IntroductionEnded(_)
        | DevicesEvent::WifiRules { .. }
        | DevicesEvent::DeviceWifi(_)
        | DevicesEvent::Moving(_) => Carry::State,
        DevicesEvent::Details { .. }
        | DevicesEvent::Part { .. }
        | DevicesEvent::Picture { .. } => Carry::Page,
        DevicesEvent::State { .. }
        | DevicesEvent::Described { .. }
        | DevicesEvent::Failed { .. }
        | DevicesEvent::Done { .. }
        | DevicesEvent::NotIntroduced { .. }
        | DevicesEvent::Paired { .. }
        | DevicesEvent::NotPaired { .. } => Carry::Answer,
        DevicesEvent::KeepsWifi(_) => Carry::One,
        // They belong to `Way::Here` as well.
        DevicesEvent::Joining(_)
        // The ports of this computer.
        | DevicesEvent::Plugged(_)
        | DevicesEvent::Unplugged(_)
        | DevicesEvent::Met(_)
        | DevicesEvent::Pairing { .. }
        | DevicesEvent::Probed { .. }
        | DevicesEvent::Installing { .. }
        // Made for the computer that shows them.
        | DevicesEvent::Unit(_)
        | DevicesEvent::UnitFound { .. }
        | DevicesEvent::UnitsSearched
        | DevicesEvent::Changing(_)
        | DevicesEvent::Overruled { .. }
        // Automation has its own way.
        | DevicesEvent::Question(_)
        // From another computer, they would act on the wrong one.
        | DevicesEvent::Update(_)
        | DevicesEvent::Restart { .. }
        | DevicesEvent::AskState
        | DevicesEvent::RemoteQuestion(_)
        | DevicesEvent::Remote { .. }
        | DevicesEvent::Pc { .. }
        | DevicesEvent::Ordered { .. }
        | DevicesEvent::Session(_)
        | DevicesEvent::Away { .. }
        | DevicesEvent::Visits { .. }
        // Each computer makes its own.
        | DevicesEvent::Desk(_)
        | DevicesEvent::NotTaken { .. } => Carry::Local,
    }
}

/// The number that comes back with the answers. Those of the chat and those that stand for
/// another computer are different, see [`evolos_protocol::FROM_ANOTHER_PC`].
pub fn id_of_request(request: &mut DevicesRequest) -> Option<&mut u32> {
    match request {
        DevicesRequest::Read { id, .. }
        | DevicesRequest::Switch { id, .. }
        | DevicesRequest::Describe { id, .. }
        | DevicesRequest::Setup { id, .. }
        | DevicesRequest::Pair { id, .. }
        | DevicesRequest::Update { id, .. }
        | DevicesRequest::Introduce { id, .. }
        | DevicesRequest::EndIntroduction { id, .. }
        | DevicesRequest::Probe { id, .. }
        | DevicesRequest::Install { id, .. }
        | DevicesRequest::OpenRemote { id, .. }
        | DevicesRequest::Rejoin { id, .. }
        | DevicesRequest::SetWifi { id, .. }
        | DevicesRequest::Move { id, .. } => Some(id),
        DevicesRequest::Tag { .. }
        | DevicesRequest::Folders(_)
        | DevicesRequest::Allow { .. }
        | DevicesRequest::Rename { .. }
        | DevicesRequest::Say { .. }
        | DevicesRequest::Accept { .. }
        | DevicesRequest::Remove { .. }
        | DevicesRequest::Look { .. }
        | DevicesRequest::Watch(_)
        | DevicesRequest::StopPairing
        | DevicesRequest::StartUnit(_)
        | DevicesRequest::RenameUnit(_)
        | DevicesRequest::EndUnit
        | DevicesRequest::FindUnits
        | DevicesRequest::JoinUnit(_)
        | DevicesRequest::AllowJoin(_)
        | DevicesRequest::SameDigits
        | DevicesRequest::StopJoining
        | DevicesRequest::RemoveManager(_)
        | DevicesRequest::LeaveUnit
        | DevicesRequest::ChangeActive(_)
        | DevicesRequest::TakeOver
        | DevicesRequest::Updates { .. }
        // Their numbers come from the service.
        | DevicesRequest::Answer { .. }
        | DevicesRequest::AnswerRemote { .. }
        | DevicesRequest::StopProbe
        | DevicesRequest::RunAutomation(_)
        | DevicesRequest::StartAutomationOver
        | DevicesRequest::AllowRemote(_)
        | DevicesRequest::MyState(_)
        | DevicesRequest::WatchPc(_)
        | DevicesRequest::OrderPc { .. }
        | DevicesRequest::CloseRemote(_)
        | DevicesRequest::ReadVisits
        | DevicesRequest::CloseFromAfar
        | DevicesRequest::StopMoving => None,
    }
}

/// The same for an answer. `None` for everything that is not [`Carry::Answer`].
pub fn id_of_answer(event: &mut DevicesEvent) -> Option<&mut u32> {
    match event {
        DevicesEvent::State { id, .. }
        | DevicesEvent::Described { id, .. }
        | DevicesEvent::Failed { id, .. }
        | DevicesEvent::Done { id }
        | DevicesEvent::NotIntroduced { id, .. }
        | DevicesEvent::Paired { id, .. }
        | DevicesEvent::NotPaired { id, .. } => Some(id),
        DevicesEvent::Folders(_)
        | DevicesEvent::Device(_)
        | DevicesEvent::Function { .. }
        | DevicesEvent::Changed { .. }
        | DevicesEvent::Removed(_)
        | DevicesEvent::KeepsWifi(_)
        | DevicesEvent::Plugged(_)
        | DevicesEvent::Unplugged(_)
        | DevicesEvent::Details { .. }
        | DevicesEvent::Part { .. }
        | DevicesEvent::Picture { .. }
        | DevicesEvent::Unit(_)
        | DevicesEvent::UnitFound { .. }
        | DevicesEvent::UnitsSearched
        | DevicesEvent::Joining(_)
        | DevicesEvent::Changing(_)
        | DevicesEvent::Overruled { .. }
        | DevicesEvent::Introduced(_)
        | DevicesEvent::IntroductionEnded(_)
        | DevicesEvent::Question(_)
        | DevicesEvent::Remote { .. }
        | DevicesEvent::Pc { .. }
        | DevicesEvent::RemoteQuestion(_)
        | DevicesEvent::Update(_)
        | DevicesEvent::Restart { .. }
        | DevicesEvent::Ordered { .. }
        | DevicesEvent::AskState
        | DevicesEvent::Session(_)
        | DevicesEvent::Visits { .. }
        | DevicesEvent::Met(_)
        | DevicesEvent::WifiRules { .. }
        | DevicesEvent::DeviceWifi(_)
        | DevicesEvent::Moving(_)
        | DevicesEvent::Desk(_)
        | DevicesEvent::NotTaken { .. }
        // Their requests stay here.
        | DevicesEvent::Pairing { .. }
        | DevicesEvent::Probed { .. }
        | DevicesEvent::Installing { .. }
        | DevicesEvent::Away { .. } => None,
    }
}

/// What the chat hears if a request with [`Way::Desk`] was not done, or nobody knows it.
/// `None` for the page that is open: the view says it again by itself.
pub fn refused(request: &DevicesRequest, problem: DeviceProblem) -> Option<DevicesEvent> {
    let device = match request {
        DevicesRequest::Watch(_) => return None,
        DevicesRequest::Introduce { id, .. } => {
            return Some(DevicesEvent::NotIntroduced {
                id: *id,
                device: None,
                problem,
            });
        }
        DevicesRequest::Tag { device, .. }
        | DevicesRequest::Allow { device, .. }
        | DevicesRequest::Rename { device, .. }
        | DevicesRequest::Say { device, .. }
        | DevicesRequest::Accept { device, .. }
        | DevicesRequest::Remove { device }
        | DevicesRequest::Updates { device, .. } => Some(*device),
        _ => None,
    };
    Some(match id_of_request(&mut request.clone()) {
        Some(id) => DevicesEvent::Failed { id: *id, problem },
        None => DevicesEvent::NotTaken { device, problem },
    })
}

/// What has to happen because of a manager, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Say(PublicKey, FromDesk),
    /// As if the chat here had asked, with a number from
    /// [`evolos_protocol::FROM_ANOTHER_PC`] on.
    Ask(DevicesRequest),
    /// This manager has the page of this device open, or none.
    Watch(PublicKey, Option<PublicKey>),
    /// See [`ToDesk::AtCable`].
    AtCable(PublicKey),
    /// This manager paired it.
    Add(PublicKey, PairedHere),
    /// For the log. It names nobody.
    Note(&'static str),
}

/// The side of the manager that keeps the list: who else shows it, and what they do not
/// know yet.
#[derive(Default)]
pub struct Desk {}

impl Desk {
    /// Something is different for the chat here, so for the others as well.
    pub fn heard(&mut self, event: &DevicesEvent) {}

    /// Keeps an answer for another manager. Gives back what is for the chat here.
    pub fn take_answer(&mut self, event: DevicesEvent) -> Option<DevicesEvent> {
        Some(event)
    }

    /// `line`: the number of the line on which it came, see [`evolos_unit::Act::Message`].
    pub fn receive(
        &mut self,
        message: ToDesk,
        from: PublicKey,
        line: u32,
        devices: &Devices,
        now: Duration,
    ) -> Vec<Step> {
        Vec::new()
    }

    /// A message with the same form that cannot be read.
    pub fn unreadable(&mut self, from: PublicKey, line: u32) {}

    /// `ways`: every manager that hears the desk now, with the line to it. Without any, this
    /// computer does not keep the list. Comes after all messages of a step.
    pub fn go_on(
        &mut self,
        ways: &[(PublicKey, u32)],
        devices: &Devices,
        now: Duration,
    ) -> Vec<Step> {
        Vec::new()
    }

    /// When [`Desk::go_on`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        None
    }
}
