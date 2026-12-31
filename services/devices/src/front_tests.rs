//! What a person sees and what becomes of their wishes while another manager keeps the list.

use alloc::{collections::BTreeSet, vec};
use core::time::Duration;

use evolos_device::{Function, PublicKey, Rights};
use evolos_protocol::{
    DeskState, DeviceProblem, DeviceWifi, DevicesEvent, DevicesRequest, FROM_ANOTHER_PC,
    FunctionInfo, Introduction, IntroductionInfo, IntroductionState, MAX_DEVICES, MoveState,
    PairingProblem, Said, Tag,
};

use crate::{
    desk::{Carry, FORM, FromDesk, MOST_ASKED, ON_WAY, Taken, ToDesk, carry, way},
    device::Device,
    front::{Front, PairedHere, There, Turn, is_of_copy},
    managers_tests::device,
    tests::output,
};

const STUDY: PublicKey = PublicKey([200; 32]);
const SECOND: Duration = Duration::from_secs(1);

/// A chat with its front. The test says what the other manager says.
struct Desk {
    front: Front,
    there: Option<There>,
    now: Duration,
    /// What the list here has.
    copy: Vec<DevicesEvent>,
    /// What the chat has heard.
    chat: Vec<DevicesEvent>,
    sent: Vec<ToDesk>,
    stream: u32,
}

impl Desk {
    fn new(copy: Vec<DevicesEvent>) -> Desk {
        let mut desk = Desk {
            front: Front::default(),
            there: None,
            now: Duration::from_secs(1000),
            copy,
            chat: Vec::new(),
            sent: Vec::new(),
            stream: 0,
        };
        desk.connect_chat();
        desk
    }

    /// With the line 1, and the other one speaks.
    fn asking(copy: Vec<DevicesEvent>) -> Desk {
        let mut desk = Desk::new(copy);
        desk.line(Some(1));
        desk.hear(FromDesk::Here { form: FORM });
        desk.go_on();
        assert_eq!(desk.front.state(), DeskState::Asking);
        desk
    }

    /// The chat knows everything that the other one has.
    fn open(all: Vec<DevicesEvent>) -> Desk {
        let mut desk = Desk::asking(Vec::new());
        desk.say_all(all);
        assert_eq!(desk.front.state(), DeskState::Open);
        desk.chat.clear();
        desk.sent.clear();
        desk
    }

    fn say_all(&mut self, all: Vec<DevicesEvent>) {
        for event in all {
            self.event(event);
            self.take();
        }
        self.complete();
        self.take();
        self.go_on();
    }

    fn connect_chat(&mut self) {
        self.front.chat_connected();
        self.chat.clear();
        self.show_copy();
        self.go_on();
    }

    fn show_copy(&mut self) {
        for event in self.copy.clone() {
            self.tell(event);
        }
    }

    /// Something of the list here.
    fn tell(&mut self, event: DevicesEvent) {
        if self.front.lets_through(&event) {
            self.front.told(&event);
            self.chat.push(event);
        }
    }

    fn line(&mut self, line: Option<u32>) {
        self.there = Some(There { key: STUDY, line });
        self.go_on();
    }

    fn go_on(&mut self) {
        let Turn {
            messages,
            chat,
            shows_copy,
            ..
        } = self.front.go_on(self.there, self.now);
        for message in &messages {
            if let ToDesk::Open { stream } = message {
                self.stream = *stream;
            }
        }
        self.sent.extend(messages);
        self.chat.extend(chat);
        if shows_copy {
            self.show_copy();
            assert_eq!(self.front.deadline(), Some(Duration::ZERO));
            self.go_on();
        }
    }

    fn pass(&mut self, time: Duration) {
        self.now += time;
        self.go_on();
    }

    fn hear(&mut self, message: FromDesk) {
        let line = self.there.and_then(|there| there.line).unwrap();
        self.front.receive(message, STUDY, line, self.now);
    }

    fn event(&mut self, event: DevicesEvent) {
        self.hear(FromDesk::Event {
            stream: self.stream,
            sent: Duration::from_secs(5),
            event: event.into(),
        });
    }

    fn complete(&mut self) {
        let stream = self.stream;
        self.hear(FromDesk::Complete { stream });
    }

    fn took(&mut self, number: u32, result: Taken) {
        let stream = self.stream;
        self.hear(FromDesk::Took {
            stream,
            number,
            result,
        });
    }

    /// The chat reads everything.
    fn take(&mut self) {
        while let Some(event) = self.front.next() {
            self.chat.push(event);
        }
    }

    fn ask(&mut self, request: DevicesRequest) {
        assert_eq!(way(&request), crate::desk::Way::Desk);
        self.chat.extend(self.front.ask(request));
        self.go_on();
    }

    /// What left since the last look, as number and seen.
    fn asked(&mut self) -> Vec<(u32, u32, DevicesRequest)> {
        let sent = core::mem::take(&mut self.sent).into_iter();
        let ask = |message| match message {
            ToDesk::Ask {
                number,
                seen,
                request,
                stream,
            } => {
                assert_eq!(stream, self.stream);
                Some((number, seen, request))
            }
            _ => None,
        };
        sent.filter_map(ask).collect()
    }

    fn heard(&self) -> u32 {
        let heard = |message: &ToDesk| match message {
            ToDesk::Heard { count } => u32::from(*count),
            _ => 0,
        };
        self.sent.iter().map(heard).sum()
    }

    fn news(&mut self) -> Vec<DevicesEvent> {
        core::mem::take(&mut self.chat)
    }
}

fn lamp(at: usize) -> DevicesEvent {
    let mut all = Device::new(device(at), format!("Lamp {at}"), &[]).show();
    all.remove(0)
}

/// With so many functions behind it.
fn block(at: usize, functions: u8) -> Vec<DevicesEvent> {
    let mut first = lamp(at);
    if let DevicesEvent::Device(info) = &mut first {
        info.functions = functions;
    }
    let function = |index| DevicesEvent::Function {
        device: device(at),
        index,
        function: FunctionInfo {
            function: output("light", index),
            said: Said::default(),
            on: None,
        },
    };
    let more = (0..functions).map(function);
    [first].into_iter().chain(more).collect()
}

fn introduced(asks: usize, acts: usize) -> DevicesEvent {
    DevicesEvent::Introduced(IntroductionInfo {
        introduction: introduction(asks, acts),
        state: IntroductionState::Known,
    })
}

fn introduction(asks: usize, acts: usize) -> Introduction {
    Introduction {
        asks: device(asks),
        name: "lamp".into(),
        acts: device(acts),
        function: "light".into(),
    }
}

fn read(id: u32) -> DevicesRequest {
    DevicesRequest::Read {
        id,
        device: device(0),
        function: "light".into(),
    }
}

fn switch(id: u32) -> DevicesRequest {
    DevicesRequest::Switch {
        id,
        device: device(0),
        function: "light".into(),
        on: true,
        agreed: true,
    }
}

fn describe(id: u32) -> DevicesRequest {
    DevicesRequest::Describe {
        id,
        device: device(0),
        functions: Vec::<Function>::new(),
    }
}

fn introduce(id: u32) -> DevicesRequest {
    let introduction = introduction(0, 1);
    DevicesRequest::Introduce { id, introduction }
}

fn tag(at: usize, tag: &str) -> DevicesRequest {
    DevicesRequest::Tag {
        device: device(at),
        tags: vec![Tag::read(tag).unwrap()],
    }
}

fn allow(at: usize) -> DevicesRequest {
    DevicesRequest::Allow {
        device: device(at),
        rights: Rights::default(),
    }
}

fn say(at: usize) -> DevicesRequest {
    DevicesRequest::Say {
        device: device(at),
        function: "light".into(),
        said: Said::default(),
    }
}

fn folders() -> DevicesRequest {
    DevicesRequest::Folders(vec!["Room".into()])
}

fn failed(id: u32, problem: DeviceProblem) -> DevicesEvent {
    DevicesEvent::Failed { id, problem }
}

fn not_introduced(id: u32, problem: DeviceProblem) -> DevicesEvent {
    DevicesEvent::NotIntroduced {
        id,
        device: None,
        problem,
    }
}

fn not_taken(at: Option<usize>, problem: DeviceProblem) -> DevicesEvent {
    DevicesEvent::NotTaken {
        device: at.map(device),
        problem,
    }
}

fn paired(id: Option<u32>, at: usize) -> PairedHere {
    PairedHere {
        id,
        device: device(at),
        name: "Thermometer".into(),
        is_typed: true,
        at: Vec::new(),
        functions: Vec::new(),
    }
}

/// Which devices and introductions the chat has after all of this.
fn has(chat: &[DevicesEvent]) -> (BTreeSet<[u8; 32]>, usize) {
    let mut devices = BTreeSet::new();
    let mut introductions = Vec::new();
    for event in chat {
        match event {
            DevicesEvent::Device(info) => {
                devices.insert(info.key.0);
            }
            DevicesEvent::Removed(key) => {
                devices.remove(&key.0);
            }
            DevicesEvent::Introduced(info) => introductions.push(info.introduction.clone()),
            DevicesEvent::IntroductionEnded(ended) => introductions.retain(|one| one != ended),
            _ => {}
        }
    }
    (devices, introductions.len())
}

fn keys(all: &[usize]) -> BTreeSet<[u8; 32]> {
    all.iter().map(|at| device(*at).0).collect()
}

/// One of each kind of event, with nothing in it.
fn every_event() -> Vec<DevicesEvent> {
    let event = |kind| {
        let mut bytes = [0; 600];
        bytes[0] = kind;
        postcard::take_from_bytes(&bytes)
            .ok()
            .map(|(event, _)| event)
    };
    (0..=u8::MAX).map_while(event).collect()
}

#[test]
fn without_another_manager_the_chat_sees_its_own_list() {
    let mut front = Front::default();
    front.chat_connected();
    for second in 0..60 {
        let turn = front.go_on(None, Duration::from_secs(second));
        assert!(turn.messages.is_empty() && turn.chat.is_empty(), "{turn:?}");
        assert!(!turn.shows_copy && turn.add_here.is_empty(), "{turn:?}");
        assert_eq!(front.state(), DeskState::Here);
        assert!(front.lets_through(&DevicesEvent::Folders(Vec::new())));
        assert_eq!((front.next(), front.deadline()), (None, None));
    }
}

/// While another manager speaks, nobody else tells the chat any of the second ones.
#[test]
fn only_the_list_and_the_pages_can_be_held_back() {
    let device = PublicKey([1; 32]);
    let dots = Vec::new();
    let mut open = Desk::open(Vec::new());
    for event in [
        DevicesEvent::Folders(Vec::new()),
        DevicesEvent::Removed(device),
        DevicesEvent::Picture {
            device,
            width: 1,
            height: 1,
            start: 0,
            dots,
        },
    ] {
        assert!(is_of_copy(&event), "{event:?}");
        assert!(!open.front.lets_through(&event), "{event:?}");
    }
    let (id, problem) = (1, DeviceProblem::Passive);
    for event in [
        DevicesEvent::Question(None),
        DevicesEvent::Failed { id, problem },
        DevicesEvent::Unit(None),
        DevicesEvent::KeepsWifi("Lamp".into()),
        DevicesEvent::Paired { id, device },
        DevicesEvent::NotPaired {
            id,
            problem: PairingProblem::Away,
        },
    ] {
        assert!(!is_of_copy(&event), "{event:?}");
        assert!(Front::default().lets_through(&event), "{event:?}");
        assert!(open.front.lets_through(&event), "{event:?}");
    }
    // The seconds after it belong to it, and a new chat needs everything.
    let folders = DevicesEvent::Folders(Vec::new());
    open.line(None);
    assert!(!open.front.lets_through(&folders));
    open.pass(10 * SECOND);
    assert!(open.front.lets_through(&folders));
    open.line(Some(2));
    assert!(open.front.lets_through(&folders));
    open.hear(FromDesk::Here { form: FORM });
    open.go_on();
    assert!(!open.front.lets_through(&folders));
    open.front.chat_connected();
    assert!(open.front.lets_through(&folders));
    open.go_on();
    assert!(!open.front.lets_through(&folders));
}

#[test]
fn a_line_that_is_gone_for_some_seconds_leaves_the_page_as_it_is() {
    let mut desk = Desk::open(vec![lamp(1)]);
    desk.line(None);
    assert_eq!(desk.news(), [DevicesEvent::Desk(DeskState::Asking)]);
    let begun = desk.now;
    assert_eq!(desk.front.deadline(), Some(begun + 10 * SECOND));
    for _ in 0..9 {
        desk.pass(SECOND);
        assert_eq!(
            (desk.front.state(), desk.news()),
            (DeskState::Asking, vec![])
        );
    }
    desk.ask(switch(1));
    assert_eq!(desk.news(), [failed(1, DeviceProblem::NotReached)]);
    // Another one that has no line either gets its own ten seconds.
    let key = PublicKey([201; 32]);
    desk.there = Some(There { key, line: None });
    desk.pass(Duration::ZERO);
    desk.pass(9 * SECOND);
    assert_eq!(desk.news(), []);
    desk.pass(SECOND);
    assert_eq!(desk.front.state(), DeskState::Away);
    assert_eq!(
        desk.news(),
        [
            DevicesEvent::Desk(DeskState::Away),
            DevicesEvent::Removed(device(1)),
        ]
    );
    assert_eq!(desk.front.deadline(), None);
    desk.line(None);
    desk.pass(60 * SECOND);
    assert_eq!((desk.front.state(), desk.news()), (DeskState::Away, vec![]));
}

#[test]
fn a_silent_manager_counts_as_older_until_it_speaks() {
    let mut desk = Desk::new(vec![lamp(1)]);
    desk.line(None);
    desk.pass(9 * SECOND);
    // Its time begins with the line.
    desk.line(Some(1));
    desk.pass(5 * SECOND);
    assert_eq!(desk.front.state(), DeskState::Asking);
    assert_eq!(desk.front.deadline(), Some(desk.now + 5 * SECOND));
    desk.pass(5 * SECOND);
    assert_eq!(desk.front.state(), DeskState::Older);
    assert_eq!(desk.front.deadline(), None);
    assert_eq!(desk.sent, [], "it would not understand a word");
    desk.news();
    desk.hear(FromDesk::Here { form: FORM });
    assert_eq!(desk.front.deadline(), Some(Duration::ZERO));
    desk.go_on();
    assert_eq!(desk.news(), [DevicesEvent::Desk(DeskState::Asking)]);
    assert_eq!(desk.sent, [ToDesk::Open { stream: 1 }]);
    desk.say_all(vec![lamp(1)]);
    assert_eq!(desk.front.state(), DeskState::Open);
    // The line stands for hours without a word.
    desk.pass(10_000 * SECOND);
    assert_eq!(desk.front.state(), DeskState::Open);
}

#[test]
fn a_manager_with_another_form_gets_no_word() {
    for (form, state) in [
        (FORM - 1, DeskState::Older),
        (FORM + 1, DeskState::Newer),
        (u16::MAX, DeskState::Newer),
    ] {
        let mut desk = Desk::new(vec![lamp(1)]);
        desk.line(Some(1));
        desk.news();
        desk.hear(FromDesk::Here { form });
        desk.go_on();
        assert_eq!(desk.front.state(), state);
        let expected = [DevicesEvent::Desk(state), lamp(1)];
        assert_eq!(desk.news(), expected);
        desk.event(lamp(2));
        desk.front.unreadable(STUDY, 1);
        // It says it once on a line.
        desk.hear(FromDesk::Here { form: FORM });
        desk.ask(tag(1, "Lab"));
        desk.pass(100 * SECOND);
        desk.take();
        let expected = [not_taken(Some(1), DeviceProblem::NotReached)];
        assert_eq!(desk.news(), expected);
        assert_eq!((desk.front.state(), &desk.sent[..]), (state, &[][..]));
        desk.line(None);
        assert_eq!(desk.news(), [DevicesEvent::Desk(DeskState::Asking)]);
        // It was updated.
        desk.line(Some(2));
        desk.hear(FromDesk::Here { form: FORM });
        desk.go_on();
        assert_eq!(desk.sent, [ToDesk::Open { stream: 1 }]);
    }
}

/// `Here` can arrive in one piece with the list that names who says it.
#[test]
fn a_word_before_the_line_is_known_counts() {
    let mut desk = Desk::open(vec![lamp(1)]);
    desk.ask(switch(1));
    desk.event(lamp(2));
    let (key, line) = (PublicKey([201; 32]), 2);
    let here = FromDesk::Here { form: FORM };
    desk.front.receive(here, key, line, desk.now);
    // It came on the other line, so it does not count on this one.
    assert_eq!(desk.front.next(), Some(lamp(2)));
    assert_eq!(desk.front.ask(switch(2)), []);
    let line = Some(line);
    desk.there = Some(There { key, line });
    desk.sent.clear();
    desk.news();
    desk.go_on();
    assert_eq!(desk.sent, [ToDesk::Open { stream: 2 }]);
    let expected = [
        DevicesEvent::Desk(DeskState::Asking),
        failed(1, DeviceProblem::LineEnded),
        failed(2, DeviceProblem::NotReached),
    ];
    assert_eq!(desk.news(), expected);
}

#[test]
fn something_that_cannot_be_read_ends_the_visit() {
    let mut desk = Desk::open(vec![lamp(1)]);
    desk.ask(switch(1));
    desk.front.unreadable(PublicKey([9; 32]), 1);
    desk.front.unreadable(STUDY, 7);
    desk.go_on();
    assert_eq!(desk.front.state(), DeskState::Open);
    desk.front.unreadable(STUDY, 1);
    desk.event(DevicesEvent::State { id: 1, on: true });
    desk.go_on();
    let expected = [
        failed(1, DeviceProblem::LineEnded),
        DevicesEvent::Desk(DeskState::Newer),
        DevicesEvent::Removed(device(1)),
    ];
    assert_eq!(desk.news(), expected);
}

/// Whatever happens to the line, a dialog that waits gets one answer.
#[test]
fn each_number_gets_one_answer_wherever_the_line_ends() {
    use DeviceProblem::{LineEnded, NotReached};
    let answer = |id| DevicesEvent::Done { id };
    // Not sent, sent, taken, answered, and the chat has it.
    for step in 0..5 {
        for at_once in [false, true] {
            let mut desk = Desk::open(vec![lamp(0)]);
            let requests = [read(1), switch(2), introduce(3), describe(4)];
            for request in requests {
                assert_eq!(desk.front.ask(request), []);
            }
            if step > 0 {
                desk.go_on();
                assert_eq!(desk.asked().len(), 4);
            }
            if step > 1 {
                (1..=4).for_each(|number| desk.took(number, Taken::Yes));
            }
            if step > 2 {
                (1..=4).for_each(|id| desk.event(answer(id)));
            }
            if step > 3 {
                desk.take();
            }
            if at_once {
                desk.there = None;
                desk.go_on();
            } else {
                desk.line(None);
            }
            // Too late.
            if let Some(There { line: None, .. }) = desk.there {
                let (now, stream) = (desk.now, desk.stream);
                let event = Box::new(answer(2));
                let sent = now;
                let late = FromDesk::Event {
                    stream,
                    sent,
                    event,
                };
                desk.front.receive(late, STUDY, 1, now);
            }
            desk.take();
            desk.pass(20 * SECOND);
            desk.take();
            let mut news = desk.news();
            news.retain(|event| carry(event) == Carry::Answer);
            let unknown = if step == 0 { NotReached } else { LineEnded };
            let expected = match step {
                0..3 => [
                    failed(1, NotReached),
                    failed(2, unknown.clone()),
                    not_introduced(3, unknown.clone()),
                    failed(4, unknown),
                ],
                _ => [1, 2, 3, 4].map(answer),
            };
            assert_eq!(news, expected, "{step} {at_once}");
        }
    }
}

#[test]
fn a_no_is_the_answer() {
    let mut desk = Desk::open(vec![lamp(0)]);
    let problem = || DeviceProblem::ChangedMeanwhile;
    for request in [switch(1), introduce(2), tag(0, "Lab"), folders()] {
        desk.ask(request);
    }
    desk.ask(DevicesRequest::Watch(Some(device(0))));
    (1..=5).for_each(|number| desk.took(number, Taken::No(problem())));
    // Neither a second word nor an answer counts.
    (1..=5).for_each(|number| desk.took(number, Taken::Yes));
    desk.event(DevicesEvent::Done { id: 1 });
    desk.take();
    let expected = [
        failed(1, problem()),
        not_introduced(2, problem()),
        not_taken(Some(0), problem()),
        not_taken(None, problem()),
    ];
    assert_eq!(desk.news(), expected);
    // Nothing of it is on its way any more.
    desk.ask(tag(0, "Lab"));
    assert_eq!(desk.news(), []);
    desk.line(None);
    assert_eq!(desk.news().len(), 2);
}

#[test]
fn a_new_chat_hears_nothing_that_the_last_one_wanted() {
    let mut desk = Desk::open(vec![lamp(0)]);
    desk.ask(switch(1));
    desk.ask(switch(2));
    desk.took(1, Taken::Yes);
    desk.event(DevicesEvent::State { id: 1, on: true });
    desk.event(lamp(1));
    let old = desk.stream;
    desk.front.chat_lost();
    assert_eq!(desk.front.state(), DeskState::Asking);
    desk.go_on();
    assert_eq!(desk.news(), [], "there is no chat");
    assert_eq!(desk.heard(), 2);
    desk.connect_chat();
    assert_eq!(desk.stream, old + 1);
    desk.sent.clear();
    // From the old stream, on the same line.
    let late = |event: DevicesEvent| FromDesk::Event {
        stream: old,
        sent: Duration::ZERO,
        event: event.into(),
    };
    desk.hear(late(DevicesEvent::State { id: 2, on: true }));
    desk.hear(late(lamp(7)));
    desk.hear(FromDesk::Complete { stream: old });
    desk.take();
    desk.go_on();
    assert_eq!((desk.heard(), desk.front.state()), (2, DeskState::Asking));
    assert_eq!(desk.news(), []);
    desk.say_all(vec![lamp(0)]);
    desk.news();
    // The same number, and still no answer for the old one.
    desk.asked();
    desk.ask(switch(2));
    let (number, seen, _) = desk.asked().remove(0);
    assert_eq!((number, seen), (3, 6), "every event of the line counts");
    let stream = old;
    let result = Taken::No(DeviceProblem::Busy);
    desk.hear(FromDesk::Took {
        stream,
        number,
        result,
    });
    desk.hear(late(DevicesEvent::State { id: 2, on: true }));
    desk.take();
    assert_eq!(desk.news(), []);
    desk.took(3, Taken::Yes);
    desk.event(DevicesEvent::State { id: 2, on: false });
    desk.take();
    assert_eq!(desk.news(), [DevicesEvent::State { id: 2, on: false }]);
}

/// The chat is slower than the line.
#[test]
fn nothing_that_was_named_is_taken_back() {
    let mut desk = Desk::asking(vec![lamp(1), lamp(2), lamp(9), introduced(1, 9)]);
    desk.news();
    for event in [lamp(1), lamp(2), lamp(3), introduced(1, 2)] {
        desk.event(event);
    }
    desk.complete();
    desk.complete();
    desk.event(lamp(4));
    desk.go_on();
    assert_eq!(
        (desk.news(), desk.front.state()),
        (vec![], DeskState::Asking)
    );
    let mut next = || desk.front.next().unwrap();
    let first = [next(), next(), next(), next()];
    assert_eq!(first, [lamp(1), lamp(2), lamp(3), introduced(1, 2)]);
    // What it did not name goes.
    assert_eq!(next(), DevicesEvent::Removed(device(9)));
    let ended = DevicesEvent::IntroductionEnded(introduction(1, 9));
    assert_eq!(next(), ended);
    assert_eq!(next(), DevicesEvent::Desk(DeskState::Open));
    assert_eq!(next(), lamp(4));
    assert_eq!(desk.front.next(), None);
    assert_eq!(desk.front.state(), DeskState::Open);
}

#[test]
fn the_copy_takes_back_what_only_the_other_one_had() {
    let copy = vec![lamp(1), lamp(2), introduced(1, 2)];
    let mut desk = Desk::asking(copy.clone());
    // The other one has removed 2 and added 3.
    desk.say_all(vec![lamp(1), lamp(3), introduced(1, 3)]);
    assert_eq!(has(&desk.chat), (keys(&[1, 3]), 1));
    // The copy hears of that as well, and then of 4.
    desk.copy = vec![lamp(1), lamp(4), introduced(1, 4)];
    desk.tell(lamp(4));
    assert_eq!(has(&desk.chat), (keys(&[1, 3]), 1));
    desk.ask(read(1));
    desk.took(1, Taken::Yes);
    desk.event(DevicesEvent::State { id: 1, on: true });
    desk.event(lamp(5));
    desk.line(None);
    // An answer that is there stays, and the news goes.
    let before = desk.chat.clone();
    desk.news();
    desk.pass(10 * SECOND);
    let expected = [
        DevicesEvent::State { id: 1, on: true },
        DevicesEvent::Desk(DeskState::Away),
        lamp(1),
        lamp(4),
        introduced(1, 4),
        DevicesEvent::Removed(device(3)),
        DevicesEvent::IntroductionEnded(introduction(1, 3)),
    ];
    assert_eq!(desk.chat, expected);
    let all = [before, desk.news()].concat();
    assert_eq!(has(&all), (keys(&[1, 4]), 1));
    desk.take();
    assert_eq!(desk.news(), []);

    // This computer keeps the list by now.
    let mut desk = Desk::asking(copy.clone());
    desk.say_all(vec![lamp(3)]);
    desk.ask(switch(1));
    desk.there = None;
    desk.chat.retain(|event| carry(event) != Carry::Answer);
    desk.go_on();
    assert_eq!(desk.front.state(), DeskState::Here);
    assert_eq!(has(&desk.chat), (keys(&[1, 2]), 1));
    let answers = desk.chat.iter().filter(|one| carry(one) == Carry::Answer);
    let expected = failed(1, DeviceProblem::LineEnded);
    assert_eq!(answers.collect::<Vec<_>>(), [&expected]);
}

/// "Tag these 500", and somebody else changes something in the meantime.
#[test]
fn many_requests_leave_in_order_and_with_what_the_person_saw() {
    let mut desk = Desk::open(vec![lamp(0), lamp(1)]);
    desk.event(lamp(2));
    for at in 0..MAX_DEVICES + 8 {
        assert_eq!(desk.front.ask(tag(at, "Lab")), []);
    }
    let more = MAX_DEVICES + 8;
    let busy = not_taken(Some(more), DeviceProblem::Busy);
    assert_eq!(desk.front.ask(tag(more, "Lab")), [busy]);
    desk.take();
    let mut done = 0;
    let mut left = Vec::new();
    loop {
        desk.go_on();
        let now = desk.asked();
        if now.is_empty() {
            break;
        }
        left.extend(now);
        assert!(left.len() - done <= MOST_ASKED);
        // As many as one can answer in any order.
        let take = 1 + done % 5;
        for (number, ..) in left[done..].iter().take(take) {
            desk.took(*number, Taken::Yes);
            done += 1;
        }
        if done > 300 {
            break;
        }
    }
    for (at, (number, seen, request)) in left.iter().enumerate() {
        assert_eq!((*number, *seen), (at as u32 + 1, 2));
        assert_eq!(*request, tag(at, "Lab"));
    }
    desk.go_on();
    let sent = left.len() + desk.asked().len();
    desk.news();
    desk.line(None);
    let mut expected = vec![DevicesEvent::Desk(DeskState::Asking)];
    expected.extend((done..MAX_DEVICES + 8).map(|at| {
        let problem = match at < sent {
            true => DeviceProblem::LineEnded,
            false => DeviceProblem::NotReached,
        };
        not_taken(Some(at), problem)
    }));
    assert_eq!(desk.news(), expected);
}

/// The second click would come from the old page and take back the first one.
#[test]
fn the_same_thing_twice_waits_until_the_person_sees_the_first_one() {
    let requests: [fn(usize, &str) -> DevicesRequest; 3] =
        [tag, |at, _| allow(at), |at, _| say(at)];
    let busy = || not_taken(Some(0), DeviceProblem::Busy);
    // Only one of these ends it: the whole block, or that the device is gone.
    let ends = [
        block(0, 2),
        block(0, 0),
        vec![DevicesEvent::Removed(device(0))],
    ];
    for (request, end) in requests
        .iter()
        .flat_map(|one| ends.iter().map(move |end| (one, end)))
    {
        let mut desk = Desk::open(block(0, 2));
        assert_eq!(desk.front.ask(request(0, "Lab")), []);
        assert_eq!(desk.front.ask(request(0, "Hall")), [busy()]);
        assert_eq!(desk.front.ask(request(1, "Lab")), [], "another device");
        desk.go_on();
        assert_eq!(desk.front.ask(request(0, "Hall")), [busy()]);
        // This block is from before.
        block(0, 2).into_iter().for_each(|event| desk.event(event));
        assert_eq!(desk.asked().len(), 2);
        desk.took(1, Taken::Yes);
        desk.took(2, Taken::No(DeviceProblem::UnknownDevice));
        desk.take();
        for event in end {
            assert_eq!(desk.front.ask(request(0, "Hall")), [busy()]);
            desk.event(event.clone());
            assert_eq!(desk.front.ask(request(0, "Hall")), [busy()], "not taken");
            assert_eq!(desk.front.next().as_ref(), Some(event));
        }
        assert_eq!(desk.front.ask(request(0, "Hall")), []);
        assert_eq!(desk.front.ask(request(1, "Hall")), []);
    }
}

#[test]
fn different_things_do_not_stop_each_other() {
    let mut desk = Desk::open(block(0, 1));
    let name = String::from("Hall");
    let rename = DevicesRequest::Rename {
        device: device(0),
        name,
    };
    for request in [
        tag(0, "Lab"),
        allow(0),
        describe(1),
        say(0),
        folders(),
        rename.clone(),
        rename,
        switch(2),
        switch(3),
    ] {
        assert_eq!(desk.front.ask(request), []);
    }
    let busy = DeviceProblem::Busy;
    assert_eq!(desk.front.ask(folders()), [not_taken(None, busy.clone())]);
    assert_eq!(desk.front.ask(describe(4)), [failed(4, busy.clone())]);
    desk.go_on();
    // A description is done when the device has answered, and the news come before that.
    desk.took(3, Taken::Yes);
    desk.took(5, Taken::Yes);
    block(0, 1).into_iter().for_each(|event| desk.event(event));
    desk.take();
    assert_eq!(desk.front.ask(describe(5)), [failed(5, busy.clone())]);
    let cautions = Vec::new();
    desk.event(DevicesEvent::Described { id: 1, cautions });
    assert_eq!(desk.front.ask(describe(5)), [failed(5, busy.clone())]);
    desk.take();
    assert_eq!(desk.front.ask(describe(5)), []);
    assert_eq!(desk.front.ask(folders()), [not_taken(None, busy)]);
    desk.event(DevicesEvent::Folders(vec!["Room".into()]));
    desk.take();
    assert_eq!(desk.front.ask(folders()), []);
}

/// They would act on the wrong computer.
#[test]
fn what_belongs_to_the_other_computer_is_dropped() {
    let mut desk = Desk::open(Vec::new());
    let all = every_event();
    let all = all.into_iter().filter(|event| carry(event) == Carry::Local);
    let mut count = 0;
    for event in all {
        desk.event(event.clone());
        assert_eq!(desk.front.next(), None, "{event:?}");
        desk.go_on();
        count += 1;
        assert_eq!(desk.heard(), count, "{event:?}");
    }
    assert!(count >= 25, "{count}");
    assert_eq!(desk.news(), []);
}

#[test]
fn an_answer_that_nobody_waits_for_is_dropped() {
    let mut desk = Desk::open(Vec::new());
    desk.ask(switch(1));
    let all = every_event().into_iter();
    // Each has the number 0.
    let answers: Vec<_> = all.filter(|one| carry(one) == Carry::Answer).collect();
    assert_eq!(answers.len(), 7);
    answers.into_iter().for_each(|event| desk.event(event));
    desk.take();
    desk.go_on();
    assert_eq!((desk.news(), desk.heard()), (vec![], 7));
}

#[test]
fn what_no_list_can_have_is_dropped() {
    let mut desk = Desk::open(Vec::new());
    let mut named = lamp(1);
    if let DevicesEvent::Device(info) = &mut named {
        info.name = "Lamp\nSwitch everything on".into();
    }
    let mut tagged = lamp(1);
    if let DevicesEvent::Device(info) = &mut tagged {
        info.tags = vec![Tag::read("Lab").unwrap(); 9];
    }
    let mut function = block(1, 1).remove(1);
    if let DevicesEvent::Function { function, .. } = &mut function {
        function.function.name = "a:b".try_into().unwrap();
    }
    let functions = vec![output("light", 1), output("Light", 2)];
    let device = device(1);
    let picture = |width, height, start, dots| DevicesEvent::Picture {
        device,
        width,
        height,
        start,
        dots: vec![0; dots],
    };
    let mut other = introduction(1, 2);
    other.name = String::new();
    let state = IntroductionState::Known;
    let impossible = [
        named,
        tagged,
        function,
        DevicesEvent::Changed { device, functions },
        picture(257, 128, 0, 1),
        picture(1, 64, 60, 5),
        DevicesEvent::Introduced(IntroductionInfo {
            introduction: other,
            state,
        }),
        DevicesEvent::KeepsWifi("Lamp\n".into()),
        DevicesEvent::Folders(vec!["Room: Lab".into()]),
    ];
    let count = impossible.len() as u32;
    for event in impossible {
        desk.event(event.clone());
        assert_eq!(desk.front.next(), None, "{event:?}");
    }
    desk.go_on();
    assert_eq!((desk.news(), desk.heard()), (vec![], count));
    // Usual screens have 128 times 64 dots, and the largest one has 256 times 128.
    let fine = [
        picture(128, 64, 512, 512),
        picture(256, 128, 0, 512),
        picture(0, 0, 0, 0),
        picture(1, 64, 60, 4),
    ];
    for fine in fine {
        desk.event(fine.clone());
        assert_eq!(desk.front.next(), Some(fine));
    }

    // The next change must not wait for ever.
    let mut wrong = lamp(1);
    if let DevicesEvent::Device(info) = &mut wrong {
        info.name = String::new();
    }
    desk.ask(tag(1, "Lab"));
    desk.took(1, Taken::Yes);
    desk.event(wrong);
    assert_eq!(desk.front.ask(tag(1, "Hall")), []);
}

#[test]
fn it_takes_no_more_than_one_list_can_have() {
    let mut desk = Desk::asking((0..MAX_DEVICES).map(lamp).collect());
    desk.news();
    for at in MAX_DEVICES..2 * MAX_DEVICES + 3 {
        desk.event(lamp(at));
        desk.take();
        desk.go_on();
    }
    desk.say_all(Vec::new());
    let (devices, _) = has(&desk.news());
    assert_eq!(devices.len(), MAX_DEVICES);
    assert_eq!(desk.heard() as usize, MAX_DEVICES + 3);
    assert_eq!(desk.front.state(), DeskState::Open);
    // The ones that it knows still change.
    desk.event(lamp(MAX_DEVICES));
    assert_eq!(desk.front.next(), Some(lamp(MAX_DEVICES)));
}

#[test]
fn a_chat_that_hangs_stops_only_the_events() {
    let mut desk = Desk::open(Vec::new());
    (0..40).for_each(|at| desk.event(lamp(at)));
    desk.go_on();
    // They were never allowed.
    assert_eq!(desk.heard(), 40 - u32::from(ON_WAY));
    desk.ask(switch(1));
    desk.took(1, Taken::No(DeviceProblem::Busy));
    desk.take();
    let first = (0..ON_WAY.into()).map(lamp);
    let expected: Vec<_> = first.chain([failed(1, DeviceProblem::Busy)]).collect();
    assert_eq!(desk.news(), expected);
    assert_eq!(desk.front.deadline(), Some(Duration::ZERO));
    desk.go_on();
    assert_eq!((desk.heard(), desk.front.deadline()), (40, None));
}

/// What a person has seen is what stands before the first event that waits.
#[test]
fn an_event_that_is_dropped_does_not_hide_one_that_waits() {
    let mut desk = Desk::open(Vec::new());
    desk.event(lamp(1));
    desk.event(DevicesEvent::AskState);
    let mut seen = || {
        desk.ask(switch(1));
        desk.asked().remove(0).1
    };
    assert_eq!(seen(), 0);
    desk.take();
    let mut seen = || {
        desk.ask(switch(2));
        desk.asked().remove(0).1
    };
    assert_eq!(seen(), 2);
}

#[test]
fn the_clocks_of_two_computers_have_nothing_in_common() {
    let seen_at = |last_contact| {
        let mut event = lamp(1);
        if let DevicesEvent::Device(info) = &mut event {
            info.last_contact = last_contact;
        }
        event
    };
    let ago = Duration::from_secs;
    // When it was sent there, when the device was heard there, and what that is here.
    for (now, sent, at, here) in [
        (ago(1000), ago(50), Some(ago(20)), Some(ago(970))),
        (ago(50), ago(100_000), Some(ago(99_980)), Some(ago(30))),
        // Before this computer started. That is not the same as never.
        (ago(50), ago(100_000), Some(ago(10)), Some(ago(0))),
        (ago(50), ago(100), Some(ago(200)), Some(ago(50))),
        (ago(50), ago(100), None, None),
    ] {
        let mut desk = Desk::open(Vec::new());
        desk.now = now;
        desk.hear(FromDesk::Event {
            stream: desk.stream,
            sent,
            event: seen_at(at).into(),
        });
        // It does not matter when the chat takes it.
        desk.now += 60 * SECOND;
        assert_eq!(desk.front.next(), Some(seen_at(here)));
    }
}

/// The view says it after `Folders`, which is the first event of a stream.
#[test]
fn the_page_that_is_open_waits_for_the_stream() {
    let page = |at: Option<usize>| DevicesRequest::Watch(at.map(device));
    let mut desk = Desk::new(vec![lamp(1), lamp(2)]);
    desk.line(None);
    desk.news();
    desk.ask(page(Some(1)));
    desk.line(Some(1));
    desk.hear(FromDesk::Here { form: FORM });
    desk.go_on();
    desk.event(DevicesEvent::Folders(Vec::new()));
    desk.take();
    desk.ask(page(Some(1)));
    desk.ask(page(None));
    desk.ask(page(Some(2)));
    assert_eq!(desk.asked(), []);
    desk.say_all(vec![lamp(1), lamp(2)]);
    assert_eq!(desk.asked(), [(1, 1, page(Some(2)))]);
    // Whatever becomes of it, nobody hears about it.
    desk.news();
    desk.took(1, Taken::No(DeviceProblem::NotReached));
    desk.ask(page(None));
    desk.ask(page(Some(1)));
    assert_eq!(desk.asked().len(), 2);
    desk.took(2, Taken::Yes);
    desk.line(None);
    desk.take();
    assert_eq!(desk.news(), [DevicesEvent::Desk(DeskState::Asking)]);
}

fn pairs(sent: &[ToDesk]) -> Vec<(u32, u32, bool)> {
    let pair = |message: &ToDesk| match message {
        ToDesk::Paired {
            stream,
            id,
            is_typed,
            ..
        } => Some((*stream, *id, *is_typed)),
        _ => None,
    };
    sent.iter().filter_map(pair).collect()
}

#[test]
fn a_paired_device_is_named_until_there_is_an_answer() {
    let mut desk = Desk::open(Vec::new());
    desk.front.paired(paired(Some(7), 3), desk.now);
    assert_eq!(desk.front.deadline(), Some(Duration::ZERO));
    desk.go_on();
    assert_eq!(pairs(&desk.sent), [(1, 7, true)]);
    desk.pass(4 * SECOND);
    assert_eq!(pairs(&desk.sent).len(), 1);
    assert_eq!(desk.front.deadline(), Some(desk.now + SECOND));
    desk.pass(SECOND);
    // Somebody can have given it a newer name.
    assert_eq!(pairs(&desk.sent), [(1, 7, true), (1, 7, false)]);
    desk.line(None);
    desk.pass(7 * SECOND);
    assert_eq!(pairs(&desk.sent).len(), 2);
    assert_eq!(desk.news(), [DevicesEvent::Desk(DeskState::Asking)]);
    desk.line(Some(2));
    desk.hear(FromDesk::Here { form: FORM });
    desk.go_on();
    assert_eq!(pairs(&desk.sent)[2..], [(2, 7, false)]);
    let answer = |at| DevicesEvent::Paired {
        id: 7,
        device: device(at),
    };
    desk.event(answer(4));
    desk.event(answer(3));
    desk.event(answer(3));
    desk.line(None);
    desk.take();
    desk.pass(200 * SECOND);
    let mut news = desk.news();
    news.retain(|event| carry(event) == Carry::Answer);
    assert_eq!(news, [answer(3)]);
    assert_eq!(pairs(&desk.sent).len(), 3);
}

#[test]
fn without_an_answer_a_person_hears_it_after_two_minutes() {
    let not_paired = |id| DevicesEvent::NotPaired {
        id,
        problem: PairingProblem::Away,
    };
    let mut desk = Desk::open(Vec::new());
    desk.line(None);
    desk.front.paired(paired(Some(7), 3), desk.now);
    desk.pass(119 * SECOND);
    desk.news();
    assert_eq!(desk.front.deadline(), Some(desk.now + SECOND));
    desk.pass(SECOND);
    assert_eq!(desk.news(), [not_paired(7)]);
    assert_eq!(desk.front.deadline(), None);

    // The list is full there.
    let mut desk = Desk::open(Vec::new());
    desk.front.paired(paired(Some(8), 3), desk.now);
    desk.go_on();
    let full = DevicesEvent::NotPaired {
        id: 8,
        problem: PairingProblem::Full,
    };
    desk.event(full.clone());
    desk.take();
    desk.pass(200 * SECOND);
    assert_eq!(desk.news(), [full]);
}

#[test]
fn a_paired_device_outlives_the_chat_but_not_its_number() {
    let mut desk = Desk::open(Vec::new());
    desk.front.paired(paired(Some(1), 3), desk.now);
    desk.front.paired(paired(None, 4), desk.now);
    desk.go_on();
    desk.connect_chat();
    let sent = pairs(&desk.sent);
    assert_eq!(sent.len(), 4);
    assert_eq!((sent[0], sent[1].0), ((1, 1, true), 1));
    let (first, second) = (sent[2].1, sent[3].1);
    assert_eq!(second, sent[1].1);
    assert!(first != second && first.min(second) >= FROM_ANOTHER_PC);
    assert!(first.max(second) < 2 * FROM_ANOTHER_PC);
    desk.news();
    let answer = |id, at| DevicesEvent::Paired {
        id,
        device: device(at),
    };
    desk.sent.clear();
    // The new chat must not hear any of them.
    desk.event(answer(1, 3));
    desk.event(answer(first, 3));
    desk.take();
    desk.pass(200 * SECOND);
    assert_eq!((desk.news(), desk.heard()), (vec![], 2));
}

#[test]
fn whoever_keeps_the_list_by_now_adds_the_device() {
    let mut desk = Desk::open(Vec::new());
    desk.front.paired(paired(Some(7), 3), desk.now);
    desk.go_on();
    desk.front.paired(paired(Some(8), 4), desk.now);
    let turn = desk.front.go_on(None, desk.now);
    let mut said = paired(Some(7), 3);
    said.is_typed = false;
    assert_eq!(turn.add_here, [said, paired(Some(8), 4)]);
    assert!(turn.shows_copy);
    let turn = desk.front.go_on(None, desk.now + 200 * SECOND);
    assert!(turn.add_here.is_empty() && turn.chat.is_empty(), "{turn:?}");
}

#[test]
fn a_device_at_the_cable_is_named_only_in_a_stream() {
    let mut desk = Desk::new(Vec::new());
    desk.front.at_cable(device(1));
    desk.line(Some(1));
    desk.front.at_cable(device(1));
    desk.hear(FromDesk::Here { form: FORM });
    desk.go_on();
    assert_eq!(desk.sent, [ToDesk::Open { stream: 1 }]);
    desk.front.at_cable(device(2));
    assert_eq!(desk.front.deadline(), Some(Duration::ZERO));
    desk.go_on();
    let device = device(2);
    assert_eq!(desk.sent[1..], [ToDesk::AtCable { stream: 1, device }]);
    assert_eq!(desk.front.deadline(), None);
}

/// A block of the desk ends with the Wi-Fi of the device. Both only change what is there.
#[test]
fn the_wifi_of_a_device_names_no_device() {
    let wifi = DevicesEvent::DeviceWifi(DeviceWifi {
        device: device(1),
        has: None,
        state: MoveState::Still,
    });
    let mut desk = Desk::asking(vec![lamp(1)]);
    desk.say_all(vec![wifi.clone()]);
    assert_eq!(has(&desk.chat).0, keys(&[]));
    desk.news();
    desk.event(wifi.clone());
    desk.take();
    assert_eq!(desk.news(), [wifi]);
}
