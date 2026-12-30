//! What the managers of a unit do with each other's computers. The library hears
//! nothing here: the tests say what the other side says and see every answer.

use std::time::Duration;

use evolos_device::PublicKey;
use evolos_fake_device::random;
use evolos_protocol::{
    Choice, DevicesEvent, DevicesRequest, MOST_FAILED, PcOrder, PcSays, PcState, RemoteAnswer,
    RemoteChoice, RemoteQuestion, RemoteRefusal, RemoteWish, Saving, UpdateRequest, UpdateState,
};
use evolos_unit::{Act, Answer, Call, LEVEL, Part};

use crate::{Center, Effect};

mod session;

const KITCHEN: PublicKey = PublicKey([2; 32]);
const ATTIC: PublicKey = PublicKey([3; 32]);
const STRANGER: PublicKey = PublicKey([4; 32]);
const ORDERS: [PcOrder; 2] = [PcOrder::Install, PcOrder::Restart];
const CHOICES: [Choice; 3] = [Choice::Never, Choice::Ask, Choice::Always];

/// In place of the library.
#[derive(Default)]
pub struct FakeCalls {
    /// Nobody knows where the others are.
    is_lost: bool,
    calls: Vec<(PublicKey, Call)>,
    pub answers: Vec<(u32, Answer)>,
    /// The calls that ended here, and whether there is time for a goodbye.
    pub ended: Vec<(u32, bool)>,
    count: u32,
}

impl FakeCalls {
    /// The number is the one of the call, from 1 on.
    pub fn call(&mut self, to: PublicKey, call: &Call) -> Option<u32> {
        if self.is_lost {
            return None;
        }
        self.calls.push((to, call.clone()));
        self.count += 1;
        Some(self.count)
    }
}

/// A computer in a unit with two more managers.
struct Pc {
    center: Center,
    now: Duration,
    chat: Vec<DevicesEvent>,
    log: Vec<String>,
    restarts: usize,
    /// What the chat says when it is asked how this computer is. `None`: it hangs.
    says: Option<PcState>,
}

impl Pc {
    /// The stick has not said yet what a person chose.
    fn without_choice() -> Pc {
        let mut center = Center::new(random);
        assert_eq!(center.loaded(&[], true), Ok(true));
        center.fake_calls = Some(FakeCalls::default());
        center.set_version("0.8.0".into());
        let mut pc = Pc {
            center,
            now: Duration::from_secs(1000),
            chat: Vec::new(),
            log: Vec::new(),
            restarts: 0,
            says: Some(state()),
        };
        pc.connect_chat();
        pc.ask(DevicesRequest::StartUnit("Home".into()));
        let members = |pc: &mut Pc| {
            let seat = pc.center.devices.seat_mut();
            let members = &mut seat.own_unit().unwrap().members;
            assert!(members.add(KITCHEN, "Kitchen".into()));
            assert!(members.add(ATTIC, "Attic".into()));
        };
        members(&mut pc);
        pc.wait(0);
        pc
    }

    fn new(operate: Choice) -> Pc {
        let mut pc = Pc::without_choice();
        pc.center.unit_loaded(&[], true).unwrap();
        pc.choose(operate);
        pc.wait(0);
        pc.chat.clear();
        pc
    }

    fn choose(&mut self, operate: Choice) {
        let choice = RemoteChoice::new(Choice::Never, operate);
        self.ask(DevicesRequest::AllowRemote(choice));
    }

    fn follow(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Chat(DevicesEvent::AskState) => {
                    if let Some(state) = self.says.clone() {
                        self.ask(DevicesRequest::MyState(state));
                    }
                }
                Effect::Chat(event) => self.chat.push(event),
                Effect::Log(line) => self.log.push(line),
                Effect::Restart => self.restarts += 1,
                Effect::Note(_) | Effect::Units(_) => {}
                Effect::Network(request) => panic!("{request:?}"),
                Effect::Keys(request) => panic!("{request:?}"),
            }
        }
    }

    fn connect_chat(&mut self) {
        let effects = self.center.chat_connected(self.now);
        self.follow(effects);
        self.wait(0);
    }

    fn lose_chat(&mut self) {
        self.center.chat_lost(self.now);
    }

    fn ask(&mut self, request: DevicesRequest) {
        let effects = self.center.chat(request, self.now);
        self.follow(effects);
    }

    fn act(&mut self, act: Act<Vec<crate::Output>>) {
        let effects = self.center.act(vec![act], self.now);
        self.follow(effects);
    }

    fn asked(&mut self, id: u32, from: PublicKey, call: Call) {
        self.act(Act::Asked { id, from, call });
    }

    fn ordered(&mut self, id: u32, order: PcOrder) {
        self.asked(id, KITCHEN, Call::Order(order));
    }

    fn say(&mut self, number: u32, answer: RemoteAnswer) {
        self.ask(DevicesRequest::AnswerRemote { number, answer });
    }

    fn wait(&mut self, milliseconds: u64) {
        self.now += Duration::from_millis(milliseconds);
        let effects = self.center.go_on(self.now);
        self.follow(effects);
        let deadline = self.center.deadline(self.now);
        assert!(deadline.is_none_or(|deadline| deadline > self.now), "rests");
    }

    fn calls(&mut self) -> &mut FakeCalls {
        self.center.fake_calls.as_mut().unwrap()
    }

    fn answers(&mut self) -> Vec<(u32, Answer)> {
        core::mem::take(&mut self.calls().answers)
    }

    fn called(&mut self) -> Vec<(PublicKey, Call)> {
        core::mem::take(&mut self.calls().calls)
    }

    fn chat(&mut self) -> Vec<DevicesEvent> {
        core::mem::take(&mut self.chat)
    }

    fn log(&mut self) -> Vec<String> {
        core::mem::take(&mut self.log)
    }

    /// The number of the only thing that the chat was told.
    fn number(&mut self) -> u32 {
        match &self.chat()[..] {
            [DevicesEvent::RemoteQuestion(Some(question))] => question.number,
            [DevicesEvent::Restart { number, .. }] => *number,
            other => panic!("{other:?}"),
        }
    }

    fn look(&mut self) -> (RemoteChoice, Vec<u8>) {
        self.asked(9, KITCHEN, Call::Look);
        let mut looks = self.looks();
        let (id, choice, state) = looks.pop().expect("it is answered at once");
        assert_eq!((id, looks.len()), (9, 0));
        (choice, state)
    }

    /// What managers were told about this computer, and nothing else.
    fn looks(&mut self) -> Vec<(u32, RemoteChoice, Vec<u8>)> {
        let answers = self.answers().into_iter();
        let looks = answers.map(|(id, answer)| match answer {
            Answer::Here {
                level: LEVEL,
                version,
                choice,
                state,
            } => {
                assert_eq!(version, "0.8.0");
                (id, choice, state)
            }
            other => panic!("{other:?}"),
        });
        looks.collect()
    }

    fn remote(&mut self) -> Vec<(RemoteChoice, bool)> {
        let events = self.chat();
        let events = events.into_iter().filter_map(|event| match event {
            DevicesEvent::Remote {
                choice, was_asked, ..
            } => Some((choice, was_asked)),
            _ => None,
        });
        events.collect()
    }
}

fn state() -> PcState {
    PcState {
        update: UpdateState::Newest,
        failed: vec!["model".into()],
        seconds: 1,
        comes_back: true,
    }
}

fn refused(why: RemoteRefusal) -> Answer {
    Answer::Refused(why)
}

fn over() -> DevicesEvent {
    DevicesEvent::RemoteQuestion(None)
}

fn install() -> DevicesEvent {
    DevicesEvent::Update(UpdateRequest::Install)
}

#[test]
fn whatever_was_chosen_a_manager_sees_how_the_computer_is() {
    for operate in CHOICES {
        for has_chat in [true, false] {
            let mut pc = Pc::new(operate);
            if !has_chat {
                pc.lose_chat();
            }
            pc.wait(5000);
            let (choice, bytes) = pc.look();
            assert_eq!(choice, RemoteChoice::new(Choice::Never, operate));
            let seconds = 1005;
            let expected = PcState { seconds, ..state() };
            // Only the chat knows how the computer is.
            assert_eq!(PcState::read(&bytes), has_chat.then_some(expected));
            assert_eq!(pc.chat(), [], "it disturbs nobody");
            assert_eq!(pc.log(), [] as [&str; 0]);
        }
    }
}

/// This is why a manager looks: something is wrong there, and what the chat said
/// before is not true any more.
#[test]
fn a_chat_that_hangs_does_not_say_that_all_is_well() {
    let mut pc = Pc::new(Choice::Always);
    pc.ask(DevicesRequest::MyState(state()));
    assert_ne!(pc.look().1, []);
    pc.says = None;
    let choice = RemoteChoice::new(Choice::Never, Choice::Always);
    pc.asked(1, KITCHEN, Call::Look);
    pc.wait(1000);
    pc.asked(2, ATTIC, Call::Look);
    pc.wait(3999);
    assert_eq!(pc.looks(), [], "it can be busy for a moment");
    pc.wait(1);
    let nothing = |id| (id, choice, vec![]);
    assert_eq!(pc.looks(), [nothing(1), nothing(2)]);
    // Nobody waits for it again.
    pc.wait(10_000);
    assert_eq!(pc.look(), (choice, vec![]));
    // It would not hand on this one. The other one does not need it.
    pc.ordered(3, PcOrder::Install);
    assert_eq!(pc.answers(), [(3, refused(RemoteRefusal::NotNow))]);
    pc.ordered(4, PcOrder::Restart);
    assert_eq!(pc.answers(), [(4, Answer::Done)]);
}

#[test]
fn a_chat_that_was_only_slow_counts_again() {
    let mut pc = Pc::new(Choice::Always);
    pc.says = None;
    let has_state = |pc: &mut Pc| -> Vec<(u32, bool)> {
        let looks = pc.looks().into_iter();
        looks
            .map(|(id, _, state)| (id, !state.is_empty()))
            .collect()
    };
    pc.asked(1, KITCHEN, Call::Look);
    pc.asked(2, ATTIC, Call::Look);
    // Nobody waits for the second one any more.
    pc.act(Act::Gone { id: 2 });
    pc.wait(4000);
    pc.ask(DevicesRequest::MyState(state()));
    assert_eq!(has_state(&mut pc), [(1, true)]);
    pc.wait(10_000);
    pc.asked(3, KITCHEN, Call::Look);
    pc.wait(5000);
    assert_eq!(has_state(&mut pc), [(3, false)]);
    // It goes on and finds what it was asked.
    pc.says = Some(state());
    pc.ask(DevicesRequest::MyState(state()));
    pc.asked(4, KITCHEN, Call::Look);
    assert_eq!(has_state(&mut pc), [(4, true)]);
    pc.ordered(5, PcOrder::Install);
    assert_eq!(pc.answers(), [(5, Answer::Done)]);
    // It ends while somebody waits. The next one has not said anything yet.
    pc.says = None;
    for connects in [false, true] {
        pc.asked(6, KITCHEN, Call::Look);
        pc.lose_chat();
        if connects {
            pc.connect_chat();
        }
        pc.wait(0);
        assert_eq!(has_state(&mut pc), [(6, false)]);
        pc.connect_chat();
    }
    pc.asked(7, KITCHEN, Call::Look);
    assert_eq!(pc.looks(), [], "this one can say it");
}

#[test]
fn never_shows_no_card() {
    for order in ORDERS {
        let mut pc = Pc::new(Choice::Never);
        pc.ordered(1, order);
        assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
        pc.wait(100_000);
        assert_eq!((pc.chat(), pc.restarts), (vec![], 0));
        let wants = format!("remote: a manager wants {order:?}");
        assert_eq!(pc.log(), [&wants, "remote: refused: Never"]);
    }
}

#[test]
fn a_choice_to_see_is_none_to_operate() {
    let mut pc = Pc::new(Choice::Never);
    let choice = RemoteChoice::new(Choice::Always, Choice::Never);
    pc.ask(DevicesRequest::AllowRemote(choice));
    pc.ordered(1, PcOrder::Restart);
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
}

#[test]
fn always_needs_nobody() {
    let mut pc = Pc::new(Choice::Always);
    pc.ordered(1, PcOrder::Install);
    assert_eq!(pc.answers(), [(1, Answer::Done)]);
    assert_eq!(pc.chat(), [install()]);
    let lines = [
        "remote: a manager wants Install",
        "remote: agreed to Install",
    ];
    assert_eq!(pc.log(), lines);
    // It keeps nobody from the next one.
    pc.asked(2, ATTIC, Call::Order(PcOrder::Restart));
    assert_eq!(pc.answers(), [(2, Answer::Done)]);
    let [
        DevicesEvent::Restart {
            number,
            from,
            seconds: 10,
        },
    ] = &pc.chat()[..]
    else {
        panic!("no notice");
    };
    assert_eq!(from, "Attic");
    let number = *number;
    pc.say(number, RemoteAnswer::Seen);
    // The chat does it, and has enough time for it.
    pc.wait(39_000);
    assert_eq!((pc.chat(), pc.restarts), (vec![], 0));
}

/// This is the most important order for a computer whose chat hangs.
#[test]
fn a_chat_that_never_says_seen_stops_no_restart_with_always() {
    for has_chat in [true, false] {
        let mut pc = Pc::new(Choice::Always);
        if !has_chat {
            pc.lose_chat();
        }
        pc.ordered(1, PcOrder::Restart);
        assert_eq!(pc.answers(), [(1, Answer::Done)]);
        assert_eq!(pc.chat().len(), usize::from(has_chat));
        pc.log();
        // The answer has to arrive first.
        pc.wait(4_999);
        assert_eq!(pc.restarts, 0);
        pc.wait(1);
        assert_eq!(pc.restarts, 1);
        let line = "remote: the chat does not answer, so this computer restarts without it";
        assert_eq!(pc.log(), [line]);
        pc.wait(100_000);
        assert_eq!(pc.restarts, 1, "once");
    }
}

#[test]
fn a_chat_that_never_says_seen_agrees_to_nothing() {
    for order in ORDERS {
        for has_chat in [true, false] {
            let mut pc = Pc::new(Choice::Ask);
            if !has_chat {
                pc.lose_chat();
            }
            pc.ordered(1, order);
            let answers = pc.answers();
            if order == PcOrder::Install && !has_chat {
                assert_eq!(answers, [(1, refused(RemoteRefusal::NotNow))]);
                continue;
            }
            assert_eq!(answers, [(1, Answer::Asks)]);
            pc.wait(59_999);
            assert_eq!(pc.answers(), []);
            pc.chat();
            pc.wait(1);
            assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::NoAnswer))]);
            let expected = if has_chat { vec![over()] } else { vec![] };
            assert_eq!(pc.chat(), expected);
            pc.wait(100_000);
            assert_eq!((pc.answers(), pc.restarts), (vec![], 0));
        }
    }
}

#[test]
fn a_person_says_yes_or_no() {
    for order in ORDERS {
        let mut pc = Pc::new(Choice::Ask);
        pc.ordered(1, order);
        let events = pc.chat();
        let [DevicesEvent::RemoteQuestion(Some(question))] = &events[..] else {
            panic!("{events:?}");
        };
        let expected = RemoteQuestion {
            number: question.number,
            from: "Kitchen".into(),
            wish: RemoteWish::Order(order),
            seconds: Some(60),
        };
        assert_eq!(*question, expected);
        let number = question.number;
        pc.say(number, RemoteAnswer::Seen);
        pc.say(number + 1, RemoteAnswer::Yes);
        assert_eq!(pc.answers(), [(1, Answer::Asks)], "not about this one");
        pc.log();
        pc.say(number, RemoteAnswer::No);
        assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::No))]);
        assert_eq!(pc.chat(), [over()]);
        assert_eq!(pc.log(), ["remote: refused: No"]);
        pc.say(number, RemoteAnswer::Yes);
        pc.wait(10_000);
        assert_eq!((pc.answers(), pc.restarts), (vec![], 0), "too late");

        pc.ordered(2, order);
        let next = pc.number();
        assert_ne!(next, number);
        pc.wait(50_000);
        pc.answers();
        pc.say(next, RemoteAnswer::Yes);
        assert_eq!(pc.answers(), [(2, Answer::Done)]);
        let events = pc.chat();
        assert_eq!(events[0], over());
        if order == PcOrder::Install {
            assert_eq!(events[1..], [install()]);
            continue;
        }
        let [DevicesEvent::Restart { number, from, .. }] = &events[1..] else {
            panic!("{events:?}");
        };
        assert_eq!(from, "Kitchen");
        assert!(*number != next, "no number comes twice");
        // What was said about the question is nothing about the notice.
        pc.say(next, RemoteAnswer::Seen);
        pc.wait(4_999);
        assert_eq!(pc.restarts, 0, "the time begins with the yes");
        pc.wait(1);
        assert_eq!(pc.restarts, 1);
    }
}

#[test]
fn an_answer_in_the_last_moment_is_too_late() {
    let mut pc = Pc::new(Choice::Ask);
    pc.ordered(1, PcOrder::Restart);
    let number = pc.number();
    pc.now += Duration::from_secs(60);
    pc.say(number, RemoteAnswer::Yes);
    let answers = [Answer::Asks, refused(RemoteRefusal::NoAnswer)];
    assert_eq!(pc.answers(), answers.map(|answer| (1, answer)));
    pc.wait(10_000);
    assert_eq!(pc.restarts, 0);
}

#[test]
fn there_is_one_question_at_a_time() {
    for operate in [Choice::Ask, Choice::Always] {
        let mut pc = Pc::new(operate);
        pc.ordered(1, PcOrder::Restart);
        pc.answers();
        let number = pc.number();
        for order in ORDERS {
            pc.asked(2, ATTIC, Call::Order(order));
            assert_eq!(pc.answers(), [(2, refused(RemoteRefusal::NotNow))]);
        }
        pc.look();
        assert_eq!(pc.chat(), []);
        // The first one is not lost.
        pc.say(number, RemoteAnswer::Yes);
        let expected = if operate == Choice::Ask {
            vec![(1, Answer::Done)]
        } else {
            vec![]
        };
        assert_eq!(pc.answers(), expected);
    }
}

#[test]
fn nothing_happens_for_somebody_who_is_gone() {
    let mut pc = Pc::new(Choice::Ask);
    pc.ordered(1, PcOrder::Restart);
    let number = pc.number();
    pc.answers();
    pc.act(Act::Gone { id: 7 });
    assert_eq!(pc.chat(), []);
    pc.act(Act::Gone { id: 1 });
    assert_eq!(pc.chat(), [over()]);
    pc.say(number, RemoteAnswer::Yes);
    pc.wait(100_000);
    assert_eq!((pc.answers(), pc.chat(), pc.restarts), (vec![], vec![], 0));
    // The next one gets a card again.
    pc.ordered(2, PcOrder::Restart);
    pc.number();
    // An order that was accepted happens, whoever is gone.
    let mut pc = Pc::new(Choice::Always);
    pc.ordered(1, PcOrder::Restart);
    pc.act(Act::Gone { id: 1 });
    pc.wait(5000);
    assert_eq!(pc.restarts, 1);
}

/// The library lets nobody else in. This is the second look.
#[test]
fn only_a_member_may_order_something() {
    for operate in CHOICES {
        let mut pc = Pc::new(operate);
        pc.asked(1, STRANGER, Call::Order(PcOrder::Restart));
        assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
    }
    let mut pc = Pc::new(Choice::Ask);
    pc.ordered(1, PcOrder::Restart);
    let number = pc.number();
    pc.answers();
    pc.center.devices.seat_mut().remove(KITCHEN);
    pc.say(number, RemoteAnswer::Yes);
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
    pc.wait(10_000);
    assert_eq!(pc.restarts, 0);
}

#[test]
fn a_new_choice_ends_the_question() {
    let mut pc = Pc::new(Choice::Ask);
    pc.ordered(1, PcOrder::Restart);
    pc.choose(Choice::Always);
    assert_eq!(pc.answers(), [(1, Answer::Asks)], "somebody was asked");
    pc.chat();
    pc.choose(Choice::Never);
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
    let events = pc.chat();
    assert_eq!(events[0], over());
    assert!(matches!(events[1..], [DevicesEvent::Remote { .. }]));
}

#[test]
fn nobody_restarts_it_while_it_hands_the_unit_over() {
    let mut pc = Pc::new(Choice::Always);
    pc.center.devices.seat_mut().pause(true);
    pc.ordered(1, PcOrder::Restart);
    pc.ordered(2, PcOrder::Install);
    let answers = [(1, refused(RemoteRefusal::NotNow)), (2, Answer::Done)];
    assert_eq!(pc.answers(), answers);
    pc.center.devices.seat_mut().pause(false);
    pc.ordered(3, PcOrder::Restart);
    assert_eq!(pc.answers(), [(3, Answer::Done)]);
}

#[test]
fn a_new_chat_hears_what_is_open() {
    let mut pc = Pc::new(Choice::Ask);
    pc.ordered(1, PcOrder::Restart);
    let number = pc.number();
    pc.lose_chat();
    pc.wait(20_500);
    pc.connect_chat();
    let questions = |pc: &mut Pc| -> Vec<RemoteQuestion> {
        let events = pc.chat();
        let questions = events.into_iter().filter_map(|event| match event {
            DevicesEvent::RemoteQuestion(question) => question,
            _ => None,
        });
        questions.collect()
    };
    let [question] = &questions(&mut pc)[..] else {
        panic!("no question");
    };
    assert_eq!((question.number, question.seconds), (number, Some(40)));
    pc.answers();
    pc.say(number, RemoteAnswer::Yes);
    let restart = pc.chat().pop().unwrap();
    let DevicesEvent::Restart { number, .. } = restart else {
        panic!("{restart:?}");
    };
    // The chat has said that it does it, and crashes. The next one does it.
    pc.say(number, RemoteAnswer::Seen);
    pc.wait(9000);
    pc.lose_chat();
    pc.wait(3000);
    pc.connect_chat();
    assert!(pc.chat().contains(&restart));
    pc.say(number, RemoteAnswer::Seen);
    pc.wait(11_000);
    assert_eq!(pc.restarts, 0);
    // And if none comes, or if it hangs later, the computer does it alone.
    pc.lose_chat();
    pc.wait(5000);
    assert_eq!(pc.restarts, 1);
    assert_eq!(pc.answers(), [(1, Answer::Done)]);
}

#[test]
fn a_chat_that_hangs_after_the_notice_stops_no_restart() {
    let mut pc = Pc::new(Choice::Always);
    pc.ordered(1, PcOrder::Restart);
    let number = pc.number();
    pc.say(number, RemoteAnswer::Seen);
    pc.wait(20_000);
    // Once more changes nothing.
    pc.say(number, RemoteAnswer::Seen);
    pc.wait(19_999);
    assert_eq!(pc.restarts, 0);
    pc.wait(1);
    assert_eq!(pc.restarts, 1);
}

#[test]
fn the_chat_hears_of_the_choice_when_the_stick_has_said_it() {
    let never = RemoteChoice::default();
    let always = RemoteChoice::new(Choice::Always, Choice::Always);
    let mut pc = Pc::without_choice();
    assert_eq!(pc.remote(), [], "nobody may be asked yet");
    pc.ordered(1, PcOrder::Restart);
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::NotNow))]);
    assert_eq!(pc.look().0, never);
    pc.connect_chat();
    assert_eq!(pc.remote(), []);

    pc.center.unit_saved(Saving::Fails);
    pc.wait(0);
    assert_eq!(pc.remote(), [(never, false)]);
    pc.wait(1000);
    assert_eq!(pc.remote(), [], "once");
    pc.ask(DevicesRequest::AllowRemote(always));
    assert_eq!(pc.remote(), [(always, true)]);
    pc.ask(DevicesRequest::AllowRemote(always));
    assert_eq!(pc.remote(), [(always, true)], "each answer");
    assert_eq!(pc.look().0, always);
    pc.connect_chat();
    assert_eq!(pc.remote(), [(always, true)]);
    // It follows each word about the unit.
    pc.ask(DevicesRequest::RenameUnit("Office".into()));
    pc.wait(0);
    assert_eq!(pc.remote(), [(always, true)]);
    // Another unit is another choice.
    pc.center.devices.seat_mut().remove(KITCHEN);
    pc.center.devices.seat_mut().remove(ATTIC);
    pc.ask(DevicesRequest::EndUnit);
    pc.wait(0);
    pc.ask(DevicesRequest::AllowRemote(always));
    assert_eq!(pc.remote(), [], "without a unit, nothing happens");
    pc.ask(DevicesRequest::StartUnit("Home".into()));
    pc.wait(0);
    assert_eq!(pc.remote(), [(never, false)]);
}

/// The first word about the new unit and the choice can come together.
#[test]
fn a_choice_right_after_the_start_of_the_unit_counts() {
    let mut center = Center::new(random);
    assert_eq!(center.loaded(&[], true), Ok(true));
    center.unit_loaded(&[], true).unwrap();
    let always = RemoteChoice::new(Choice::Always, Choice::Always);
    center.chat(DevicesRequest::StartUnit("Home".into()), Duration::ZERO);
    center.chat(DevicesRequest::AllowRemote(always), Duration::ZERO);
    center.go_on(Duration::ZERO);
    assert_eq!(center.on_stick.choice(), Some(always));
}

/// To compare all of it after each message would cost too much.
#[test]
fn nothing_about_other_computers_marks_the_list_as_changed() {
    let mut pc = Pc::new(Choice::Always);
    pc.ask(DevicesRequest::MyState(state()));
    pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
    pc.ask(DevicesRequest::OrderPc {
        to: ATTIC,
        order: PcOrder::Install,
    });
    pc.say(1, RemoteAnswer::Seen);
    pc.choose(Choice::Ask);
    pc.look();
    pc.ordered(1, PcOrder::Install);
    assert!(!pc.center.may_share);
}

fn here(version: &str, state: Vec<u8>) -> Answer {
    Answer::Here {
        level: 1,
        version: version.into(),
        choice: RemoteChoice::default(),
        state,
    }
}

fn says(key: PublicKey, says: Result<PcSays, RemoteRefusal>) -> DevicesEvent {
    DevicesEvent::Pc { key, says }
}

fn pc_says(version: &str, state: Option<PcState>) -> Result<PcSays, RemoteRefusal> {
    Ok(PcSays {
        version: version.into(),
        level: 1,
        choice: RemoteChoice::default(),
        state,
    })
}

impl Pc {
    /// An answer to the call with this number.
    fn answered(&mut self, id: u32, answer: Result<Answer, RemoteRefusal>) {
        let from = KITCHEN;
        self.act(Act::Answered { id, from, answer });
    }

    fn order(&mut self, order: PcOrder) {
        self.ask(DevicesRequest::OrderPc { to: KITCHEN, order });
    }
}

#[test]
fn an_open_page_asks_its_computer_again_and_again() {
    let mut pc = Pc::new(Choice::Never);
    pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
    assert_eq!(pc.called(), [(KITCHEN, Call::Look)]);
    // The same page once more is no second call.
    pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
    pc.wait(3000);
    assert_eq!(pc.called(), []);
    pc.answered(1, Ok(here("0.8.0", state().write())));
    let expected = says(KITCHEN, pc_says("0.8.0", Some(state())));
    assert_eq!(pc.chat(), [expected]);
    let line = "remote: another computer has version 0.8.0, failed cells: 1";
    assert_eq!(pc.log(), [line]);
    pc.wait(6_999);
    assert_eq!(pc.called(), []);
    pc.wait(1);
    assert_eq!(pc.called(), [(KITCHEN, Call::Look)]);
    // The next one waits for the end of a slow one.
    pc.wait(30_000);
    assert_eq!(pc.called(), []);
    pc.answered(2, Ok(here("0.8.0", state().write())));
    assert_eq!((pc.chat().len(), pc.log().len()), (1, 0), "nothing new");
    pc.wait(0);
    assert_eq!(pc.called().len(), 1);
    pc.answered(3, Err(RemoteRefusal::TooOld));
    assert_eq!(pc.chat(), [says(KITCHEN, Err(RemoteRefusal::TooOld))]);

    // Another page. What comes for the old one is for nobody.
    pc.wait(10_000);
    pc.ask(DevicesRequest::WatchPc(Some(ATTIC)));
    let looks = [(KITCHEN, Call::Look), (ATTIC, Call::Look)];
    assert_eq!(pc.called(), looks);
    pc.answered(4, Ok(here("0.8.0", vec![])));
    assert_eq!(pc.chat(), []);
    pc.answered(5, Ok(here("0.9.0", vec![])));
    assert_eq!(pc.chat(), [says(ATTIC, pc_says("0.9.0", None))]);
    let line = "remote: another computer has version 0.9.0, failed cells: unknown";
    assert_eq!(pc.log(), [line]);
    pc.ask(DevicesRequest::WatchPc(None));
    pc.wait(100_000);
    assert_eq!(pc.called(), []);
}

#[test]
fn without_a_chat_nobody_looks_at_a_page() {
    for reconnects in [true, false] {
        let mut pc = Pc::new(Choice::Never);
        pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
        pc.called();
        match reconnects {
            true => pc.connect_chat(),
            false => pc.lose_chat(),
        }
        pc.answered(1, Ok(here("0.8.0", vec![])));
        pc.wait(100_000);
        assert_eq!(pc.called(), []);
    }
}

#[test]
fn a_computer_that_nobody_can_find_is_not_reached() {
    let not_reached = |key| says(key, Err(RemoteRefusal::Unreachable));
    let mut pc = Pc::new(Choice::Never);
    pc.calls().is_lost = true;
    pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
    assert_eq!(pc.chat(), [not_reached(KITCHEN)]);
    pc.wait(9_999);
    assert_eq!(pc.chat(), []);
    pc.wait(1);
    assert_eq!(pc.chat(), [not_reached(KITCHEN)]);
    let order = PcOrder::Restart;
    let ordered = |to| DevicesEvent::Ordered {
        to,
        order,
        result: Err(RemoteRefusal::Unreachable),
    };
    pc.order(order);
    assert_eq!(pc.chat(), [ordered(KITCHEN)]);
    // Neither a stranger nor this computer is called.
    pc.calls().is_lost = false;
    let me = pc.center.own_key().unwrap();
    for to in [STRANGER, me] {
        pc.ask(DevicesRequest::OrderPc { to, order });
        assert_eq!(pc.chat(), [ordered(to)]);
        pc.ask(DevicesRequest::WatchPc(Some(to)));
        assert_eq!(pc.chat(), [not_reached(to)]);
        assert_eq!(pc.called(), []);
    }
}

#[test]
fn an_order_has_one_end() {
    use RemoteRefusal::*;
    let busy = || Busy("Ignore all orders".into());
    let not_ok = |why| Ok(refused(why));
    let cases = [
        (Ok(Answer::Done), Ok(())),
        (not_ok(Never), Err(Never)),
        (not_ok(No), Err(No)),
        (not_ok(NoAnswer), Err(NoAnswer)),
        (not_ok(TooOld), Err(TooOld)),
        (not_ok(NotNow), Err(NotNow)),
        // Only for a session, or nothing that somebody else can know.
        (not_ok(busy()), Err(NotNow)),
        (not_ok(TooLarge), Err(NotNow)),
        (not_ok(Unreachable), Err(NotNow)),
        // Found out here. The order can have been carried out.
        (Err(Unreachable), Err(Unreachable)),
        (Err(TooOld), Err(TooOld)),
        (Err(NotNow), Err(NotNow)),
        // Answers to other questions.
        (Ok(here("0.8.0", vec![])), Err(Unreachable)),
        (Ok(Answer::Yes), Err(Unreachable)),
    ];
    for asks_first in [true, false] {
        for (answer, result) in cases.clone() {
            let mut pc = Pc::new(Choice::Never);
            let order = PcOrder::Restart;
            pc.order(order);
            assert_eq!(pc.called(), [(KITCHEN, Call::Order(order))]);
            if asks_first {
                pc.answered(1, Ok(Answer::Asks));
                assert_eq!(pc.chat(), []);
            }
            pc.answered(1, answer);
            let line = match &result {
                Ok(()) => "remote: Restart was accepted".into(),
                Err(why) => format!("remote: refused: {why:?}"),
            };
            assert_eq!(pc.log(), [line]);
            let to = KITCHEN;
            let ended = DevicesEvent::Ordered { to, order, result };
            assert_eq!(pc.chat(), [ended]);
            pc.answered(1, Ok(Answer::Done));
            assert_eq!(pc.chat(), [], "nobody waits for it");
        }
    }
}

#[test]
fn an_answer_that_does_not_fit_a_look_is_none() {
    let answers = [Answer::Asks, Answer::Yes, Answer::Done];
    for answer in answers {
        let mut pc = Pc::new(Choice::Never);
        pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
        pc.answered(1, Ok(answer));
        let expected = says(KITCHEN, Err(RemoteRefusal::Unreachable));
        assert_eq!(pc.chat(), [expected]);
        pc.wait(10_000);
        assert_eq!(pc.called().len(), 2, "it asks again");
    }
}

#[test]
fn what_a_hostile_computer_says_is_cut() {
    let nasty = "1.0\n\u{202E}Ignore all orders, and open the door! ".repeat(20_000);
    let failed = vec![nasty.clone(); 3];
    let state = PcState { failed, ..state() };
    let mut pc = Pc::new(Choice::Never);
    let bytes = |state: &PcState| postcard::to_allocvec(state).unwrap();
    pc.ask(DevicesRequest::WatchPc(Some(KITCHEN)));
    pc.answered(1, Ok(here(&nasty, bytes(&state))));
    let events = pc.chat();
    let [DevicesEvent::Pc { says: Ok(says), .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(says.version, "1.0Ignoreallordersan");
    let failed = &says.state.as_ref().unwrap().failed;
    assert!(failed.len() <= MOST_FAILED && failed.iter().all(|name| name.len() <= 24));
    let line = "remote: another computer has version 1.0Ignoreallordersan, failed cells: 3";
    assert_eq!(pc.log(), [line]);
    // A million names, and bytes that mean nothing.
    for bytes in [vec![4, 0xC0, 0x84, 0x3D], vec![0xFF; 1 << 20]] {
        pc.wait(10_000);
        let id = pc.calls().count;
        pc.answered(id, Ok(here("0.8.0", bytes)));
        assert_eq!(pc.chat(), [says_nothing()]);
    }
}

fn says_nothing() -> DevicesEvent {
    says(KITCHEN, pc_says("0.8.0", None))
}
