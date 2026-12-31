//! What two managers say to each other so that a person can change devices at each of
//! them: docs/adr/0051-units.md. It arrives as an [`evolos_unit::Act::Message`] with
//! [`evolos_unit::PartName::Desk`], so it was encrypted and only a member of the unit can
//! have sent it.
//!
//! The side of the manager that keeps the list is [`Desk`], the other one is
//! [`crate::front::Front`].

mod visit;

use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{Function, Kind, MAX_FUNCTIONS, PublicKey};
use evolos_protocol::{
    DeviceProblem, DeviceSetup, DevicesEvent, DevicesRequest, FROM_ANOTHER_PC, PairingProblem,
};
use evolos_secure::is_usable;
use serde::{Deserialize, Serialize};

use crate::{
    devices::{Devices, forget},
    front::PairedHere,
};
use visit::{Old, Thing, Visit};

#[cfg(test)]
mod bytes_tests;
#[cfg(test)]
mod visit_tests;

/// Of the bytes of everything below, and of all variants that travel. Two computers with
/// different numbers do not try to understand each other. A test holds the bytes and says
/// when this has to go up.
pub const FORM: u16 = 1;
/// These bytes, as `bytes_tests` writes them.
#[cfg(test)]
const HASH: u64 = 0xe0da_750f_27a3_1598;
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

/// How many devices that left are kept, in case one of them keeps the Wi-Fi.
const MOST_REMOVED: usize = 16;
/// See [`ToDesk::Paired::at`].
const MOST_PLACES: usize = 2;

/// Takes the place of a number of a chat that is gone. The next one counts from the
/// beginning, so it must not hear the answer. No manager has this one either.
pub const NOBODY: u32 = FROM_ANOTHER_PC;

/// Whether this number can only belong to a request of another manager.
pub fn is_of_another(number: u32) -> bool {
    number & !(FROM_ANOTHER_PC - 1) == FROM_ANOTHER_PC
}

/// What this request edits. Whoever did not see that must not replace it.
fn edits(request: &DevicesRequest) -> Option<Thing> {
    match request {
        DevicesRequest::Folders(_) => Some(Thing::Folders),
        DevicesRequest::Tag { device, .. }
        | DevicesRequest::Allow { device, .. }
        | DevicesRequest::Describe { device, .. }
        | DevicesRequest::Say { device, .. }
        | DevicesRequest::Accept { device, .. }
        | DevicesRequest::Rename { device, .. } => Some(Thing::Device(device.0)),
        _ => None,
    }
}

/// What the person has to have seen as it is now.
fn relies_on(request: &DevicesRequest) -> Vec<Thing> {
    match request {
        // One says itself what was seen, and the other one replaces nothing else.
        DevicesRequest::Accept { .. } | DevicesRequest::Rename { .. } => Vec::new(),
        DevicesRequest::Switch { device, .. } => Vec::from([Thing::Device(device.0)]),
        DevicesRequest::Introduce { introduction, .. } => {
            let both = [introduction.asks, introduction.acts];
            both.map(|device| Thing::Device(device.0)).into()
        }
        _ => edits(request).into_iter().collect(),
    }
}

/// Takes the yes of a person out of the request if they said it to something else.
fn check_seen(
    request: &mut DevicesRequest,
    has_seen: impl Fn(Thing) -> bool,
    devices: &Devices,
) -> Option<DeviceProblem> {
    if relies_on(request).into_iter().all(has_seen) {
        return None;
    }
    match request {
        DevicesRequest::Switch {
            device,
            function,
            agreed,
            ..
        } if !devices.needs_consent(*device, function) => {
            *agreed = false;
            None
        }
        _ => Some(DeviceProblem::ChangedMeanwhile),
    }
}

/// What the answer is about.
fn about(request: &DevicesRequest) -> Option<Old> {
    match request {
        DevicesRequest::Read { device, .. }
        | DevicesRequest::Switch { device, .. }
        | DevicesRequest::Describe { device, .. }
        | DevicesRequest::Setup { device, .. }
        | DevicesRequest::Update { device, .. } => Some(Old::Device(*device)),
        DevicesRequest::Introduce { introduction, .. }
        | DevicesRequest::EndIntroduction { introduction, .. } => {
            Some(Old::Introduction(introduction.clone()))
        }
        _ => None,
    }
}

/// A device that has to take what somebody wrote. Its list changes only with the answer.
struct Describing {
    number: u32,
    device: PublicKey,
    /// `None`: the chat here.
    who: Option<PublicKey>,
}

/// The side of the manager that keeps the list: who else shows it, and what they do not
/// know yet.
#[derive(Default)]
pub struct Desk {
    visits: Vec<Visit>,
    /// How many requests of others got a number.
    count: u32,
    describing: Vec<Describing>,
    /// The names of the last devices that left the list, and which manager removed them.
    removed: VecDeque<(String, Option<PublicKey>)>,
}

impl Desk {
    /// Something is different for the chat here, so for the others as well.
    pub fn heard(&mut self, event: &DevicesEvent) {
        for visit in &mut self.visits {
            visit.heard(event);
        }
    }

    /// Keeps an answer for another manager. Gives back what is for the chat here.
    pub fn take_answer(&mut self, mut event: DevicesEvent) -> Option<DevicesEvent> {
        if let DevicesEvent::KeepsWifi(name) = event {
            return self.keeps_wifi(name).map(DevicesEvent::KeepsWifi);
        }
        let Some(number) = id_of_answer(&mut event).copied() else {
            return Some(event);
        };
        let mut describing = self.describing.iter();
        if let Some(at) = describing.position(|one| one.number == number) {
            let one = self.describing.remove(at);
            self.edited(one.who, Thing::Device(one.device.0));
        }
        if !is_of_another(number) {
            return Some(event);
        }
        // Whoever asked can be gone.
        for open in self.visits.iter_mut().filter_map(|one| one.open.as_mut()) {
            open.answer(number, &event);
        }
        None
    }

    /// The chat here is gone. See [`NOBODY`].
    pub fn chat_lost(&mut self) {
        for one in self.describing.iter_mut().filter(|one| one.who.is_none()) {
            one.number = NOBODY;
        }
    }

    /// Gives the name back if it is for the chat here.
    fn keeps_wifi(&mut self, name: String) -> Option<String> {
        let at = self.removed.iter().position(|(one, _)| *one == name);
        let who = at.and_then(|at| self.removed.remove(at)?.1);
        let mut visits = self.visits.iter_mut();
        let visit = visits.find(|visit| Some(visit.who) == who);
        match visit.and_then(|visit| visit.open.as_mut()) {
            Some(open) => open.keeps_wifi(name),
            None => return Some(name),
        }
        None
    }

    /// The chat here asks for this, or another manager, and it will be done now.
    pub fn asked(&mut self, who: Option<PublicKey>, request: &DevicesRequest, devices: &Devices) {
        if let Some(thing) = edits(request) {
            self.edited(who, thing);
        }
        match request {
            DevicesRequest::Describe { id, device, .. } => self.describing.push(Describing {
                number: *id,
                device: *device,
                who,
            }),
            DevicesRequest::Remove { device } => {
                self.removed.truncate(MOST_REMOVED - 1);
                if let Some(name) = devices.name(*device) {
                    self.removed.push_front((name.into(), who));
                }
            }
            _ => {}
        }
    }

    /// Everybody gets it once more, also if nothing changed: whoever edited it waits for it.
    fn edited(&mut self, who: Option<PublicKey>, thing: Thing) {
        for visit in &mut self.visits {
            if Some(visit.who) != who {
                visit.edited(thing);
            }
            if let Some(open) = &mut visit.open {
                open.mark(thing);
            }
        }
    }

    /// `line`: the number of the line on which it came, see [`evolos_unit::Act::Message`].
    pub fn receive(
        &mut self,
        message: ToDesk,
        from: PublicKey,
        line: u32,
        devices: &Devices,
    ) -> Vec<Step> {
        let mut visits = self.visits.iter_mut();
        let Some(visit) = visits.find(|one| (one.who, one.line) == (from, line)) else {
            return Vec::new();
        };
        match message {
            ToDesk::Open { stream } => {
                let is_first = visit.open.is_none();
                visit.begin(stream, devices);
                let note = is_first.then_some(Step::Note("another computer shows the devices"));
                // The page that was open belongs to the last chat.
                let steps = [Step::Watch(from, None)].into_iter().chain(note);
                steps.collect()
            }
            ToDesk::Heard { count } => {
                visit.heard_events(count);
                Vec::new()
            }
            ToDesk::AtCable { stream, device } => {
                let open = visit.open_as(stream);
                open.map(|_| Step::AtCable(device)).into_iter().collect()
            }
            ToDesk::Ask {
                stream,
                number,
                seen,
                request,
            } => {
                if visit.open_as(stream).is_none() {
                    forget(request);
                    return Vec::new();
                }
                let (result, step) = match self.take(from, seen, request, devices) {
                    Ok(step) => (Taken::Yes, Some(step)),
                    Err(problem) => (Taken::No(problem), None),
                };
                let took = FromDesk::Took {
                    stream,
                    number,
                    result,
                };
                let steps = [Step::Say(from, took)].into_iter().chain(step);
                steps.collect()
            }
            ToDesk::Paired {
                stream,
                id,
                device,
                name,
                is_typed,
                mut at,
                mut functions,
            } => {
                // It is said again until there is an answer.
                let open = visit.open_as(stream).filter(|open| !open.is_full());
                let Some(open) = open.filter(|_| !devices.is_fixed()) else {
                    return Vec::new();
                };
                let unit = devices.unit();
                let is_member = unit.is_some_and(|unit| unit.members.knows(device));
                if is_member || !is_usable(&device.0) {
                    let problem = PairingProblem::Nonsense;
                    open.add_answer(None, DevicesEvent::NotPaired { id, problem });
                    return Vec::new();
                }
                at.truncate(MOST_PLACES);
                // The same rule as at the cable here: a person has to look at an output.
                let steers = |one: &Function| matches!(one.kind, Kind::Output { .. });
                if functions.len() > MAX_FUNCTIONS || functions.iter().any(steers) {
                    functions.clear();
                }
                let new = PairedHere {
                    id: Some(id),
                    device,
                    name,
                    is_typed,
                    at,
                    functions,
                };
                Vec::from([Step::Add(from, new)])
            }
        }
    }

    /// Says what has to be done for the request of this manager, or why nothing is.
    fn take(
        &mut self,
        who: PublicKey,
        seen: u32,
        mut request: DevicesRequest,
        devices: &Devices,
    ) -> Result<Step, DeviceProblem> {
        if let Some(problem) = self.problem(who, seen, &mut request, devices) {
            forget(request);
            return Err(problem);
        }
        let about = about(&request);
        let mut visits = self.visits.iter_mut();
        let visit = visits.find(|visit| visit.who == who);
        if let Some(open) = visit.and_then(|visit| visit.open.as_mut()) {
            if let DevicesRequest::Watch(device) = request {
                open.watch(device.filter(|device| devices.knows(*device)));
                return Ok(Step::Watch(who, device));
            }
            if let Some(id) = id_of_request(&mut request) {
                self.count = (self.count + 1) % FROM_ANOTHER_PC;
                let number = FROM_ANOTHER_PC | self.count;
                open.ask(number, core::mem::replace(id, number), about);
            }
        }
        self.asked(Some(who), &request, devices);
        Ok(Step::Ask(request))
    }

    /// Why this is not done. See [`check_seen`].
    fn problem(
        &self,
        who: PublicKey,
        seen: u32,
        request: &mut DevicesRequest,
        devices: &Devices,
    ) -> Option<DeviceProblem> {
        if way(request) != Way::Desk {
            return Some(DeviceProblem::Passive);
        }
        // It changes nothing, and nobody asks again if the list stays here after all.
        if devices.is_fixed() && !matches!(request, DevicesRequest::Watch(_)) {
            return Some(DeviceProblem::NotReached);
        }
        let mut visits = self.visits.iter();
        let visit = visits.find(|visit| visit.who == who)?;
        let is_full = visit.open.as_ref().is_some_and(|open| open.is_full());
        if is_full && id_of_request(request).is_some() {
            return Some(DeviceProblem::Busy);
        }
        if let DevicesRequest::RemoveManager(key) = request
            && (*key == who || Some(*key) == devices.me())
        {
            return Some(DeviceProblem::Passive);
        }
        let has_seen = |thing| visit.has_seen(thing, seen) && !self.is_described(Some(who), thing);
        check_seen(request, has_seen, devices).or_else(|| devices.objection(request))
    }

    /// The same for the chat here. It sees every change at once, but not what a device
    /// still has to take.
    pub fn own_problem(
        &self,
        request: &mut DevicesRequest,
        devices: &Devices,
    ) -> Option<DeviceProblem> {
        let has_seen = |thing| !self.is_described(None, thing);
        check_seen(request, has_seen, devices).or_else(|| devices.objection(request))
    }

    /// Whether somebody else than `who` wrote something for this device that it still has
    /// to take.
    fn is_described(&self, who: Option<PublicKey>, thing: Thing) -> bool {
        let mut others = self.describing.iter().filter(|one| one.who != who);
        others.any(|one| Thing::Device(one.device.0) == thing)
    }

    /// What became of the device that this manager paired. It gets the device first.
    pub fn added(&mut self, who: PublicKey, device: PublicKey, answer: DevicesEvent) {
        let mut visits = self.visits.iter_mut();
        let visit = visits.find(|visit| visit.who == who);
        if let Some(open) = visit.and_then(|visit| visit.open.as_mut()) {
            open.add_answer(Some(Old::Device(device)), answer);
        }
    }

    /// A message with the same form that cannot be read.
    pub fn unreadable(&mut self, from: PublicKey, line: u32) {
        let mut visits = self.visits.iter_mut();
        if let Some(visit) = visits.find(|one| (one.who, one.line) == (from, line)) {
            visit.has_ended |= visit.open.take().is_some();
        }
    }

    /// `ways`: every manager that hears the desk now, with the line to it. Without any, this
    /// computer does not keep the list. Comes after all messages of a step.
    pub fn go_on(
        &mut self,
        ways: &[(PublicKey, u32)],
        devices: &Devices,
        now: Duration,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        self.visits.retain_mut(|visit| {
            let is_there = ways.contains(&(visit.who, visit.line));
            let is_over = !is_there && visit.open.is_some();
            if core::mem::take(&mut visit.has_ended) || is_over {
                steps.push(Step::Watch(visit.who, None));
                steps.push(Step::Note("another computer shows the devices no more"));
            }
            is_there
        });
        for &(who, line) in ways {
            if self.visits.iter().all(|visit| visit.who != who) {
                self.visits.push(Visit::new(who, line));
                steps.push(Step::Say(who, FromDesk::Here { form: FORM }));
            }
        }
        for visit in &mut self.visits {
            while let Some(message) = visit.next(devices, now) {
                steps.push(Step::Say(visit.who, message));
            }
        }
        steps
    }

    /// How much is kept for all other managers.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        let visits = self.visits.iter().map(Visit::kept);
        visits.sum::<usize>() + self.describing.len() + self.removed.len()
    }

    /// When [`Desk::go_on`] has something to do at the latest.
    pub fn deadline(&self) -> Option<Duration> {
        let mut visits = self.visits.iter();
        let is_due = visits.any(|visit| visit.has_ended || visit.has_news());
        is_due.then_some(Duration::ZERO)
    }
}
