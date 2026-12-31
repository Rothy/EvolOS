//! Plays many orders of what can happen between two managers and a chat, and looks each time
//! at what has to be true in all of them.

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec,
};
use core::time::Duration;

use evolos_device::PublicKey;
use evolos_protocol::{DeskState, DeviceProblem, DevicesEvent, DevicesRequest, Tag};

use super::{Front, PairedHere, There};
use crate::{
    desk::{FORM, FromDesk, MOST_ASKED, ON_WAY, Taken, ToDesk, id_of_answer, id_of_request},
    device::Device,
    managers_tests::device,
};

const PLAYS: u64 = 400;
const STEPS: usize = 500;
/// More of them than an event window has room for.
const DEVICES: usize = 24;

struct Dice(u64);

impl Dice {
    /// SplitMix64
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % sides as u64) as usize
    }

    fn one_of(&mut self, count: usize) -> bool {
        self.roll(count) == 0
    }
}

/// The manager that keeps the list, as the contract says.
#[derive(Default)]
struct Other {
    /// Each with a name that counts up with each change.
    devices: BTreeMap<usize, u32>,
    stream: Option<u32>,
    /// For the line, whatever stream they are from.
    on_way: u32,
    /// What goes out when there is room.
    news: VecDeque<FromDesk>,
    open: Vec<(u32, DevicesRequest)>,
}

struct Play {
    dice: Dice,
    seed: u64,
    now: Duration,
    front: Front,
    other: Other,
    there: Option<There>,
    lines: u32,
    to_other: VecDeque<ToDesk>,
    to_front: VecDeque<FromDesk>,
    /// The own copy.
    copy: BTreeSet<usize>,
    changes: u32,

    // What the chat knows. A new one knows nothing.
    has_chat: bool,
    state: DeskState,
    names: BTreeMap<[u8; 32], String>,
    next_id: u32,
    waiting: BTreeSet<u32>,
    /// Without a number: how many were asked and not said to be done yet.
    unsaid: usize,

    // About the line.
    arrived: u32,
    heard: u32,
    /// The events that the chat has to get, with their numbers and [`label`].
    unseen: VecDeque<(u32, String)>,
    is_streaming: bool,
    stream: u32,
    asked: BTreeMap<u32, DevicesRequest>,
    /// Those with a number that the other one can still answer.
    open: BTreeSet<u32>,
    /// What `seen` has to be, for each request in order.
    clicks: VecDeque<(DevicesRequest, u32)>,
    paired: BTreeSet<u32>,
}

/// Tells the events apart that the chat has to take in order.
fn label(event: &DevicesEvent) -> String {
    match event {
        DevicesEvent::Device(info) => info.name.clone(),
        DevicesEvent::Removed(key) => format!("without {key}"),
        DevicesEvent::Done { id } | DevicesEvent::Paired { id, .. } => format!("answer {id}"),
        _ => String::new(),
    }
}

fn lamp(at: usize, name: &str) -> DevicesEvent {
    let mut all = Device::new(device(at), name.into(), &[]).show();
    all.remove(0)
}

impl Play {
    fn new(seed: u64) -> Play {
        Play {
            dice: Dice(seed),
            seed,
            now: Duration::from_secs(50),
            front: Front::default(),
            other: Other {
                devices: (0..DEVICES / 2).map(|at| (at, 0)).collect(),
                ..Other::default()
            },
            there: None,
            lines: 0,
            to_other: VecDeque::new(),
            to_front: VecDeque::new(),
            copy: (DEVICES / 4..DEVICES).collect(),
            changes: 0,
            has_chat: false,
            state: DeskState::Here,
            names: BTreeMap::new(),
            next_id: 0,
            waiting: BTreeSet::new(),
            unsaid: 0,
            arrived: 0,
            heard: 0,
            unseen: VecDeque::new(),
            is_streaming: false,
            stream: 0,
            asked: BTreeMap::new(),
            open: BTreeSet::new(),
            clicks: VecDeque::new(),
            paired: BTreeSet::new(),
        }
    }

    fn step(&mut self) {
        match self.dice.roll(40) {
            0..8 => self.ask(),
            8..16 => self.take_one(),
            16..24 => self.front_hears(),
            24..30 => self.other_hears(),
            30..33 => self.other_changes(),
            33 => self.other_answers(),
            34 => self.other_talks_nonsense(),
            35 => self.now += Duration::from_millis(self.dice.roll(4000) as u64),
            36 if self.dice.one_of(4) => self.change_line(),
            37 if self.dice.one_of(4) => self.change_chat(),
            38 if self.dice.one_of(4) => {
                self.next_id += 1;
                let paired = PairedHere {
                    id: self.has_chat.then_some(self.next_id),
                    device: device(self.next_id as usize % DEVICES),
                    name: "Thermometer".into(),
                    is_typed: false,
                    at: Vec::new(),
                    functions: Vec::new(),
                };
                if self.has_chat {
                    self.paired.insert(self.next_id);
                    self.waiting.insert(self.next_id);
                }
                self.front.paired(paired, self.now);
            }
            _ => {}
        }
        if !self.dice.one_of(3) {
            self.go_on();
        }
    }

    // What the person and the chat do.

    fn ask(&mut self) {
        if !self.has_chat {
            return;
        }
        let device = device(self.dice.roll(DEVICES));
        let id = self.next_id + 1;
        let (function, name) = (String::from("light"), String::from("Hall"));
        let mut request = match self.dice.roll(7) {
            0 => DevicesRequest::Read {
                id,
                device,
                function,
            },
            1 | 2 => DevicesRequest::Switch {
                id,
                device,
                function,
                on: true,
                agreed: true,
            },
            3 => DevicesRequest::Describe {
                id,
                device,
                functions: Vec::new(),
            },
            4 => DevicesRequest::Rename { device, name },
            _ => DevicesRequest::Tag {
                device,
                tags: vec![Tag::read("Lab").unwrap()],
            },
        };
        match id_of_request(&mut request) {
            Some(_) => {
                self.next_id = id;
                self.waiting.insert(id);
            }
            None => self.unsaid += 1,
        }
        let seen = self
            .unseen
            .front()
            .map_or(self.arrived, |(next, _)| next - 1);
        let answers = self.front.ask(request.clone());
        if self.state != DeskState::Open {
            assert_eq!(answers.len(), 1, "{}", self.seed);
        }
        if answers.is_empty() {
            self.clicks.push_back((request, seen));
        }
        answers.into_iter().for_each(|event| self.chat(event));
    }

    fn take_one(&mut self) {
        if !self.has_chat {
            return;
        }
        for _ in 0..=self.dice.roll(6) {
            let Some(event) = self.front.next() else {
                return;
            };
            let next = self.unseen.front().map(|(_, label)| label.clone());
            if next == Some(label(&event)) {
                self.unseen.pop_front();
            } else {
                // Each has another name, and none may be left out.
                let is_device = matches!(event, DevicesEvent::Device(_));
                assert!(!is_device, "{} {event:?}, not {next:?}", self.seed);
            }
            self.chat(event);
        }
    }

    fn chat(&mut self, mut event: DevicesEvent) {
        assert!(self.has_chat, "{} {event:?}", self.seed);
        if let Some(id) = id_of_answer(&mut event) {
            let id = *id;
            assert!(self.waiting.remove(&id), "{} {event:?}", self.seed);
            self.paired.remove(&id);
            return;
        }
        match event {
            DevicesEvent::Desk(state) => {
                assert_ne!(self.state, state, "{}", self.seed);
                self.state = state;
            }
            DevicesEvent::Device(info) => {
                self.names.insert(info.key.0, info.name);
            }
            DevicesEvent::Removed(key) => {
                self.names.remove(&key.0);
            }
            DevicesEvent::NotTaken { .. } => self.unsaid -= 1,
            other => panic!("{} {other:?}", self.seed),
        }
    }

    fn change_chat(&mut self) {
        if self.has_chat && self.dice.one_of(2) {
            self.front.chat_lost();
            self.has_chat = false;
        } else {
            self.front.chat_connected();
            self.has_chat = true;
        }
        self.state = self.front.state();
        self.names.clear();
        // It counts from the beginning.
        self.next_id = 0;
        self.waiting.clear();
        self.paired.clear();
        self.unsaid = 0;
        self.end_stream();
        if self.has_chat {
            self.show_copy();
        }
    }

    fn show_copy(&mut self) {
        for at in self.copy.clone() {
            let event = lamp(at, "Copy");
            if self.front.lets_through(&event) {
                self.front.told(&event);
                self.chat(event);
            }
        }
    }

    fn end_stream(&mut self) {
        self.is_streaming = false;
        self.unseen.clear();
        self.asked.clear();
        self.open.clear();
        self.clicks.clear();
    }

    // The front.

    fn go_on(&mut self) {
        let was_open = self.front.state();
        let turn = self.front.go_on(self.there, self.now);
        assert!(!turn.shows_copy || self.has_chat);
        if self.there.is_none() {
            for new in turn.add_here {
                if let Some(id) = new.id {
                    assert!(self.waiting.remove(&id), "{}", self.seed);
                    self.paired.remove(&id);
                }
            }
        }
        turn.chat.into_iter().for_each(|event| self.chat(event));
        for message in turn.messages {
            self.says(message);
        }
        if turn.shows_copy {
            assert_ne!(was_open, self.front.state());
            self.show_copy();
        }
    }

    /// Something leaves the front.
    fn says(&mut self, message: ToDesk) {
        match &message {
            ToDesk::Open { stream } => {
                assert!(self.has_chat && *stream > self.stream, "{}", self.seed);
                self.end_stream();
                (self.stream, self.is_streaming) = (*stream, true);
            }
            ToDesk::Ask {
                stream,
                number,
                seen,
                request,
            } => {
                assert_eq!((*stream, self.state), (self.stream, DeskState::Open));
                let click = self.clicks.pop_front();
                let expected = Some((request.clone(), *seen));
                assert_eq!(click, expected, "{}", self.seed);
                let mut request = request.clone();
                self.open.extend(id_of_request(&mut request).copied());
                let old = self.asked.insert(*number, request);
                assert!(old.is_none() && self.asked.len() <= MOST_ASKED);
            }
            ToDesk::Heard { count } => {
                self.heard += u32::from(*count);
                assert!(self.heard <= self.arrived, "{}", self.seed);
            }
            ToDesk::AtCable { .. } => panic!("nobody said it"),
            ToDesk::Paired { stream, .. } => assert_eq!(*stream, self.stream),
        }
        assert!(self.there.is_some_and(|there| there.line.is_some()));
        self.to_other.push_back(message);
    }

    fn front_hears(&mut self) {
        for _ in 0..=self.dice.roll(12) {
            let Some(message) = self.to_front.pop_front() else {
                return;
            };
            self.front_hears_one(message);
        }
    }

    fn front_hears_one(&mut self, message: FromDesk) {
        let Some(There {
            key,
            line: Some(line),
        }) = self.there
        else {
            panic!("there is no line");
        };
        match &message {
            FromDesk::Event { stream, event, .. } => {
                self.arrived += 1;
                let is_now = self.is_streaming && *stream == self.stream;
                let is_wanted = match &**event {
                    DevicesEvent::Device(_) | DevicesEvent::Removed(_) => true,
                    DevicesEvent::Done { id } => is_now && self.open.remove(id),
                    DevicesEvent::Paired { id, .. } => is_now && self.paired.remove(id),
                    _ => false,
                };
                if is_now && is_wanted {
                    self.unseen.push_back((self.arrived, label(event)));
                }
            }
            FromDesk::Took {
                stream,
                number,
                result,
            } if self.is_streaming && *stream == self.stream => {
                let mut request = self.asked.remove(number).unwrap();
                match id_of_request(&mut request) {
                    Some(id) if *result != Taken::Yes => {
                        self.open.remove(id);
                    }
                    None if *result == Taken::Yes => self.unsaid -= 1,
                    _ => {}
                }
            }
            _ => {}
        }
        self.front.receive(message, key, line, self.now);
    }

    // The other manager.

    fn other_hears(&mut self) {
        for _ in 0..=self.dice.roll(6) {
            let Some(message) = self.to_other.pop_front() else {
                break;
            };
            self.other_hears_one(message);
        }
        self.other_goes_on();
    }

    fn other_hears_one(&mut self, message: ToDesk) {
        match message {
            ToDesk::Open { stream } => {
                self.other.news.clear();
                self.other.open.clear();
                self.other.stream = Some(stream);
                for (at, name) in self.other.devices.clone() {
                    self.other_says(lamp(at, &format!("{at}-{name}")));
                }
                self.other.news.push_back(FromDesk::Complete { stream });
            }
            ToDesk::Heard { count } => {
                let left = self.other.on_way.checked_sub(count.into());
                self.other.on_way = left.expect("it never sent so many");
            }
            ToDesk::Ask {
                stream,
                number,
                request,
                ..
            } if Some(stream) == self.other.stream => self.other_does(stream, number, request),
            ToDesk::Paired {
                stream, id, device, ..
            } if Some(stream) == self.other.stream && !self.dice.one_of(3) => {
                self.other_says(DevicesEvent::Paired { id, device });
            }
            _ => {}
        }
    }

    fn other_does(&mut self, stream: u32, number: u32, mut request: DevicesRequest) {
        let tagged = match &request {
            DevicesRequest::Tag { device: key, .. } => (0..DEVICES).find(|at| device(*at) == *key),
            _ => None,
        };
        let is_unknown = tagged.is_some_and(|at| !self.other.devices.contains_key(&at));
        let result = match is_unknown || self.dice.one_of(4) {
            true => Taken::No(DeviceProblem::Busy),
            false => Taken::Yes,
        };
        let is_done = result == Taken::Yes;
        // Its first word needs no room.
        self.to_front.push_back(FromDesk::Took {
            stream,
            number,
            result,
        });
        if !is_done {
            return;
        }
        if let Some(at) = tagged {
            self.change(at, true);
        }
        if let Some(id) = id_of_request(&mut request).copied() {
            self.other.open.push((id, request));
        }
    }

    /// A device is new, has another name, or is gone.
    fn change(&mut self, at: usize, is_there: bool) {
        self.changes += 1;
        if is_there {
            self.other.devices.insert(at, self.changes);
            self.other_says(lamp(at, &format!("{at}-{}", self.changes)));
        } else if self.other.devices.remove(&at).is_some() {
            self.other_says(DevicesEvent::Removed(device(at)));
        }
    }

    fn other_changes(&mut self) {
        let at = self.dice.roll(DEVICES);
        let is_there = !self.dice.one_of(3);
        self.change(at, is_there);
        self.other_goes_on();
    }

    fn other_answers(&mut self) {
        while let Some((id, _)) = self.other.open.pop() {
            self.other_says(DevicesEvent::Done { id });
        }
        self.other_goes_on();
    }

    /// Everything here has to disappear without a trace.
    fn other_talks_nonsense(&mut self) {
        let event = match self.dice.roll(3) {
            0 => DevicesEvent::AskState,
            1 => DevicesEvent::Done { id: 1 << 20 },
            _ => DevicesEvent::KeepsWifi("\n".into()),
        };
        self.other_says(event);
        self.other_goes_on();
    }

    fn other_says(&mut self, event: DevicesEvent) {
        if let Some(stream) = self.other.stream {
            self.other.news.push_back(FromDesk::Event {
                stream,
                sent: Duration::ZERO,
                event: event.into(),
            });
        }
    }

    fn other_goes_on(&mut self) {
        while let Some(message) = self.other.news.front() {
            if let FromDesk::Event { .. } = message {
                if self.other.on_way == ON_WAY.into() {
                    return;
                }
                self.other.on_way += 1;
            }
            self.to_front.extend(self.other.news.pop_front());
        }
    }

    // The line and the role.

    fn change_line(&mut self) {
        self.end_stream();
        // What was on its way is gone.
        self.to_front.clear();
        self.to_other.clear();
        let devices = core::mem::take(&mut self.other.devices);
        self.other = Other {
            devices,
            ..Other::default()
        };
        let key = PublicKey([200 + self.dice.roll(2) as u8; 32]);
        match self.dice.roll(5) {
            0 => self.there = None,
            1 | 2 => self.there = Some(There { key, line: None }),
            _ => self.connect(key),
        }
        self.go_on();
    }

    fn end_line(&mut self) {
        self.end_stream();
        self.to_front.clear();
        self.to_other.clear();
        self.other.stream = None;
        let there = self.there.map(|there| There {
            line: None,
            ..there
        });
        self.there = there;
        self.go_on();
    }

    fn connect(&mut self, key: PublicKey) {
        self.lines += 1;
        let line = Some(self.lines);
        self.there = Some(There { key, line });
        (self.arrived, self.heard) = (0, 0);
        self.to_front.push_back(FromDesk::Here { form: FORM });
        if self.dice.one_of(2) {
            self.front_hears_one(FromDesk::Here { form: FORM });
        }
    }

    /// Everything comes to an end.
    fn settle(&mut self) {
        for _ in 0..400 {
            while let Some(message) = self.to_front.pop_front() {
                self.front_hears_one(message);
            }
            while let Some(message) = self.to_other.pop_front() {
                self.other_hears_one(message);
            }
            self.other_answers();
            if self.has_chat {
                self.take_one();
            }
            self.go_on();
        }
    }
}

#[test]
fn whatever_the_order_each_request_and_each_event_counts_once() {
    let mut opened = 0;
    for seed in 0..PLAYS {
        let mut play = Play::new(seed);
        play.change_chat();
        play.connect(PublicKey([200; 32]));
        for _ in 0..STEPS {
            play.step();
        }
        if !play.has_chat {
            play.change_chat();
        }
        // With the line that is there, or at the end of the last one.
        play.settle();
        let has_line = play.there.is_some_and(|there| there.line.is_some());
        if has_line {
            opened += 1;
            assert_eq!(play.state, DeskState::Open, "{seed}");
            assert_eq!(play.heard, play.arrived, "{seed}");
            assert_eq!(play.other.on_way, 0, "{seed}");
            let name = |(at, name): (&usize, &u32)| (device(*at).0, format!("{at}-{name}"));
            let expected: BTreeMap<_, _> = play.other.devices.iter().map(name).collect();
            assert_eq!(play.names, expected, "{seed}");
            // Nothing is still on its way as far as the front knows.
            for at in play.other.devices.keys() {
                let device = device(*at);
                let tags = Vec::new();
                let answers = play.front.ask(DevicesRequest::Tag { device, tags });
                assert_eq!(answers, [], "{seed}");
                play.unsaid += 1;
            }
            play.end_line();
        }
        play.now += Duration::from_secs(200);
        play.settle();
        assert!(play.waiting.is_empty(), "{seed}: {:?}", play.waiting);
        assert_eq!(play.unsaid, 0, "{seed}");

        play.there = None;
        play.go_on();
        play.go_on();
        let copy = play.copy.iter().map(|at| device(*at).0);
        assert!(
            play.names.keys().copied().eq(copy.collect::<BTreeSet<_>>()),
            "{seed}"
        );
    }
    assert!(opened > PLAYS / 4, "{opened}");
}
