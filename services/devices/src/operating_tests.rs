//! Two and three computers operate each other, with the real direct call, the real
//! rules and what is really in `UNIT.DAT`. Only the chat, the network and the storage
//! are played: docs/adr/0073-operate-another-evolos.md

mod session;

use std::time::Duration;

use evolos_device::PublicKey;
use evolos_protocol::{
    Changing, Choice, DevicesEvent, DevicesRequest, PcOrder, PcSays, PcState, RemoteAnswer,
    RemoteChoice, RemoteQuestion, RemoteRefusal, UpdateRequest, UpdateState,
};

use crate::managers_tests::Home;

const NAMES: [&str; 3] = ["", "Kitchen", "Office"];
const RESTART: PcOrder = PcOrder::Restart;
const AGREED: &str = "remote: agreed to Restart";

type Result<T> = core::result::Result<T, RemoteRefusal>;

/// The first computer is the active manager.
fn home(count: usize, operate: Choice) -> Home {
    let mut home = Home::with_unit(count, 1);
    for (who, name) in NAMES.iter().enumerate().take(count).skip(1) {
        home.join(who, name);
    }
    for at in 0..count {
        home.start_chat(at);
        home.allow_managers(at, operate);
    }
    home.pass(2);
    home.forget();
    home
}

fn state(at: usize) -> PcState {
    PcState {
        update: UpdateState::Newest,
        failed: vec![format!("part {at}")],
        seconds: 0,
        comes_back: true,
    }
}

impl Home {
    fn start_chat(&mut self, at: usize) {
        let now = self.now_of(at);
        let center = &mut self.pcs[at].center;
        center.set_version(format!("0.8.{at}"));
        let effects = center.chat_connected(now);
        self.follow(at, effects);
        self.pcs[at].says = Some(state(at));
        self.ask(at, DevicesRequest::MyState(state(at)));
    }

    fn allow_managers(&mut self, at: usize, operate: Choice) {
        let choice = RemoteChoice::new(Choice::Never, operate);
        self.ask(at, DevicesRequest::AllowRemote(choice));
    }

    fn key_of(&self, at: usize) -> PublicKey {
        self.pcs[at].center.own_key().unwrap()
    }

    fn forget(&mut self) {
        for pc in &mut self.pcs {
            pc.events.clear();
            pc.log.clear();
        }
    }

    fn order(&mut self, from: usize, to: usize, order: PcOrder) {
        let to = self.key_of(to);
        self.ask(from, DevicesRequest::OrderPc { to, order });
    }

    /// Everything that this one heard about its orders, and nothing twice.
    fn results(&mut self, at: usize) -> Vec<Result<()>> {
        let events = self.pcs[at]
            .events
            .extract_if(.., |event| matches!(event, DevicesEvent::Ordered { .. }));
        let results = events.map(|event| match event {
            DevicesEvent::Ordered { result, .. } => result,
            _ => unreachable!(),
        });
        results.collect()
    }

    /// Opens the page of the other one for a moment.
    fn look(&mut self, from: usize, to: usize) -> Result<PcSays> {
        let key = self.key_of(to);
        self.pcs[from].events.clear();
        self.ask(from, DevicesRequest::WatchPc(Some(key)));
        self.pass(9);
        self.ask(from, DevicesRequest::WatchPc(None));
        let events = &self.pcs[from].events;
        let mut says = events.iter().filter_map(|event| match event {
            DevicesEvent::Pc { key: of, says } if *of == key => Some(says.clone()),
            _ => None,
        });
        says.next_back().expect("the page always gets an answer")
    }

    /// The questions that a person sees here.
    fn cards(&mut self, at: usize) -> Vec<RemoteQuestion> {
        let events = &mut self.pcs[at].events;
        let cards = events.extract_if(.., |event| {
            matches!(event, DevicesEvent::RemoteQuestion(Some(_)))
        });
        let cards = cards.map(|event| match event {
            DevicesEvent::RemoteQuestion(Some(question)) => question,
            _ => unreachable!(),
        });
        cards.collect()
    }

    fn card(&mut self, at: usize) -> RemoteQuestion {
        let cards = self.cards(at);
        let [card] = &cards[..] else {
            panic!("{cards:?}");
        };
        card.clone()
    }

    fn say(&mut self, at: usize, number: u32, answer: RemoteAnswer) {
        self.ask(at, DevicesRequest::AnswerRemote { number, answer });
    }

    /// How often this one has agreed to restart.
    fn agreed(&self, at: usize) -> usize {
        self.pcs[at]
            .log
            .iter()
            .filter(|line| *line == AGREED)
            .count()
    }

    /// As its chat does it after the notice.
    fn start_again(&mut self, at: usize) {
        self.switch_off(at);
        self.switch_on(at);
        self.start_chat(at);
    }
}

#[test]
fn every_manager_sees_and_operates_every_other_one() {
    let mut home = home(3, Choice::Always);
    for (from, to) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        let says = home.look(from, to).unwrap();
        assert_eq!(says.version, format!("0.8.{to}"));
        assert_eq!(
            says.choice,
            RemoteChoice::new(Choice::Never, Choice::Always)
        );
        let seconds = home.now.as_secs();
        let there = says.state.unwrap();
        assert!((seconds - 10..=seconds).contains(&there.seconds.into()));
        assert_eq!(
            PcState {
                seconds: 0,
                ..there
            },
            state(to)
        );
        home.forget();
        home.order(from, to, PcOrder::Install);
        assert_eq!(home.results(from), [Ok(())]);
        let install = DevicesEvent::Update(UpdateRequest::Install);
        assert_eq!(home.pcs[to].events, [install], "{from} to {to}");
        let third = 3 - from - to;
        assert_eq!(home.pcs[third].events, [], "nobody else hears of it");
    }
}

/// They know from it where the others are, and that stays.
#[test]
fn without_the_active_one_the_others_operate_each_other() {
    let mut home = home(3, Choice::Always);
    home.switch_off(0);
    home.pass(20);
    home.forget();
    for (from, to) in [(1, 2), (2, 1)] {
        assert!(home.look(from, to).is_ok());
        home.order(from, to, RESTART);
        assert_eq!(home.results(from), [Ok(())]);
        assert_eq!(home.agreed(to), 1);
    }
    assert_eq!(home.look(1, 0), Err(RemoteRefusal::Unreachable));
    // The kitchen has just started, and nobody told it an address. It learns it as
    // soon as the other one calls.
    home.start_again(1);
    assert_eq!(home.look(1, 2), Err(RemoteRefusal::Unreachable));
    assert!(home.look(2, 1).is_ok());
    assert!(home.look(1, 2).is_ok());
}

#[test]
fn a_person_there_decides_with_ask() {
    for (from, to) in [(1, 0), (0, 1), (1, 2)] {
        let mut home = home(3, Choice::Ask);
        home.order(from, to, RESTART);
        let card = home.card(to);
        assert_eq!((&*card.from, card.seconds), (NAMES[from], Some(60)));
        home.say(to, card.number, RemoteAnswer::No);
        assert_eq!(home.results(from), [Err(RemoteRefusal::No)]);

        home.order(from, to, RESTART);
        home.pass(59);
        assert_eq!(home.results(from), []);
        home.pass(2);
        assert_eq!(home.results(from), [Err(RemoteRefusal::NoAnswer)]);
        assert_eq!((home.agreed(to), home.pcs[to].restarts), (0, 0));

        home.cards(to);
        home.order(from, to, RESTART);
        home.pass(50);
        let card = home.card(to);
        home.say(to, card.number, RemoteAnswer::Yes);
        assert_eq!(home.results(from), [Ok(())]);
        assert_eq!(home.agreed(to), 1);
    }
}

#[test]
fn never_asks_nobody_and_still_shows_how_it_is() {
    let mut home = home(2, Choice::Never);
    for (from, to) in [(0, 1), (1, 0)] {
        assert_eq!(home.look(from, to).unwrap().choice, RemoteChoice::default());
        home.forget();
        home.order(from, to, RESTART);
        assert_eq!(home.results(from), [Err(RemoteRefusal::Never)]);
        assert_eq!(home.pcs[to].events, []);
        assert_eq!(home.pcs[to].restarts, 0);
    }
}

/// The chat gets the notice and says nothing.
#[test]
fn a_computer_whose_chat_hangs_restarts_with_always_and_not_with_ask() {
    let mut home = home(3, Choice::Always);
    assert!(home.look(2, 1).unwrap().state.is_some());
    home.pcs[1].says = None;
    home.pass(2);
    let says = home.look(2, 1).unwrap();
    assert_eq!((&*says.version, says.state), ("0.8.1", None));
    home.order(2, 1, RESTART);
    assert_eq!(home.results(2), [Ok(())]);
    home.pass(4);
    assert_eq!(home.pcs[1].restarts, 0, "the answer arrives first");
    home.pass(2);
    assert_eq!(home.pcs[1].restarts, 1);
    home.start_again(1);
    home.pass(30);
    assert_eq!(home.look(2, 1).unwrap().version, "0.8.1", "it is back");
    assert_eq!(home.pcs[1].restarts, 0, "once");

    home.allow_managers(1, Choice::Ask);
    home.order(2, 1, RESTART);
    home.pass(120);
    assert_eq!(home.results(2), [Err(RemoteRefusal::NoAnswer)]);
    assert_eq!(home.pcs[1].restarts, 0);
}

#[test]
fn the_choice_is_there_after_a_restart_and_goes_with_the_unit() {
    let mut home = home(2, Choice::Never);
    let list = home.pcs[1].center.devices.save();
    let never = home.pcs[1].unit_file.clone();
    home.allow_managers(1, Choice::Always);
    home.pass(1);
    assert_eq!(
        home.pcs[1].center.devices.save(),
        list,
        "the list is the same"
    );
    let file = home.pcs[1].unit_file.clone();
    assert!(!file.is_empty() && file != never);
    home.start_again(1);
    home.pass(20);
    let always = RemoteChoice::new(Choice::Never, Choice::Always);
    assert_eq!(home.look(0, 1).unwrap().choice, always);
    let told = DevicesEvent::Remote {
        choice: always,
        was_asked: true,
        can_save: true,
    };
    assert!(home.pcs[1].events.contains(&told), "nobody is asked again");
    assert_eq!(home.pcs[1].unit_file, file);

    home.ask(1, DevicesRequest::LeaveUnit);
    home.pass(1);
    assert_eq!(home.pcs[1].unit_file, []);
    home.join(1, "Kitchen");
    home.pass(2);
    let told = DevicesEvent::Remote {
        choice: RemoteChoice::default(),
        was_asked: false,
        can_save: true,
    };
    assert_eq!(
        home.pcs[1]
            .events
            .iter()
            .rfind(|event| matches!(event, DevicesEvent::Remote { .. })),
        Some(&told)
    );
    home.order(0, 1, RESTART);
    assert_eq!(home.results(0), [Err(RemoteRefusal::Never)]);
}

#[test]
fn a_removed_manager_orders_nothing_although_it_does_not_know_it_yet() {
    let mut home = home(3, Choice::Always);
    home.pcs[2].is_on = false;
    let office = home.key_of(2);
    home.ask(0, DevicesRequest::RemoveManager(office));
    home.pass(2);
    home.pcs[2].is_on = true;
    home.forget();
    for to in [0, 1] {
        home.order(2, to, RESTART);
        home.pass(20);
        assert_eq!(home.results(2), [Err(RemoteRefusal::Unreachable)]);
        assert!(home.look(2, to).is_err());
        assert_eq!((home.pcs[to].restarts, home.agreed(to)), (0, 0));
        assert!(home.pcs[to].log.is_empty(), "nobody hears of it");
        // The other way round, too.
        home.order(to, 2, RESTART);
        assert_eq!(home.results(to), [Err(RemoteRefusal::Unreachable)]);
    }
    assert_eq!(home.agreed(2), 0);
}

#[test]
fn several_managers_work_at_the_same_time() {
    let mut home = home(3, Choice::Ask);
    // Each at another computer.
    let pairs = [(0, 1), (1, 2), (2, 0)];
    for (from, to) in pairs {
        home.order(from, to, PcOrder::Install);
    }
    for (from, to) in pairs {
        let card = home.card(to);
        assert_eq!(card.from, NAMES[from]);
        home.say(to, card.number, RemoteAnswer::Yes);
        assert_eq!(home.results(from), [Ok(())]);
    }
    // Both at the same one. There is one card at a time.
    home.order(1, 0, RESTART);
    home.order(2, 0, RESTART);
    assert_eq!(home.results(2), [Err(RemoteRefusal::NotNow)]);
    let card = home.card(0);
    assert_eq!(card.from, NAMES[1]);
    home.say(0, card.number, RemoteAnswer::Yes);
    assert_eq!(home.results(1), [Ok(())]);
    assert_eq!(home.agreed(0), 1);
}

/// The lines of the unit end then, but not the call.
#[test]
fn a_card_stays_open_while_the_active_manager_changes() {
    for (from, to) in [(1, 0), (0, 1), (1, 2), (2, 0)] {
        let mut home = home(3, Choice::Ask);
        home.order(from, to, RESTART);
        let card = home.card(to);
        let kitchen = home.key_of(1);
        home.ask(0, DevicesRequest::ChangeActive(kitchen));
        home.pass(10);
        let done = DevicesEvent::Changing(Changing::Done);
        assert!(home.pcs[0].events.contains(&done), "{from} to {to}");
        assert_eq!(home.results(from), []);
        assert_eq!(home.cards(to), [], "the same card");
        home.say(to, card.number, RemoteAnswer::Yes);
        assert_eq!(home.results(from), [Ok(())], "{from} to {to}");
        assert_eq!(home.agreed(to), 1);
    }
}

#[test]
fn a_takeover_in_the_middle_of_a_card_changes_nothing() {
    let mut home = home(3, Choice::Ask);
    home.order(1, 2, RESTART);
    let card = home.card(2);
    home.switch_off(0);
    home.pass(5);
    home.ask(2, DevicesRequest::TakeOver);
    home.pass(5);
    home.say(2, card.number, RemoteAnswer::Yes);
    assert_eq!(home.results(1), [Ok(())]);
    assert_eq!(home.agreed(2), 1);
}

#[test]
fn a_restart_in_the_middle_of_a_card_ends_it() {
    let mut home = home(2, Choice::Ask);
    home.order(0, 1, RESTART);
    let card = home.card(1);
    home.start_again(1);
    assert_eq!(home.results(0), [Err(RemoteRefusal::Unreachable)]);
    home.say(1, card.number, RemoteAnswer::Yes);
    home.pass(100);
    assert_eq!((home.agreed(1), home.pcs[1].restarts), (0, 0));
    // The one that asked goes away: the card goes too.
    home.order(0, 1, RESTART);
    let card = home.card(1);
    home.switch_off(0);
    assert_eq!(
        home.pcs[1].events.last(),
        Some(&DevicesEvent::RemoteQuestion(None))
    );
    home.say(1, card.number, RemoteAnswer::Yes);
    home.pass(100);
    assert_eq!((home.agreed(1), home.pcs[1].restarts), (0, 0));
}

/// Wherever the line breaks, the order happens once or never, and the person who gave
/// it reads which, or that nobody knows it.
#[test]
fn whatever_gets_lost_an_order_never_happens_twice() {
    let mut lost = 0;
    let mut unknown = 0;
    for (from, to) in [(0, 1), (1, 0), (1, 2)] {
        for who in [from, to] {
            for count in 0..8 {
                let mut home = home(3, Choice::Always);
                // The page has the button only after an answer.
                assert!(home.look(from, to).is_ok());
                home.breaks = Some((who, count));
                // In the middle of a change, too.
                if count % 2 == 1 {
                    let kitchen = home.key_of(1);
                    home.ask(0, DevicesRequest::ChangeActive(kitchen));
                }
                home.order(from, to, RESTART);
                home.pass(100);
                let results = home.results(from);
                let agreed = home.agreed(to);
                assert_eq!(home.pcs[to].restarts, agreed, "it does what it agreed to");
                match (&results[..], agreed) {
                    ([Ok(())], 1) => {}
                    ([Err(RemoteRefusal::Unreachable)], 0) => lost += 1,
                    ([Err(RemoteRefusal::Unreachable)], 1) => unknown += 1,
                    ([Err(RemoteRefusal::NotNow)], 0) => {}
                    other => panic!("{from} to {to}, {who} after {count}: {other:?}"),
                }
            }
        }
    }
    assert!(lost > 0 && unknown > 0, "{lost} {unknown}");
}

/// The one that is asked sees no difference between a manager that waits and one that
/// is gone without a word.
#[test]
fn a_network_that_is_cut_leaves_nothing_open() {
    let mut home = home(3, Choice::Ask);
    home.order(1, 2, RESTART);
    let card = home.card(2);
    home.split();
    home.pass(1);
    assert_eq!(home.results(1), [Err(RemoteRefusal::Unreachable)]);
    assert_eq!(home.look(1, 2), Err(RemoteRefusal::Unreachable));
    home.say(2, card.number, RemoteAnswer::Yes);
    assert_eq!(home.agreed(2), 0);
    home.is_split = false;
    home.pass(60);
    assert!(home.look(1, 2).is_ok());
    home.order(1, 2, RESTART);
    let next = home.card(2);
    assert_ne!(next.number, card.number);
    assert!(home.now > Duration::from_secs(60));
}
