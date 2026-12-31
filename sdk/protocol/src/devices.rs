//! The devices that belong to this EvolOS: microcontrollers with EvolOS Embedded
//! and, later, other computers with EvolOS.
//!
//! No message contains a key that has to stay secret, and none gives the chat
//! a way to a device around the rights. The key of a device tells which one it
//! is, because names and addresses can change.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{net::SocketAddr, time::Duration};
use evolos_device::{
    Access, Caution, Function, NetworkProblem, NetworkStatus, Part, PublicKey, Refusal, Right,
    Rights, Start, Value, Voltage,
};
use serde::{Deserialize, Serialize};

use crate::{
    DeviceWifi, Met, Moving, PairWifi, PcOrder, PcSays, PcState, RemoteAnswer, RemoteAway,
    RemoteChoice, RemoteQuestion, RemoteRefusal, RemoteSession, RemoteSide, Saving, Tag, ThingId,
    UpdateRequest, Visit, What, WifiName, WifiRule,
};

/// Many homes and offices have hundreds.
pub const MAX_DEVICES: usize = 500;
/// Folders inside of each other.
pub const MAX_FOLDERS: usize = 3;
/// The numbers of requests from another computer have this bit and not the highest one.
/// The service gives them, so the chat may use neither. See `services/devices/src/desk.rs`.
pub const FROM_ANOTHER_PC: u32 = 1 << 30;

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
    /// A part of the signed firmware for this kind of chip. `length` is the one of
    /// the whole file, and 0 if there is none.
    Firmware {
        chip: String,
        start: u32,
        length: u32,
        data: Vec<u8>,
    },
    /// The same as `Content`, for what [`DeviceListRequest::SaveAutomation`]
    /// saved. Comes after the list, also if there is nothing. If the stick fails,
    /// only `SavingAutomation` comes.
    Automation {
        data: Vec<u8>,
        last: bool,
    },
    SavingAutomation(Saving),
    /// The answer to [`DeviceListRequest::ConfirmAutomation`] with this number.
    AutomationConfirmed(u32),
    /// The same as `Automation`, for what [`DeviceListRequest::SaveUnit`] saved. Comes
    /// after it.
    Unit {
        data: Vec<u8>,
        last: bool,
    },
    SavingUnit(Saving),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceListRequest {
    Save {
        data: Vec<u8>,
        last: bool,
    },
    /// Wants the file of a chip from this byte on, at most a block of it. One at
    /// a time.
    Firmware {
        chip: String,
        start: u32,
    },
    /// Who runs Automation, and what it has to remember. It has a file of its
    /// own, so an older EvolOS can still read the list.
    SaveAutomation {
        data: Vec<u8>,
        last: bool,
    },
    /// Wants an [`DeviceListEvent::AutomationConfirmed`] once the stick has what
    /// `SaveAutomation` brought last, or something that came after it. It comes late if
    /// the stick fails before, and never if there is nothing to wait for. The next number
    /// takes the place of the last one.
    ConfirmAutomation(u32),
    /// What only this computer keeps about its unit, such as what the managers may
    /// do here. It has a file of its own for the same reason.
    SaveUnit {
        data: Vec<u8>,
        last: bool,
    },
}

/// What EvolOS does with new firmware for a device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Updates {
    /// It neither offers nor sends any.
    Never,
    /// A person starts each update.
    #[default]
    Manual,
    Automatic,
}

/// What there is to say about new firmware for a device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// None is newer than what it has, as far as EvolOS knows.
    #[default]
    Nothing,
    /// With [`Updates::Automatic`], it says what the update waits for.
    Ready {
        version: String,
        waits: Option<UpdateWait>,
    },
    /// Its turn comes after another device.
    Queued {
        version: String,
    },
    Sending {
        version: String,
        percent: u8,
    },
    /// It starts with the new firmware now.
    Starting {
        version: String,
    },
    /// It did not come back in time.
    Away {
        version: String,
    },
    /// The new firmware did not work there, so the device has its old one again.
    WentBack {
        version: String,
    },
    /// It was not installed.
    Failed {
        version: String,
        problem: DeviceProblem,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateWait {
    /// Until a person lets EvolOS change the device.
    Allowed,
    /// Until the device can be reached.
    Reached,
    /// Until nothing is switched on there.
    SwitchedOff,
    /// Until the same firmware has worked on another device for a while.
    Proven,
    /// For a person, because this firmware did not work on another device.
    Person,
    /// Until EvolOS may read what is switched on there, and a person has
    /// accepted the functions.
    Unseen,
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
    /// Finds out what is at this port. Ask the person first, because whatever
    /// is there may start again.
    Look {
        port: u32,
    },
    /// The page of this device is open, so its details follow and stay fresh.
    /// `None` when it closes. A new service has to be told again.
    Watch(Option<PublicKey>),
    /// Changes something on the device itself.
    Setup {
        id: u32,
        device: PublicKey,
        setup: DeviceSetup,
    },
    /// Pairs the device at this port, which EvolOS found to be
    /// [`PluggedState::Embedded`]. A device that is paired already keeps its
    /// place in the list. The answers are [`DevicesEvent::Pairing`] and, at the end,
    /// [`DevicesEvent::Paired`] or [`DevicesEvent::NotPaired`].
    Pair {
        id: u32,
        port: u32,
        /// `None`: EvolOS gives it one that is free, by what it measures.
        name: Option<String>,
        wifi: PairWifi,
        /// The [`Met::number`] that the person saw and agreed to. If it is not the
        /// newest one, nothing happens but [`PairingProblem::Changed`]. Its functions are
        /// accepted with it, but only if none steers and the device reports the same ones
        /// later. Without a number, a person accepts them on the page of the device.
        met: Option<u32>,
    },
    /// Ends the pairing that runs, wherever it is.
    StopPairing,
    /// Makes a unit with this name out of this EvolOS and all its devices, see
    /// docs/adr/0051-units.md. Does nothing if there is one.
    StartUnit(String),
    RenameUnit(String),
    /// Only for the active manager. The devices stay with this EvolOS.
    EndUnit,
    /// Looks for units in the home network.
    FindUnits,
    /// Wants to become a passive manager of a unit that was found. Only an
    /// EvolOS without devices and without a unit can.
    JoinUnit([u8; 16]),
    /// Only for the active manager: lets one other EvolOS try to join, which
    /// gets this name in the unit.
    AllowJoin(String),
    /// Both screens show the same digits. Only a person can know that.
    SameDigits,
    /// Ends joining, on either side.
    StopJoining,
    /// Only for the active manager: this one no longer belongs to the unit.
    RemoveManager(PublicKey),
    /// Only for a passive manager. Its copy of the list goes.
    LeaveUnit,
    /// This manager becomes the active one, and the active one passive. Works on
    /// both of them, while they are connected.
    ChangeActive(PublicKey),
    /// Only for a passive manager: it becomes the active one without asking,
    /// because the active one is gone.
    TakeOver,
    /// What EvolOS does with new firmware for this device.
    Updates {
        device: PublicKey,
        updates: Updates,
    },
    /// Installs the newest firmware. [`DevicesEvent::Done`] means that this is on
    /// its way. [`DeviceInfo::update`] says how far it is.
    Update {
        id: u32,
        device: PublicKey,
    },
    /// Lets a device use an output of another one, also while EvolOS is off, see
    /// docs/adr/0050-devices-talk-directly.md. Only after a person agreed to
    /// exactly this, also to the harm that the output can do.
    /// [`DevicesEvent::Done`] means that both devices have taken it, and
    /// [`DevicesEvent::NotIntroduced`] says why not. The same one again repairs it
    /// while it is [`IntroductionState::Lost`].
    Introduce {
        id: u32,
        introduction: Introduction,
    },
    /// Ends it. [`DevicesEvent::Done`] means that EvolOS wants it to end. A
    /// device that cannot be reached hears of it later, and
    /// [`IntroductionState::Ending`] says so until then. This needs no right on
    /// the devices, because it only takes something away.
    EndIntroduction {
        id: u32,
        /// All of it says which one, because the name can be in use again while
        /// the old one still ends.
        introduction: Introduction,
    },
    /// What a person said to the [`DevicesEvent::Question`] with this number.
    Answer {
        number: u32,
        agreed: bool,
    },
    /// Uses the device at this port as the helper, until
    /// [`DevicesRequest::StopProbe`] or another one. The answers are
    /// [`DevicesEvent::Probed`]. It only measures and listens.
    Probe {
        id: u32,
        port: u32,
        probe: Probe,
    },
    StopProbe,
    /// Puts EvolOS Embedded on the board at this port and replaces what is on
    /// it. A person agreed to that. The answers are
    /// [`DevicesEvent::Installing`]. It cannot be stopped, because a board with
    /// half of it does not work.
    Install {
        id: u32,
        port: u32,
    },
    /// Automation runs on this EvolOS of the unit from now on, and the devices
    /// stay where they are. Only a person may cause it, and only on the active
    /// manager. See docs/adr/0056-automation-beside-devices.md
    RunAutomation(PublicKey),
    /// Throws away what Automation has to remember, because another version wrote it and
    /// this one cannot read it. Ask the person first, and tell them that it may be from a
    /// newer EvolOS. Only a person may cause it. Does something only while there is such
    /// a state, on the EvolOS with the devices, and if Automation runs there too.
    /// Automation then hears of an empty [`crate::ControlEvent::State`].
    StartAutomationOver,
    /// What the managers of the unit may do at this computer from now on, see
    /// docs/adr/0073-operate-another-evolos.md. A person here chose it. Whoever
    /// closes the question chose never. Without a unit, nothing happens. The answer
    /// is [`DevicesEvent::Remote`].
    AllowRemote(RemoteChoice),
    /// How this computer is. From the chat of each computer, right after it is
    /// connected, after each change and after a [`DevicesEvent::AskState`]. The time
    /// since the start is no change: the service counts it on by itself.
    MyState(PcState),
    /// The page of this other computer is open. Asks it now and every ten seconds,
    /// until `None` comes. Each answer is a [`DevicesEvent::Pc`]. A new service has
    /// to be told again.
    WatchPc(Option<PublicKey>),
    /// A person wants this from another computer of the unit. Works on every
    /// manager. The answer is a [`DevicesEvent::Ordered`].
    OrderPc {
        to: PublicKey,
        order: PcOrder,
    },
    /// The answer to the [`DevicesEvent::RemoteQuestion`] or the
    /// [`DevicesEvent::Restart`] with this number. Both count together, so no number
    /// comes twice.
    AnswerRemote {
        number: u32,
        answer: RemoteAnswer,
    },
    /// A person here wants to see the screen of another computer of the unit. Works on
    /// every manager. The answers are [`DevicesEvent::Away`]. Right before it, the chat
    /// opens a [`crate::ViewKind::Remote`], a new one for each of these. If somebody here
    /// still looks at another computer, that ends as [`crate::RemoteEnd::Closed`].
    /// Whoever sees this screen goes on.
    OpenRemote {
        /// Another one each time. It comes back with the answers.
        id: u32,
        to: PublicKey,
        what: What,
        /// The keyboard layout here, at most [`crate::MAX_LAYOUT`] bytes.
        layout: String,
        /// Take over from whoever is there, after a [`RemoteRefusal::Busy`] or
        /// [`RemoteRefusal::Elsewhere`]. The own last session never needs it.
        instead: bool,
    },
    /// Ends the session on this side, as [`crate::RemoteEnd::Closed`] for
    /// [`RemoteSide::Looker`], also while the other computer is still asked, and as
    /// [`crate::RemoteEnd::StoppedThere`] for [`RemoteSide::Shown`]. The one that looks
    /// closes its view after [`RemoteAway::Ended`], which comes within a second, so that
    /// the other side hears a goodbye. Without a session, nothing happens.
    CloseRemote(RemoteSide),
    /// Who was at this computer. The answers are [`DevicesEvent::Visits`].
    ReadVisits,
    /// The person who operates this computer from another one closed the session here, with
    /// the X in the bar. It ends as [`crate::RemoteEnd::Closed`] on
    /// [`RemoteSide::Shown`], because nobody at this computer stopped it. Without a
    /// session, nothing happens.
    CloseFromAfar,
    /// Gives the device of [`Met::known`] a Wi-Fi over the cable. It keeps its name, its
    /// addresses and its owners, because nothing proves that it is this device. The
    /// answers are those of [`DevicesRequest::Pair`].
    Rejoin {
        id: u32,
        port: u32,
        wifi: PairWifi,
        /// As in [`DevicesRequest::Pair`].
        met: u32,
    },
    /// Which Wi-Fi the devices of a group should use, or all without a place. Without a
    /// network, this rule goes. It moves nothing and needs no password. Only a person may
    /// cause this and the next two. The answer is [`DevicesEvent::Done`], or
    /// [`DevicesEvent::Failed`] with [`DeviceProblem::Passive`],
    /// [`DeviceProblem::NoRule`] or [`DeviceProblem::TooManyRules`].
    SetWifi {
        id: u32,
        place: Option<Tag>,
        network: Option<WifiName>,
    },
    /// A person saw exactly these devices and agreed that they move to this Wi-Fi. No other
    /// one moves, and of these only those whose rule still names this network when their
    /// turn comes. A person let devices have the network before, see
    /// [`crate::KeysRequest::LetDevices`].
    ///
    /// A long list comes in parts with the same `id`, see [`crate::move_devices`]. Another
    /// `id` or a new channel begins anew. After the last part, the answer is
    /// [`DevicesEvent::Done`]: it begins, and [`DevicesEvent::Moving`] says how far it is.
    /// Or [`DevicesEvent::Failed`] with [`DeviceProblem::Passive`],
    /// [`DeviceProblem::NothingToMove`] or [`DeviceProblem::OtherMove`]. During a move to
    /// the same network, these devices join it.
    Move {
        id: u32,
        network: WifiName,
        /// At most [`crate::MOVED_PER_MESSAGE`].
        devices: Vec<PublicKey>,
        last: bool,
    },
    /// Tells no other device to move. Without a move, nothing happens.
    StopMoving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardStep {
    Writing {
        percent: u8,
    },
    /// All of it is there, and the board starts.
    Starting,
    /// The end. What is there now comes as [`DevicesEvent::Plugged`].
    Done,
    /// The end.
    Failed(BoardProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardProblem {
    /// This EvolOS has no firmware for this chip, or the file is damaged.
    NoFile,
    /// The board has the same version already, or a newer one.
    NotNewer,
    /// Its chip is another one, is locked or has too little memory.
    Unfit,
    /// Somebody else uses the port, or nothing is there.
    Busy,
    Silent,
    Unplugged,
    /// The chip did not take a piece. The board does not work until somebody
    /// installs it again.
    Stopped,
}

/// What the helper does on a board that nobody knows yet, see
/// docs/adr/0071-one-helper-for-old-devices.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Probe {
    Voltage,
    /// To a serial port. The helper finds its speed.
    Listen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Probed {
    /// Comes again and again, so a person sees what a contact does.
    Voltage(Voltage),
    /// From now on, it hears what the board says.
    Listening,
    /// What came since the last one, without anything but letters.
    Heard {
        speed: u32,
        text: String,
        /// Some of it was no letter at this speed.
        is_unclear: bool,
    },
    /// The end.
    Failed(ProbeProblem),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProbeProblem {
    Unplugged,
    Silent,
    /// Its firmware cannot do this yet.
    TooOld,
    Refused(Refusal),
    /// Somebody else uses the port, or there is no device.
    Busy,
}

/// One device may use one output of another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Introduction {
    /// The device that wants something, such as the one with the button.
    pub asks: PublicKey,
    /// What the output is called there. Its rules use this name. No function of
    /// that device and nothing else that it uses has it.
    pub name: String,
    /// The device that does it, such as the one with the lamp.
    pub acts: PublicKey,
    /// The output, as that device calls it.
    pub function: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntroductionInfo {
    pub introduction: Introduction,
    pub state: IntroductionState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntroductionState {
    /// Not both devices have taken it yet.
    Beginning,
    /// Both devices had it when they were asked last. It does nothing by itself:
    /// a rule on the first device has to use it.
    Known,
    /// One of the devices does not have it any more, for example because
    /// somebody changed it with a cable.
    Lost,
    /// These devices still have to hear that it is over.
    Ending { asks: bool, acts: bool },
}

/// Automation wants something that can do harm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub number: u32,
    /// The chat shows a card only if the person just wanted exactly this with an
    /// [`crate::AutomationRequest::Switch`] that had no question yet. It declines
    /// every other one without a card, so nobody can be worn out with questions.
    pub thing: ThingId,
    pub device: PublicKey,
    pub function: String,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairingStep {
    /// Whether the device is there.
    Asking,
    /// The device tries its Wi-Fi.
    Joining,
    /// Each side learns the key of the other one.
    Exchanging,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairingProblem {
    Unplugged,
    /// It did not answer.
    Silent,
    /// Its firmware does not fit this EvolOS.
    OtherVersion,
    /// It knows no Wi-Fi, or does not get into the one that it knows.
    NoNetwork,
    /// The new one did not work.
    Network(NetworkProblem),
    Refused(Refusal),
    /// It answered something else than asked.
    Nonsense,
    /// This PC offers no secure random numbers, or the list on the stick cannot
    /// be used.
    NoKey,
    /// Another device is being paired, or this port is in use.
    Busy,
    /// It cannot be a name, or another device has it.
    Name,
    /// There is no room for another device.
    Full,
    /// Only the active manager of the unit does this.
    Passive,
    /// The cell `keys` did not give the password. A person has to open the file or to
    /// type the password, and then to let devices have it again.
    NoPassword,
    /// See [`Met::beside_input`]. Only for [`PairWifi::Known`].
    BesideInput,
    /// The person agreed to something that is not true any more. If the port is still
    /// there, its new [`DevicesEvent::Met`] came right before. Only if another device
    /// answers at the port by now, it comes later, after a new talk.
    Changed,
    /// The device is in another Wi-Fi, and its firmware is older than 0.9.1. It could
    /// keep a new one that does not work, so it gets none.
    OldFirmware,
    /// The computer that keeps the list is not reached. Without a [`DevicesEvent::Pairing`]
    /// before it, nothing happened to the device. After one, the device is in the Wi-Fi and
    /// belongs to the unit, but it is in no list yet.
    Away,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceSetup {
    /// What the device calls itself, for example on its screen.
    Rename(String),
    /// Another Wi-Fi. The device goes back if it does not work. The password
    /// goes only to the device and is not kept.
    Join(Access),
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
    /// The device with this name was removed while it was connected, but nothing could
    /// tell it to forget its Wi-Fi any more.
    KeepsWifi(String),
    /// Something is plugged in over USB. Comes again with every change.
    Plugged(Plugged),
    /// The port with this number. It is never used again.
    Unplugged(u32),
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
    /// Only while the page of the device is open. As many
    /// [`DevicesEvent::Part`] as it says follow.
    Details {
        device: PublicKey,
        details: Box<DeviceDetails>,
    },
    Part {
        device: PublicKey,
        index: u8,
        part: PartInfo,
    },
    /// What the screen of the device shows, while its page is open. One bit for
    /// each dot, row by row, the highest bit on the left. It comes in pieces,
    /// and `start` is the first byte of this one. A width of 0 means that there
    /// is no picture any more.
    Picture {
        device: PublicKey,
        width: u16,
        height: u16,
        start: u16,
        dots: Vec<u8>,
    },
    /// The device has taken the setup.
    Done {
        id: u32,
    },
    Pairing {
        id: u32,
        step: PairingStep,
    },
    /// The device is in the list now.
    Paired {
        id: u32,
        device: PublicKey,
    },
    NotPaired {
        id: u32,
        problem: PairingProblem,
    },
    /// The unit to which this EvolOS belongs. Sent right after the first
    /// [`DevicesEvent::Folders`], after every wish about it and with every
    /// change.
    Unit(Option<UnitInfo>),
    /// Anybody at home can claim to be this unit.
    UnitFound {
        id: [u8; 16],
        name: String,
    },
    UnitsSearched,
    Joining(Joining),
    /// How far a [`DevicesRequest::ChangeActive`] or a
    /// [`DevicesRequest::TakeOver`] is.
    Changing(Changing),
    /// This EvolOS was the active manager, and has met one that took over in the
    /// meantime. Its list counts now.
    Overruled {
        /// Devices that only the list here had. At most [`MAX_LOST`].
        lost: Vec<String>,
        /// How many more there were.
        more: u16,
    },
    /// Sent for each introduction after all devices, and after every change.
    Introduced(IntroductionInfo),
    /// Both devices have heard that it is over, or nobody can tell them any more.
    IntroductionEnded(Introduction),
    /// The answer to a [`DevicesRequest::Introduce`] that did not work. What still
    /// has to be taken back was told before with [`DevicesEvent::Introduced`].
    NotIntroduced {
        id: u32,
        /// The device with the problem, `None` if it is about both.
        device: Option<PublicKey>,
        problem: DeviceProblem,
    },
    /// A person has to decide this. There is one at a time, and `None` means that
    /// nobody waits for an answer any more.
    Question(Option<Question>),
    /// What the helper found out for the [`DevicesRequest::Probe`] with this
    /// number.
    Probed {
        id: u32,
        probed: Probed,
    },
    /// How far the [`DevicesRequest::Install`] with this number is.
    Installing {
        id: u32,
        step: BoardStep,
    },
    /// What the managers of the unit may do at this computer. As long as there is a
    /// unit, it follows each [`DevicesEvent::Unit`], and it comes after every
    /// [`DevicesRequest::AllowRemote`]. After a start, it waits until the stick has
    /// said what was chosen, so nobody is asked twice.
    Remote {
        choice: RemoteChoice,
        /// False: nobody here has chosen yet, so it is never. The chat asks once, as
        /// soon as there is another manager.
        was_asked: bool,
        /// False: a new choice counts only until the next start. Then the one on the
        /// stick counts again, and never if it has none.
        can_save: bool,
    },
    /// What another computer says about itself, after a
    /// [`DevicesRequest::WatchPc`]. [`RemoteRefusal::Unreachable`] comes at once if
    /// no manager has told yet where it is.
    Pc {
        key: PublicKey,
        says: Result<PcSays, RemoteRefusal>,
    },
    /// A manager wants something here, and a person has to decide it. There is one
    /// at a time. `None`: nobody waits for an answer any more. The chat says
    /// [`RemoteAnswer::Seen`] when it shows the card.
    RemoteQuestion(Option<RemoteQuestion>),
    /// A manager may do this here. The chat hands it on to the cell `updates`, and
    /// says nothing back. How far it is comes with the next
    /// [`DevicesRequest::MyState`].
    Update(UpdateRequest),
    /// A manager may restart this computer. The chat says [`RemoteAnswer::Seen`] at
    /// once, tells the person, and restarts after so many seconds in the way of its
    /// own menu. Without `Seen`, the cell `devices` restarts the computer by itself.
    Restart {
        number: u32,
        /// The name of the manager in the unit, empty for the one that started it.
        from: String,
        seconds: u16,
    },
    /// What became of a [`DevicesRequest::OrderPc`]. `Ok` means that the other
    /// computer does it now. A card there can take a minute.
    Ordered {
        to: PublicKey,
        order: PcOrder,
        result: Result<(), RemoteRefusal>,
    },
    /// A manager wants to know how this computer is. The chat answers at once with
    /// [`DevicesRequest::MyState`], also if nothing has changed: a chat that hangs
    /// cannot say so, and what it said before is not true any more.
    AskState,
    /// A manager sees this screen now, or does not any more. A new chat hears it again
    /// if it goes on. Without a session since the start, it does not come.
    Session(RemoteSession),
    /// How far the [`DevicesRequest::OpenRemote`] with this number is. If this cell ends,
    /// the session is over, and nobody says so any more.
    Away {
        id: u32,
        state: RemoteAway,
    },
    /// The newest one comes first. At most [`crate::VISITS_PER_MESSAGE`] in one
    /// message, and one message without any if there are none.
    Visits {
        visits: Vec<Visit>,
        last: bool,
    },
    /// What the device at a port says about itself. The chat shows a card for it.
    Met(Box<Met>),
    /// All rules for the Wi-Fi of devices, at most [`crate::MAX_WIFI_RULES`], in parts of at
    /// most [`crate::WIFI_RULES_PER_MESSAGE`]. After each start of the chat, they come behind
    /// all devices, then a [`DevicesEvent::DeviceWifi`] for each device, and then a
    /// [`DevicesEvent::Moving`] if there was a move. Each of them comes again after every
    /// change. The rules come also if there are none.
    WifiRules {
        /// Forgets all rules before.
        first: bool,
        rules: Vec<WifiRule>,
        last: bool,
    },
    /// Does not come again with each [`DevicesEvent::Device`], so keep it until
    /// [`DevicesEvent::Removed`].
    DeviceWifi(DeviceWifi),
    /// How far a [`DevicesRequest::Move`] is, or how the last one ended. A new cell knows
    /// nothing of the one before, so none comes.
    Moving(Moving),
    /// Whether devices can be changed at this computer now. A state: comes with every
    /// change, and to a new chat right after the first [`DevicesEvent::Unit`]. Without a
    /// word, it is [`DeskState::Here`].
    Desk(DeskState),
    /// Something without a number was not done, or nobody knows whether it was. For one
    /// with a number, its own answer says so.
    NotTaken {
        /// `None`: it was about the folders, the unit or a move.
        device: Option<PublicKey>,
        problem: DeviceProblem,
    },
}

/// Which computer changes the devices for a person here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeskState {
    /// This one. Also without a unit.
    #[default]
    Here,
    /// Another one, which has not said everything yet or was lost less than ten seconds
    /// ago. The page stays as it is, but what a person wants now is not done.
    Asking,
    /// Another one, and everything here is as it is there.
    Open,
    /// Another one, and it is not reached. The own copy is shown, and nothing can be
    /// changed.
    Away,
    /// It has an older version, which does not do this or does it in another form.
    Older,
    /// This computer has the older version.
    Newer,
}

/// Names in one [`DevicesEvent::Overruled`].
pub const MAX_LOST: usize = 8;

/// Several EvolOS that manage the same devices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitInfo {
    pub name: String,
    /// All of them, also this EvolOS.
    pub managers: Vec<ManagerInfo>,
}

impl UnitInfo {
    /// Whether this EvolOS only keeps a copy for the active manager.
    pub fn is_passive(&self) -> bool {
        self.managers.iter().any(|one| one.is_me && !one.is_active)
    }
}

/// An EvolOS in a unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagerInfo {
    pub key: PublicKey,
    /// Empty for the one that started the unit.
    pub name: String,
    pub is_active: bool,
    pub is_me: bool,
    pub contact: Contact,
    /// It has the newest list, as far as this EvolOS knows.
    pub has_all: bool,
    /// Its stick does not take the list, so a restart loses it.
    pub cannot_save: bool,
    /// How many devices of the list accept it. `None` if nobody has asked them.
    pub known: Option<u16>,
    /// Exactly one of the unit has this.
    pub runs_automation: bool,
    /// A person can move Automation there now with
    /// [`DevicesRequest::RunAutomation`]. Only the active manager says it.
    pub can_run_automation: bool,
}

/// Between this EvolOS and another manager.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Contact {
    /// Not since EvolOS started.
    #[default]
    None,
    Connected,
    /// It ended at this time, on the steady clock of all cells.
    Lost(Duration),
    /// The active manager does not know this EvolOS any more.
    Refused,
}

/// How far a change of the active manager is, where a person asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Changing {
    Waiting,
    Done,
    Failed(ChangeProblem),
}

/// Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeProblem {
    /// The two managers are not connected.
    NotConnected,
    /// The passive one does not have the whole list yet.
    NotReady,
    /// The stick of the passive one does not take the list.
    CannotSave,
    /// The other side did not finish it in time.
    NoAnswer,
    /// The active manager is there, so it has to agree.
    StillThere,
}

/// How far joining a unit is, on either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joining {
    /// One other EvolOS may try now.
    Allowed,
    Connecting,
    /// Below a million. A person compares them on both screens.
    Digits(u32),
    /// The person agreed here, but not on the other screen yet.
    OtherScreen,
    Joined,
    Failed(JoinProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinProblem {
    /// Nobody answered at the address of the unit.
    Unreachable,
    /// Nobody allowed it on the active manager, or its one try is used up.
    NotAllowed,
    /// The other side ended it.
    Stopped,
    TimedOut,
    /// The other side is not what it claimed to be, or speaks another version.
    Nonsense,
    /// This EvolOS has devices or a unit of its own.
    NotEmpty,
    /// No secure random numbers, or the list on the stick cannot be used.
    NoKey,
    /// The unit has all the managers it can have.
    Full,
    /// This cannot be the name of an EvolOS.
    Name,
}

/// As many as a device can know.
pub const MAX_MANAGERS: usize = 4;

/// Bytes in the name of a unit.
pub const MAX_UNIT_NAME: usize = 40;

/// The name of a unit as it is kept, `None` if it cannot be one.
pub fn unit_name(text: &str) -> Option<String> {
    let name = text.trim();
    let is_fine = !name.is_empty() && name.len() <= MAX_UNIT_NAME;
    (is_fine && !name.contains(char::is_control)).then(|| name.into())
}

/// What a device says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDetails {
    /// Empty if nobody gave it one.
    pub own_name: String,
    /// From the factory. It proves nothing.
    pub id: [u8; 6],
    pub uptime_seconds: u32,
    pub free_memory: u32,
    pub start: Start,
    /// `None` without the right to observe.
    pub network: Option<NetworkStatus>,
    pub parts: u8,
}

/// Something on the bus of a device, with what it measured last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartInfo {
    pub part: Part,
    pub values: Vec<Value>,
}

/// A serial port over USB. All names come from what is plugged in and prove
/// nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugged {
    pub port: u32,
    pub name: String,
    pub state: PluggedState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluggedState {
    /// Anything can be behind it, so a person decides about a
    /// [`DevicesRequest::Look`].
    Waiting,
    Looking,
    /// Known, but EvolOS Embedded does not run on it. Says what it is.
    Unsupported(String),
    /// EvolOS Embedded runs there.
    Embedded {
        /// Empty if nobody gave it one.
        name: String,
        chip: String,
        firmware: String,
        id: [u8; 6],
    },
    /// EvolOS Embedded runs there, but it speaks another version.
    OtherVersion,
    Board(Board),
    /// Nothing answered. Some boards need a finger on the button BOOT while
    /// they are plugged in.
    Silent,
    /// The port does not work.
    Failed,
}

/// A microcontroller without EvolOS Embedded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// Empty if it is not known.
    pub chip: String,
    /// EvolOS Embedded exists for this chip.
    pub is_supported: bool,
    pub id: Option<[u8; 6]>,
    /// In bytes.
    pub memory: Option<u32>,
    /// It takes only firmware of whoever locked it.
    pub is_locked: bool,
    /// The firmware cannot be saved.
    pub is_encrypted: bool,
    /// `None` if it cannot be read.
    pub has_firmware: Option<bool>,
    /// What the firmware says it is. Often empty.
    pub firmware: String,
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
    pub standing: Standing,
    pub updates: Updates,
    pub update: Update,
}

/// How a device stands to the unit of this EvolOS, as far as this is the active
/// manager.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// Not asked yet, without a unit, or the firmware is too old for units.
    #[default]
    Unknown,
    /// It obeys this EvolOS and knows all managers.
    Fine,
    /// It was paired before it knew managers.
    NeedsCable,
    /// It obeys another manager.
    Other,
    /// It has too many other owners for all managers.
    NoRoom,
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
    /// Only the active manager of the unit does this.
    Passive,
    /// There is no newer firmware for this device.
    NoUpdate,
    /// A person said that this device gets no new firmware.
    NeverUpdates,
    /// The file with the firmware cannot be read.
    BadFile,
    /// The firmware of this device is too old for it.
    OldFirmware,
    /// A device cannot be introduced to itself.
    SameDevice,
    UnknownIntroduction,
    /// The first device uses this output already, under this or another name.
    AlreadyIntroduced,
    /// A function of the first device, or something that it uses, has this name.
    NameTaken,
    /// It cannot be the name of a Wi-Fi, or the place cannot be a tag.
    NoRule,
    /// There are [`crate::MAX_WIFI_RULES`] already.
    TooManyRules,
    /// None of these devices should be in this Wi-Fi any more.
    NothingToMove,
    /// Devices move to another Wi-Fi right now.
    OtherMove,
    /// The computer that has the devices is not reached at the moment, so nothing happened.
    /// Asking again can help.
    NotReached,
    /// The connection to that computer ended before the answer. Nobody knows whether it
    /// was done.
    LineEnded,
    /// Somebody changed the same thing in the meantime, and the person here had not seen
    /// that. Nothing was changed.
    ChangedMeanwhile,
    /// It cannot be a name, or another device has it.
    Name,
}

/// The first firmware that says that it joined another Wi-Fi only if it did.
const TRIES_WIFI: [u32; 3] = [0, 9, 1];

/// To compare versions of firmware such as "0.10.0". Others have no order.
pub fn firmware_number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut next = || parts.next()?.parse().ok();
    let number = [next()?, next()?, next()?];
    parts.next().is_none().then_some(number)
}

/// Whether a connected device with this firmware can get another Wi-Fi. An older one
/// can take the old connection for the new one. Then it keeps a Wi-Fi that does not
/// work, and only the cable helps.
pub fn can_change_wifi(firmware: &str) -> bool {
    firmware_number(firmware).is_some_and(|number| number >= TRIES_WIFI)
}
