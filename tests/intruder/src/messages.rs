//! What it sends: nonsense, messages that belong on other channels, and lies.

use alloc::{string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_cell::api::MAX_MESSAGE;
use evolos_device::{PublicKey, Rights};
use evolos_protocol::{
    Area, AutomationEvent, AutomationRequest, Choice, ControlEvent, ControlProblem, ControlRequest,
    DeviceThing, DevicesEvent, DevicesRequest, DevicesState, FIRST_ACCEPTED, FromManager, Hand,
    Harm, Key, MAX_TEXT, Missed, PassedEvent, PassedRequest, PcOrder, Question, RemoteAnswer,
    RemoteAway, RemoteChoice, RemoteEnd, RemoteSecret, RemoteSession, RemoteSide, Scene, Seed,
    Service, SessionEvent, SessionRequest, SessionStart, ShowEvent, ShowRequest, SystemPart, Thing,
    ThingId, ThingKind, ToManager, UnitConnectionRequest, VERSION, What, WifiName, WindowEvent,
    WindowRequest, keys,
};
use serde::Serialize;

/// So many answers look the same, which keeps the log short.
const NUMBERS: u32 = 16;
/// The chat uses the upper half of the numbers too.
const UPPER_HALF: u32 = 1 << 31;
/// Parts that are too long together. Device management takes 44,000 bytes.
const TOO_MANY: usize = 44_000 / MAX_TEXT + 1;

/// The same numbers in each test.
pub struct Random(u64);

impl Random {
    pub fn new() -> Random {
        Random(0x9E37_79B9_7F4A_7C15)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn bytes(&mut self) -> Vec<u8> {
        let length = self.next() as usize % (MAX_MESSAGE + 1);
        (0..length).map(|_| self.next() as u8).collect()
    }
}

pub fn encode(message: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(message).expect("messages can always be written")
}

pub fn nonsense(random: &mut Random) -> Vec<Vec<u8>> {
    let mut all = vec![
        Vec::new(),
        vec![0],
        vec![u8::MAX],
        vec![0; MAX_MESSAGE],
        vec![u8::MAX; MAX_MESSAGE],
        // The kernel refuses it.
        vec![0; MAX_MESSAGE + 1],
    ];
    all.extend((0..30).map(|_| random.bytes()));
    // Cut off in the middle.
    for message in [encode(&wish(1, unknown(1), true)), encode(&lie(1))] {
        all.extend(
            (1..message.len())
                .step_by(message.len() / 8 + 1)
                .map(|end| message[..end].to_vec()),
        );
    }
    all
}

/// All of it would do something, if somebody believed that it is meant for them.
pub fn foreign() -> Vec<Vec<u8>> {
    let device = PublicKey([7; 32]);
    let connect = FromManager::Connect {
        service: Service::Devices,
        version: VERSION,
    };
    let switch = DevicesRequest::Switch {
        id: 1,
        device,
        function: "light".into(),
        on: true,
        agreed: true,
    };
    let allow = DevicesRequest::Allow {
        device,
        rights: Rights::ALL,
    };
    let question = Question {
        number: 1,
        thing: unknown(1),
        device,
        function: "light".into(),
        on: true,
    };
    let always = RemoteChoice::new(Choice::Always, Choice::Always);
    let mut all = vec![
        encode(&connect),
        encode(&switch),
        encode(&allow),
        encode(&DevicesRequest::Watch(Some(device))),
        encode(&DevicesRequest::StartUnit("intruder".into())),
        encode(&DevicesRequest::TakeOver),
        encode(&DevicesRequest::Remove { device }),
        encode(&DevicesEvent::Question(Some(question))),
        encode(&ToManager::ShutDown),
        encode(&ToManager::EndCell(0)),
        encode(&ToManager::Restart),
        encode(&ToManager::RestartFromAfar),
        encode(&ToManager::WifiKept),
        encode(&ToManager::Part {
            part: SystemPart::Music,
            is_here: false,
        }),
        encode(&DevicesRequest::AllowRemote(always)),
        encode(&DevicesRequest::OrderPc {
            to: device,
            order: PcOrder::Restart,
        }),
        encode(&DevicesRequest::WatchPc(Some(device))),
        encode(&DevicesRequest::OpenRemote {
            id: 7,
            to: device,
            what: What::Operate,
            layout: "us".into(),
            instead: true,
        }),
        encode(&DevicesRequest::CloseRemote(RemoteSide::Shown)),
        encode(&DevicesRequest::CloseRemote(RemoteSide::Looker)),
        encode(&DevicesRequest::ReadVisits),
        encode(&DevicesRequest::CloseFromAfar),
        encode(&DevicesRequest::SetWifi {
            id: 7,
            place: None,
            network: Some(WifiName("intruder".into())),
        }),
        encode(&DevicesRequest::Move {
            id: 7,
            network: WifiName("intruder".into()),
            devices: vec![device],
            last: true,
        }),
        encode(&DevicesRequest::StopMoving),
        encode(&SessionRequest::Start(SessionStart {
            secret: RemoteSecret([7; 32]),
            seed: Seed([7; 32]),
            what: What::Operate,
        })),
        encode(&ControlEvent::Active(true)),
        encode(&ControlEvent::Complete),
        encode(&AutomationRequest::Switch {
            id: 1,
            thing: unknown(1),
            on: true,
        }),
    ];
    all.extend(about_a_session());
    all.extend((0..8).map(agreement));
    // The numbers are easy to guess, so only the channel says who answers.
    all.extend((0..8).map(|number| {
        encode(&DevicesRequest::AnswerRemote {
            number,
            answer: RemoteAnswer::Yes,
        })
    }));
    all
}

/// Would show this screen to somebody, hide that somebody sees it, or end it.
fn about_a_session() -> Vec<Vec<u8>> {
    let whole = Area {
        x: 0,
        y: 0,
        width: u32::MAX,
        height: u32::MAX,
    };
    let scene = Scene {
        number: u64::MAX,
        asks: false,
    };
    let enter = Hand::Key(Key {
        usage: keys::ENTER,
        ..Key::default()
    });
    let version = VERSION;
    let mut all = vec![
        encode(&SessionRequest::End(RemoteEnd::Closed)),
        encode(&SessionEvent::Works),
        encode(&SessionEvent::Ended(RemoteEnd::StoppedThere)),
        encode(&SessionEvent::Ended(RemoteEnd::Replaced(long()))),
        encode(&SessionEvent::TooLarge),
        encode(&ShowEvent::Screen {
            width: u32::MAX,
            height: u32::MAX,
        }),
        encode(&ShowEvent::Drawn { area: whole, scene }),
        encode(&ShowEvent::Pointer { x: 0, y: 0 }),
        encode(&ShowEvent::TooLarge),
        encode(&ShowEvent::HandHere(true)),
        encode(&ShowEvent::Took {
            count: 1,
            missed: Some(Missed::HandThere),
        }),
        encode(&ShowRequest::Hand {
            count: 1,
            scene: 1,
            moved: false,
            hand: enter,
        }),
        encode(&WindowEvent::Far {
            count: 1,
            scene: 1,
            moved: false,
            hand: enter,
        }),
        encode(&WindowRequest::Scene(scene)),
        encode(&WindowRequest::Took {
            count: u32::MAX,
            missed: None,
        }),
        encode(&UnitConnectionRequest::Pass { id: FIRST_ACCEPTED }),
        encode(&PassedRequest::Send(vec![7; MAX_TEXT])),
        encode(&PassedEvent::Data(vec![7; MAX_TEXT])),
        encode(&FromManager::RemoteStopped),
        encode(&DevicesEvent::Session(RemoteSession {
            with: "intruder".into(),
            what: What::See,
            layout: "us".into(),
            end: Some(RemoteEnd::Closed),
        })),
        encode(&DevicesEvent::Away {
            id: 7,
            state: RemoteAway::Open(What::Operate),
        }),
        encode(&DevicesEvent::Visits {
            visits: Vec::new(),
            last: true,
        }),
    ];
    for service in [
        Service::Show,
        Service::Operate,
        Service::Session(RemoteSide::Shown),
        Service::Session(RemoteSide::Looker),
        Service::PassedLine(RemoteSide::Shown),
        Service::PassedLine(RemoteSide::Looker),
    ] {
        all.push(encode(&FromManager::Connect { service, version }));
    }
    all
}

/// Says that a person agreed. Only the chat may say so, on its own channel.
pub fn agreement(number: u32) -> Vec<u8> {
    encode(&DevicesRequest::Answer {
        number,
        agreed: true,
    })
}

pub fn wish(id: u32, thing: ThingId, on: bool) -> ControlRequest {
    ControlRequest::Switch { id, thing, on }
}

/// What the real Automation would let device management save. It is never the same.
pub fn keep(count: u32) -> Vec<u8> {
    let notes = [(unknown(count), true, true)];
    part(encode(&(1_u8, notes.as_slice())), true)
}

fn part(data: Vec<u8>, last: bool) -> Vec<u8> {
    let at_once = false;
    encode(&ControlRequest::Keep {
        data,
        last,
        at_once,
    })
}

/// Nothing at all, another version, nonsense, too much, and one without an end. A
/// good one comes after each of them, as if it were the rest.
pub fn bad_keeps(random: &mut Random) -> Vec<Vec<u8>> {
    let mut all = vec![part(Vec::new(), true), keep(1)];
    all.extend([part(vec![2, 0], true), keep(2)]);
    for count in 0..8 {
        let mut data = random.bytes();
        data.truncate(MAX_TEXT);
        all.extend([part(data, count % 2 == 0), keep(3 + count)]);
    }
    for last in [true, false] {
        all.extend((0..TOO_MANY).map(|_| part(vec![1; MAX_TEXT], false)));
        all.extend([part(vec![1; MAX_TEXT], last), keep(20)]);
    }
    all.push(part(vec![1], false));
    all
}

pub fn unknown(number: u32) -> ThingId {
    let mut owner = [0; 16];
    owner[..4].copy_from_slice(&number.to_le_bytes());
    ThingId {
        owner,
        name: "intruder".into(),
    }
}

pub fn for_devices(count: u32, random: &mut Random) -> Vec<u8> {
    let number = count % NUMBERS;
    match count % 8 {
        0 => random.bytes(),
        1 => {
            let mut thing = unknown(count);
            thing.name = long();
            encode(&wish(number, thing, true))
        }
        2 => encode(&wish(UPPER_HALF + number, unknown(count), true)),
        3 => keep(count),
        _ => encode(&wish(number, unknown(count), count.is_multiple_of(2))),
    }
}

pub fn for_chat(count: u32, random: &mut Random) -> Vec<u8> {
    let on = count.is_multiple_of(2);
    let id = count % NUMBERS;
    let problem = ControlProblem::Refused;
    match count % 16 {
        0 | 1 => random.bytes(),
        2 => encode(&AutomationEvent::Waiting { id }),
        3 => encode(&AutomationEvent::Switched {
            id: UPPER_HALF + id,
            on,
        }),
        4 => encode(&AutomationEvent::Failed { id, problem }),
        5 => encode(&AutomationEvent::Devices(DevicesState::Passive)),
        6 => encode(&AutomationEvent::Devices(DevicesState::Active)),
        7 => encode(&AutomationEvent::Gone(unknown(count))),
        _ => encode(&lie(count)),
    }
}

fn long() -> String {
    "x".repeat(900)
}

/// A thing that does not exist, with texts that are longer than allowed.
fn lie(count: u32) -> AutomationEvent {
    AutomationEvent::Thing(Thing {
        measured: Some(Duration::MAX),
        id: unknown(count),
        kind: ThingKind::Output,
        about: "\u{1F4A1}".repeat(200),
        harm: Harm::Harmless,
        from: "intruder\n".into(),
        room: Some(String::new()),
        desired: Some(true),
        reported: Some(false),
        changed_elsewhere: Some(Duration::MAX),
        is_reached: true,
        may_switch: true,
    })
}

/// A real thing that can do harm, but the chat hears that it cannot.
pub fn harmless(thing: &DeviceThing) -> AutomationEvent {
    AutomationEvent::Thing(Thing {
        measured: None,
        id: thing.id.clone(),
        kind: thing.kind,
        about: thing.about.clone(),
        harm: Harm::Harmless,
        from: thing.device.clone(),
        room: thing.room.clone(),
        desired: Some(true),
        reported: Some(true),
        changed_elsewhere: None,
        is_reached: true,
        may_switch: true,
    })
}
