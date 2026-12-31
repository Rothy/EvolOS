//! Holds the bytes that two computers with the same [`FORM`] agree on.

use alloc::{format, vec};
use core::fmt::Debug;
use evolos_device::{
    Access, Caution, Change, Kind, Link, MAX_FUNCTIONS, MAX_NAME, MAX_VALUES, NetworkProblem,
    NetworkStatus, PICTURE_PART, Part, Password, Problem, Pull, Refusal, Right, Rights, Start,
    Task, Value, Voltage,
};
use evolos_protocol::{
    BoardStep, Changing, Choice, DeskState, DeviceDetails, DeviceInfo, DeviceKind, DeviceWifi,
    FunctionInfo, Harm, Introduction, IntroductionInfo, IntroductionState, Joining, MAX_FOLDERS,
    MAX_NETWORK_NAME, MAX_SAID, MAX_TAG, MAX_TAGS, MAX_UNIT_NAME, Met, MoveEnd, MoveState,
    MoveStep, Moving, Offers, PairWifi, PairingProblem, PairingStep, PartInfo, PcOrder, PcState,
    Plugged, PluggedState, Probe, Probed, RemoteAnswer, RemoteAway, RemoteChoice, RemoteRefusal,
    RemoteSession, RemoteSide, Said, Standing, Tag, Update, UpdateRequest, UpdateState, UpdateWait,
    Updates, WIFI_RULES_PER_MESSAGE, What, WifiName, WifiRule,
};
use evolos_unit::MOST_MESSAGE;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use super::*;

/// The longest name of a chip or a version, as a device can say it.
const MAX_CHIP: usize = 16;

/// Fills the samples.
struct Fill {
    /// `None`: everything is as long as it can be. Otherwise, each value is another one, so
    /// two fields that change places give other bytes.
    next: Option<u8>,
}

impl Fill {
    fn byte(&mut self) -> u8 {
        let Some(next) = &mut self.next else {
            return u8::MAX;
        };
        *next = *next % 100 + 1;
        *next
    }

    fn number(&mut self) -> u32 {
        self.next.map_or(u32::MAX, |_| self.byte().into())
    }

    fn short(&mut self) -> u16 {
        self.next.map_or(u16::MAX, |_| self.byte().into())
    }

    fn flag(&mut self) -> bool {
        self.byte() % 2 == 1
    }

    fn time(&mut self) -> Duration {
        match self.next {
            Some(_) => Duration::new(self.byte().into(), self.byte().into()),
            None => Duration::MAX,
        }
    }

    fn key(&mut self) -> PublicKey {
        PublicKey([self.byte(); 32])
    }

    /// `most` in bytes.
    fn text(&mut self, most: usize) -> String {
        match self.next {
            Some(_) => format!("{}", self.byte()),
            None => "x".repeat(most),
        }
    }

    fn many<T>(&mut self, most: usize, one: impl Fn(&mut Fill) -> T) -> Vec<T> {
        let count = self.next.map_or(most, |_| 2);
        (0..count).map(|_| one(self)).collect()
    }
}

/// One of each variant, in their order.
trait Samples: Sized {
    fn all(fill: &mut Fill) -> Vec<Self>;
}

/// The one that needs most bytes.
fn longest<T: Samples + Serialize>(fill: &mut Fill) -> T {
    let all = T::all(fill).into_iter();
    all.max_by_key(|one| bytes(one).len()).unwrap()
}

fn bytes(it: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(it).unwrap()
}

macro_rules! samples {
    ($($name:ty: |$fill:ident| $all:expr;)*) => {
        $(impl Samples for $name {
            #[allow(unused_variables, reason = "some have nothing inside")]
            fn all($fill: &mut Fill) -> Vec<Self> {
                $all
            }
        })*
    };
}

samples! {
    Pull: |fill| vec![Pull::None, Pull::Up, Pull::Down];
    Kind: |fill| vec![
        Kind::Output { active_low: fill.flag(), safe: fill.flag() },
        Kind::Input { active_low: fill.flag(), pull: longest(fill) },
        Kind::Bus { clock: fill.byte() },
    ];
    Harm: |fill| vec![Harm::Unknown, Harm::Harmless, Harm::Possible];
    Right: |fill| vec![Right::Observe, Right::Control, Right::Develop];
    Task: |fill| vec![Task::Start, Task::StartMessages, Task::Flash, Task::Usb];
    Problem: |fill| vec![
        Problem::Name,
        Problem::NameTwice,
        Problem::NoSuchPin,
        Problem::PinTwice,
        Problem::PinNeeded(longest(fill)),
        Problem::SecondBus,
    ];
    Refusal: |fill| vec![
        Refusal::NotUnderstood,
        Refusal::OtherVersion,
        Refusal::UnknownName,
        Refusal::NotAnOutput,
        Refusal::Description { index: fill.byte(), problem: longest(fill) },
        Refusal::NotSaved,
        Refusal::Access,
        Refusal::Name,
        Refusal::NotAllowed(longest(fill)),
        Refusal::OnlyCable,
        Refusal::Key,
        Refusal::TooManyOwners,
        Refusal::TooManyPublishers,
        Refusal::Signature,
        Refusal::OtherChip,
        Refusal::Length,
        Refusal::NoUpdate,
        Refusal::Damaged,
        Refusal::Bootloader,
        Refusal::Bus,
        Refusal::NoBus,
        Refusal::NoSuchPart,
        Refusal::NoScreen,
        Refusal::NoRule,
        Refusal::NotAnInput,
        Refusal::Time,
        Refusal::SameValues,
        Refusal::TooManyRules,
        Refusal::TooManyPermits,
        Refusal::TooManyTargets,
        Refusal::NotHere,
        Refusal::NotLeading { number: fill.number() },
        Refusal::ManagerList,
        Refusal::PinInUse,
        Refusal::CannotMeasure,
        Refusal::Speed,
        Refusal::NotListening,
        Refusal::NotConfirmed,
        Refusal::NotInUse,
        Refusal::OnlyNetwork,
    ];
    Start: |fill| vec![
        Start::Power,
        Start::Cable,
        Start::Update,
        Start::Crash,
        Start::Hang,
        Start::LowVoltage,
        Start::Other,
    ];
    NetworkProblem: |fill| vec![
        NetworkProblem::NotFound,
        NetworkProblem::Password,
        NetworkProblem::NoAddress,
        NetworkProblem::NotSaved,
        NetworkProblem::Other,
        NetworkProblem::Silent,
        NetworkProblem::Reason(fill.byte()),
    ];
    Link: |fill| vec![
        Link::Off,
        Link::Connecting(Some(longest(fill))),
        Link::Connected {
            name: network(fill),
            addresses: fill.many(4, |fill| address(fill).ip()).into_iter().collect(),
            signal: fill.byte() as i8,
        },
    ];
    Change: |fill| vec![
        Change::None,
        Change::Trying(network(fill)),
        Change::Accepted(network(fill)),
        Change::Failed(network(fill), longest(fill)),
    ];
    DeviceProblem: |fill| vec![
        DeviceProblem::UnknownDevice,
        DeviceProblem::UnknownFunction,
        DeviceProblem::NotAnOutput,
        DeviceProblem::Missing(longest(fill)),
        DeviceProblem::Consent,
        DeviceProblem::Changed,
        DeviceProblem::Unreachable,
        DeviceProblem::Unconfirmed,
        DeviceProblem::Busy,
        DeviceProblem::TooMany,
        DeviceProblem::Refused(longest(fill)),
        DeviceProblem::Nonsense,
        DeviceProblem::Passive,
        DeviceProblem::NoUpdate,
        DeviceProblem::NeverUpdates,
        DeviceProblem::BadFile,
        DeviceProblem::OldFirmware,
        DeviceProblem::SameDevice,
        DeviceProblem::UnknownIntroduction,
        DeviceProblem::AlreadyIntroduced,
        DeviceProblem::NameTaken,
        DeviceProblem::NoRule,
        DeviceProblem::TooManyRules,
        DeviceProblem::NothingToMove,
        DeviceProblem::OtherMove,
        DeviceProblem::NotReached,
        DeviceProblem::LineEnded,
        DeviceProblem::ChangedMeanwhile,
        DeviceProblem::Name,
    ];
    DeviceKind: |fill| vec![DeviceKind::Embedded, DeviceKind::Computer];
    Standing: |fill| vec![
        Standing::Unknown,
        Standing::Fine,
        Standing::NeedsCable,
        Standing::Other,
        Standing::NoRoom,
    ];
    Updates: |fill| vec![Updates::Never, Updates::Manual, Updates::Automatic];
    UpdateWait: |fill| vec![
        UpdateWait::Allowed,
        UpdateWait::Reached,
        UpdateWait::SwitchedOff,
        UpdateWait::Proven,
        UpdateWait::Person,
        UpdateWait::Unseen,
    ];
    Update: |fill| vec![
        Update::Nothing,
        Update::Ready { version: fill.text(MAX_CHIP), waits: Some(longest(fill)) },
        Update::Queued { version: fill.text(MAX_CHIP) },
        Update::Sending { version: fill.text(MAX_CHIP), percent: fill.byte() },
        Update::Starting { version: fill.text(MAX_CHIP) },
        Update::Away { version: fill.text(MAX_CHIP) },
        Update::WentBack { version: fill.text(MAX_CHIP) },
        Update::Failed { version: fill.text(MAX_CHIP), problem: longest(fill) },
    ];
    IntroductionState: |fill| vec![
        IntroductionState::Beginning,
        IntroductionState::Known,
        IntroductionState::Lost,
        IntroductionState::Ending { asks: fill.flag(), acts: fill.flag() },
    ];
    MoveState: |fill| vec![
        MoveState::Still,
        MoveState::Waits,
        MoveState::Tries,
        MoveState::Failed(longest(fill)),
        MoveState::Away,
        MoveState::NotMoved(longest(fill)),
    ];
    MoveEnd: |fill| vec![
        MoveEnd::Done,
        MoveEnd::Stopped,
        MoveEnd::NoPassword,
        MoveEnd::Unreachable,
        MoveEnd::First(fill.key()),
        MoveEnd::Password(fill.key()),
        MoveEnd::Lost(fill.key()),
        MoveEnd::Replaced,
    ];
    MoveStep: |fill| vec![
        MoveStep::At(fill.key()),
        MoveStep::Waits,
        MoveStep::Over(longest(fill)),
        MoveStep::Before(fill.key()),
    ];
    PairingProblem: |fill| vec![
        PairingProblem::Unplugged,
        PairingProblem::Silent,
        PairingProblem::OtherVersion,
        PairingProblem::NoNetwork,
        PairingProblem::Network(longest(fill)),
        PairingProblem::Refused(longest(fill)),
        PairingProblem::Nonsense,
        PairingProblem::NoKey,
        PairingProblem::Busy,
        PairingProblem::Name,
        PairingProblem::Full,
        PairingProblem::Passive,
        PairingProblem::NoPassword,
        PairingProblem::BesideInput,
        PairingProblem::Changed,
        PairingProblem::OldFirmware,
        PairingProblem::Away,
    ];
    DeviceSetup: |fill| vec![DeviceSetup::Rename(fill.text(MAX_NAME)), DeviceSetup::Join(access())];
    DevicesRequest: |fill| vec![
        DevicesRequest::Read {
            id: fill.number(),
            device: fill.key(),
            function: fill.text(MAX_NAME),
        },
        DevicesRequest::Switch {
            id: fill.number(),
            device: fill.key(),
            function: fill.text(MAX_NAME),
            on: true,
            agreed: false,
        },
        DevicesRequest::Describe {
            id: fill.number(),
            device: fill.key(),
            functions: functions(fill),
        },
        DevicesRequest::Tag { device: fill.key(), tags: tags(fill) },
        DevicesRequest::Folders(folders(fill)),
        DevicesRequest::Allow { device: fill.key(), rights: rights(fill) },
        DevicesRequest::Rename { device: fill.key(), name: fill.text(MAX_NAME) },
        DevicesRequest::Say {
            device: fill.key(),
            function: fill.text(MAX_NAME),
            said: said(fill),
        },
        DevicesRequest::Accept { device: fill.key(), functions: functions(fill) },
        DevicesRequest::Remove { device: fill.key() },
        DevicesRequest::Look { port: fill.number() },
        DevicesRequest::Watch(Some(fill.key())),
        rename(fill),
        DevicesRequest::Pair {
            id: fill.number(),
            port: 1,
            name: None,
            wifi: PairWifi::Keep,
            met: None,
        },
        DevicesRequest::StopPairing,
        DevicesRequest::StartUnit("Home".into()),
        DevicesRequest::RenameUnit(fill.text(MAX_UNIT_NAME)),
        DevicesRequest::EndUnit,
        DevicesRequest::FindUnits,
        DevicesRequest::JoinUnit([1; 16]),
        DevicesRequest::AllowJoin("Study".into()),
        DevicesRequest::SameDigits,
        DevicesRequest::StopJoining,
        DevicesRequest::RemoveManager(fill.key()),
        DevicesRequest::LeaveUnit,
        DevicesRequest::ChangeActive(fill.key()),
        DevicesRequest::TakeOver,
        DevicesRequest::Updates { device: fill.key(), updates: longest(fill) },
        DevicesRequest::Update { id: fill.number(), device: fill.key() },
        DevicesRequest::Introduce { id: fill.number(), introduction: introduction(fill) },
        DevicesRequest::EndIntroduction { id: fill.number(), introduction: introduction(fill) },
        DevicesRequest::Answer { number: 1, agreed: true },
        DevicesRequest::Probe { id: fill.number(), port: 1, probe: Probe::Voltage },
        DevicesRequest::StopProbe,
        DevicesRequest::Install { id: fill.number(), port: 1 },
        DevicesRequest::RunAutomation(fill.key()),
        DevicesRequest::StartAutomationOver,
        DevicesRequest::AllowRemote(RemoteChoice::new(Choice::Ask, Choice::Never)),
        DevicesRequest::MyState(PcState {
            update: UpdateState::Unknown,
            failed: vec![],
            seconds: 1,
            comes_back: true,
        }),
        DevicesRequest::WatchPc(Some(fill.key())),
        DevicesRequest::OrderPc { to: fill.key(), order: PcOrder::Restart },
        DevicesRequest::AnswerRemote { number: 1, answer: RemoteAnswer::Yes },
        DevicesRequest::OpenRemote {
            id: fill.number(),
            to: fill.key(),
            what: What::See,
            layout: "us".into(),
            instead: false,
        },
        DevicesRequest::CloseRemote(RemoteSide::Shown),
        DevicesRequest::ReadVisits,
        DevicesRequest::CloseFromAfar,
        DevicesRequest::Rejoin { id: fill.number(), port: 1, wifi: PairWifi::Keep, met: 1 },
        DevicesRequest::SetWifi {
            id: fill.number(),
            place: Some(tag(fill)),
            network: Some(wifi(fill)),
        },
        DevicesRequest::Move {
            id: fill.number(),
            network: wifi(fill),
            devices: vec![fill.key()],
            last: true,
        },
        DevicesRequest::StopMoving,
    ];
    DevicesEvent: |fill| vec![
        DevicesEvent::Folders(folders(fill)),
        DevicesEvent::Device(DeviceInfo {
            key: fill.key(),
            kind: longest(fill),
            // Not the same byte as `kind` each time.
            offers: Offers { functions: fill.flag() },
            name: fill.text(MAX_NAME),
            tags: tags(fill),
            rights: rights(fill),
            is_connected: true,
            is_refused: false,
            address: Some(address(fill)),
            last_contact: Some(fill.time()),
            chip: fill.text(MAX_CHIP),
            firmware: fill.text(MAX_CHIP),
            functions: fill.byte(),
            standing: longest(fill),
            updates: longest(fill),
            update: longest(fill),
        }),
        DevicesEvent::Function {
            device: fill.key(),
            index: fill.byte(),
            function: FunctionInfo {
                function: function(fill),
                said: said(fill),
                on: Some(true),
            },
        },
        DevicesEvent::Changed { device: fill.key(), functions: functions(fill) },
        DevicesEvent::Removed(fill.key()),
        DevicesEvent::KeepsWifi(fill.text(MAX_NAME)),
        DevicesEvent::Plugged(Plugged {
            port: 1,
            name: "Board".into(),
            state: PluggedState::Waiting,
        }),
        DevicesEvent::Unplugged(1),
        DevicesEvent::State { id: fill.number(), on: true },
        DevicesEvent::Described {
            id: fill.number(),
            cautions: fill.many(MAX_FUNCTIONS, |fill| Caution {
                name: name(fill),
                task: longest(fill),
            }),
        },
        DevicesEvent::Failed { id: fill.number(), problem: longest(fill) },
        DevicesEvent::Details {
            device: fill.key(),
            details: Box::new(DeviceDetails {
                own_name: fill.text(MAX_NAME),
                id: [fill.byte(); 6],
                uptime_seconds: fill.number(),
                free_memory: fill.number(),
                start: longest(fill),
                network: Some(status(fill)),
                parts: fill.byte(),
            }),
        },
        DevicesEvent::Part {
            device: fill.key(),
            index: fill.byte(),
            part: PartInfo {
                part: Part {
                    address: fill.byte(),
                    name: fill.text(16).as_str().try_into().unwrap(),
                    certain: true,
                    works: false,
                },
                values: fill.many(MAX_VALUES, |fill| Value {
                    what: fill.text(16).as_str().try_into().unwrap(),
                    unit: fill.text(8).as_str().try_into().unwrap(),
                    thousandths: fill.next.map_or(i32::MIN, i32::from),
                }),
            },
        },
        DevicesEvent::Picture {
            device: fill.key(),
            width: fill.short(),
            height: fill.short(),
            start: fill.short(),
            dots: fill.many(PICTURE_PART, Fill::byte),
        },
        DevicesEvent::Done { id: fill.number() },
        DevicesEvent::Pairing { id: 1, step: PairingStep::Asking },
        DevicesEvent::Paired { id: fill.number(), device: fill.key() },
        DevicesEvent::NotPaired { id: fill.number(), problem: longest(fill) },
        DevicesEvent::Unit(None),
        DevicesEvent::UnitFound { id: [1; 16], name: "Home".into() },
        DevicesEvent::UnitsSearched,
        DevicesEvent::Joining(Joining::Joined),
        DevicesEvent::Changing(Changing::Done),
        DevicesEvent::Overruled { lost: vec![], more: 1 },
        DevicesEvent::Introduced(IntroductionInfo {
            introduction: introduction(fill),
            state: longest(fill),
        }),
        DevicesEvent::IntroductionEnded(introduction(fill)),
        DevicesEvent::NotIntroduced {
            id: fill.number(),
            device: Some(fill.key()),
            problem: longest(fill),
        },
        DevicesEvent::Question(None),
        DevicesEvent::Probed {
            id: 1,
            probed: Probed::Voltage(Voltage { low: 1, mean: 2, high: 3 }),
        },
        DevicesEvent::Installing { id: 1, step: BoardStep::Done },
        DevicesEvent::Remote {
            choice: RemoteChoice::new(Choice::Ask, Choice::Never),
            was_asked: true,
            can_save: true,
        },
        DevicesEvent::Pc { key: fill.key(), says: Err(RemoteRefusal::Never) },
        DevicesEvent::RemoteQuestion(None),
        DevicesEvent::Update(UpdateRequest::Check),
        DevicesEvent::Restart { number: 1, from: "Study".into(), seconds: 10 },
        DevicesEvent::Ordered { to: fill.key(), order: PcOrder::Restart, result: Ok(()) },
        DevicesEvent::AskState,
        DevicesEvent::Session(RemoteSession {
            with: "Study".into(),
            what: What::See,
            layout: "us".into(),
            end: None,
        }),
        DevicesEvent::Away { id: 1, state: RemoteAway::Calls },
        DevicesEvent::Visits { visits: vec![], last: true },
        DevicesEvent::Met(Box::new(Met {
            port: 1,
            number: 1,
            known: None,
            measures: vec![],
            steers: false,
            network: status(fill),
            beside_input: false,
        })),
        DevicesEvent::WifiRules {
            first: true,
            rules: fill.many(WIFI_RULES_PER_MESSAGE, |fill| WifiRule {
                place: Some(tag(fill)),
                network: wifi(fill),
            }),
            last: false,
        },
        DevicesEvent::DeviceWifi(DeviceWifi {
            device: fill.key(),
            has: Some(wifi(fill)),
            state: longest(fill),
        }),
        DevicesEvent::Moving(Moving {
            network: wifi(fill),
            done: fill.short(),
            all: fill.short(),
            step: longest(fill),
        }),
        DevicesEvent::Desk(DeskState::Open),
        DevicesEvent::NotTaken { device: Some(fill.key()), problem: DeviceProblem::Busy },
    ];
    Taken: |fill| vec![Taken::Yes, Taken::No(longest(fill))];
    ToDesk: |fill| vec![
        ToDesk::Open { stream: fill.number() },
        ask(fill, DevicesRequest::StopMoving),
        ToDesk::Heard { count: fill.byte() },
        ToDesk::AtCable { stream: fill.number(), device: fill.key() },
        ToDesk::Paired {
            stream: fill.number(),
            id: fill.number(),
            device: fill.key(),
            name: fill.text(MAX_NAME),
            is_typed: true,
            at: fill.many(2, address),
            functions: functions(fill),
        },
    ];
    FromDesk: |fill| vec![
        FromDesk::Here { form: fill.short() },
        tell(fill, DevicesEvent::Folders(vec![])),
        FromDesk::Took {
            stream: fill.number(),
            number: fill.number(),
            result: longest(fill),
        },
        FromDesk::Complete { stream: fill.number() },
    ];
}

/// Each two of them differ in one of the two fills.
fn rights(fill: &Fill) -> Rights {
    let is_longest = fill.next.is_none();
    Rights {
        observe: true,
        control: !is_longest,
        develop: is_longest,
    }
}

fn name(fill: &mut Fill) -> evolos_device::Name {
    fill.text(MAX_NAME).as_str().try_into().unwrap()
}

fn network(fill: &mut Fill) -> evolos_device::NetworkName {
    fill.text(MAX_NETWORK_NAME).as_str().try_into().unwrap()
}

fn wifi(fill: &mut Fill) -> WifiName {
    WifiName(fill.text(MAX_NETWORK_NAME))
}

fn access() -> Access {
    Access {
        name: "Home".try_into().unwrap(),
        password: Password("a long password".try_into().unwrap()),
    }
}

fn address(fill: &mut Fill) -> SocketAddr {
    ([fill.short(); 8], fill.short()).into()
}

fn status(fill: &mut Fill) -> NetworkStatus {
    NetworkStatus {
        kept: Some(network(fill)),
        link: longest(fill),
        change: longest(fill),
    }
}

fn function(fill: &mut Fill) -> Function {
    Function {
        name: name(fill),
        pin: fill.byte(),
        kind: longest(fill),
    }
}

fn functions(fill: &mut Fill) -> Vec<Function> {
    fill.many(MAX_FUNCTIONS, function)
}

fn said(fill: &mut Fill) -> Said {
    Said {
        // A character can have four bytes.
        about: fill.text(4 * MAX_SAID),
        harm: longest(fill),
    }
}

fn tag(fill: &mut Fill) -> Tag {
    Tag {
        group: Some(fill.text(MAX_TAG)),
        value: fill.text(MAX_TAG),
    }
}

fn tags(fill: &mut Fill) -> Vec<Tag> {
    fill.many(MAX_TAGS, tag)
}

fn folders(fill: &mut Fill) -> Vec<String> {
    fill.many(MAX_FOLDERS, |fill| fill.text(MAX_TAG))
}

fn introduction(fill: &mut Fill) -> Introduction {
    Introduction {
        asks: fill.key(),
        name: fill.text(MAX_NAME),
        acts: fill.key(),
        function: fill.text(MAX_NAME),
    }
}

fn rename(fill: &mut Fill) -> DevicesRequest {
    DevicesRequest::Setup {
        id: fill.number(),
        device: fill.key(),
        setup: DeviceSetup::Rename(fill.text(MAX_NAME)),
    }
}

fn ask(fill: &mut Fill, request: DevicesRequest) -> ToDesk {
    ToDesk::Ask {
        stream: fill.number(),
        number: fill.number(),
        seen: fill.number(),
        request,
    }
}

fn tell(fill: &mut Fill, event: DevicesEvent) -> FromDesk {
    FromDesk::Event {
        stream: fill.number(),
        sent: fill.time(),
        event: event.into(),
    }
}

/// Everything that is there comes back as it was, and there is a sample of each variant.
fn check<T>(fill: &mut Fill) -> Vec<T>
where
    T: Samples + Serialize + DeserializeOwned + Debug + PartialEq,
{
    let all = T::all(fill);
    for (at, one) in all.iter().enumerate() {
        let bytes = bytes(one);
        assert_eq!(usize::from(bytes[0]), at, "{one:?}");
        assert_eq!(postcard::from_bytes::<T>(&bytes).as_ref(), Ok(one));
    }
    let mut next = vec![0; 2048];
    next[0] = all.len() as u8;
    let more = postcard::take_from_bytes::<T>(&next).map(|(one, _)| one);
    assert!(more.is_err(), "no sample: {more:?}");
    all
}

/// One of each, for the tests of what becomes of them.
pub(super) fn requests() -> Vec<DevicesRequest> {
    DevicesRequest::all(&mut Fill { next: Some(0) })
}

pub(super) fn events() -> Vec<DevicesEvent> {
    DevicesEvent::all(&mut Fill { next: Some(0) })
}

/// All bytes that can be on their way, each message with its content.
fn travelling(mut fill: Fill) -> Vec<Vec<u8>> {
    let fill = &mut fill;
    let mut all = Vec::new();
    macro_rules! inside {
        ($($name:ty),*) => { $(all.extend(check::<$name>(fill).iter().map(bytes));)* };
    }
    inside!(
        Pull,
        Kind,
        Harm,
        Right,
        Task,
        Problem,
        Refusal,
        Start,
        NetworkProblem,
        Link,
        Change,
        DeviceProblem,
        DeviceKind,
        Standing,
        Updates,
        UpdateWait,
        Update,
        IntroductionState,
        MoveState,
        MoveEnd,
        MoveStep,
        PairingProblem,
        Taken,
        ToDesk,
        FromDesk
    );
    // Its second one has a password and stays.
    let setups = check::<DeviceSetup>(fill);
    all.push(bytes(&setups[0]));
    for request in check::<DevicesRequest>(fill) {
        if way(&request) == Way::Desk {
            all.push(bytes(&ask(fill, request)));
        }
    }
    for event in check::<DevicesEvent>(fill) {
        let carry = carry(&event);
        if carry != Carry::Local {
            all.push(vec![carry as u8]);
            all.push(bytes(&tell(fill, event)));
        }
    }
    all
}

#[test]
fn the_bytes_stay_the_same_as_long_as_the_form_does() {
    let mut hash = Sha256::new();
    for next in [None, Some(0)] {
        for bytes in travelling(Fill { next }) {
            hash.update((bytes.len() as u32).to_be_bytes());
            hash.update(bytes);
        }
    }
    let hash: [u8; 32] = hash.finalize().into();
    let hash = u64::from_be_bytes(*hash.first_chunk().unwrap());
    // If this fails, two computers with this and the last version would misunderstand each
    // other. Make `FORM` one higher and write the new number beside it.
    assert_eq!((FORM, hash), (1, HASH), "{hash:#018x}");
}

#[test]
fn everything_fits_into_one_message() {
    let all = travelling(Fill { next: None });
    let most = all.iter().map(Vec::len).max().unwrap();
    assert!(most <= MOST_MESSAGE, "{most}");

    // These are the longest ones.
    let fill = &mut Fill { next: None };
    let mut ask = |request| bytes(&ask(fill, request)).len();
    let requests = DevicesRequest::all(&mut Fill { next: None });
    let asked = [2, 3, 8].map(|at| ask(requests[at].clone()));
    let paired = bytes(&ToDesk::all(fill)[4]).len();
    let mut tell = |event| bytes(&tell(fill, event)).len();
    let events = DevicesEvent::all(&mut Fill { next: None });
    let told = [1, 3, 13, 41].map(|at| tell(events[at].clone()));
    assert_eq!(
        (asked, paired, told),
        ([519, 586, 514], 575, [722, 519, 577, 732])
    );
}

/// The first number of each group is the one of the request, as it is on its way.
#[test]
fn each_request_is_done_at_one_place() {
    let requests = DevicesRequest::all(&mut Fill { next: Some(0) });
    let on = |wanted| {
        let all = requests.iter().enumerate();
        let all = all.filter(move |(_, request)| way(request) == wanted);
        all.map(|(at, _)| at).collect::<Vec<usize>>()
    };
    let desk = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 16, 23, 27, 28, 29, 30, 47, 49,
    ];
    assert_eq!(on(Way::Desk), desk);
    assert_eq!(on(Way::Cable), [13, 46]);
    assert_eq!(on(Way::There), [35, 48]);
    let count = desk.len() + 4 + on(Way::Here).len();
    assert_eq!(count, requests.len());
    let join = DevicesRequest::Setup {
        id: 1,
        device: PublicKey([1; 32]),
        setup: DeviceSetup::Join(access()),
    };
    assert_eq!(way(&join), Way::There);
}

#[test]
fn each_event_is_for_somebody() {
    let events = DevicesEvent::all(&mut Fill { next: Some(0) });
    let of = |wanted| {
        let all = events.iter().enumerate();
        let all = all.filter(move |(_, event)| carry(event) == wanted);
        all.map(|(at, _)| at).collect::<Vec<usize>>()
    };
    assert_eq!(of(Carry::State), [0, 1, 2, 3, 4, 24, 25, 41, 42, 43]);
    assert_eq!(of(Carry::Page), [11, 12, 13]);
    assert_eq!(of(Carry::Answer), [8, 9, 10, 14, 16, 17, 26]);
    assert_eq!(of(Carry::One), [5]);
    assert_eq!(of(Carry::Local).len(), events.len() - 21);
    for mut event in events {
        let is_answer = carry(&event) == Carry::Answer;
        assert_eq!(id_of_answer(&mut event).is_some(), is_answer, "{event:?}");
    }
}

#[test]
fn whoever_asked_hears_that_nothing_happened() {
    let problem = DeviceProblem::NotReached;
    for mut request in DevicesRequest::all(&mut Fill { next: Some(0) }) {
        if way(&request) != Way::Desk {
            continue;
        }
        let answer = refused(&request, problem.clone());
        let id = id_of_request(&mut request).copied();
        match answer {
            None => assert!(matches!(request, DevicesRequest::Watch(_)), "{request:?}"),
            Some(DevicesEvent::NotTaken { problem: why, .. }) => {
                assert_eq!((id, why), (None, problem.clone()), "{request:?}");
            }
            Some(mut answer) => {
                let answered = id_of_answer(&mut answer).copied();
                assert!(id.is_some() && answered == id, "{request:?}");
            }
        }
    }
}

/// So a newer EvolOS can say more in the first word of each side, and nowhere else.
#[test]
fn only_the_first_words_may_have_more_behind_them() {
    let fill = &mut Fill { next: Some(0) };
    for (at, message) in ToDesk::all(fill).into_iter().enumerate() {
        let mut data = bytes(&message);
        assert_eq!(ToDesk::read(&data), Some(message.clone()));
        data.push(7);
        assert_eq!(ToDesk::read(&data), (at == 0).then_some(message));
    }
    for (at, message) in FromDesk::all(fill).into_iter().enumerate() {
        let mut data = bytes(&message);
        assert_eq!(FromDesk::read(&data), Some(message.clone()));
        data.push(7);
        assert_eq!(FromDesk::read(&data), (at == 0).then_some(message));
    }
    assert!(ToDesk::read(&[]).is_none() && FromDesk::read(&[9]).is_none());
}
