//! One EvolOS, and somebody on its line who says whatever they like, word for
//! word.

use super::*;
use serde::Serialize;

use crate::apart::{FromLeader, ToLeader};

/// An EvolOS with devices or without them, and what the other side of its line
/// says, word for word.
pub(super) struct Alone {
    pub(super) apart: Apart,
    at: usize,
    other: PublicKey,
}

impl Alone {
    /// The first PC with the devices. The second one has the role, the third not.
    pub(super) fn leader() -> Alone {
        let mut apart = Apart::new(3, 2);
        for thing in 0..2 {
            apart.say(thing, "a heater", Harm::Possible);
        }
        apart.pass(1);
        let [kitchen, attic] = [1, 2].map(|at| apart.home.own_key(at));
        let center = apart.center(0);
        center.devices.seat_mut().run_on(kitchen);
        center.fake = Some(FakeLine {
            ways: vec![(kitchen, WAY), (attic, WAY + 1)],
            said: Vec::new(),
        });
        let mut alone = Alone {
            apart,
            at: 0,
            other: kitchen,
        };
        alone.go_on();
        alone
    }

    /// The second PC runs Automation, and the first one has the devices.
    pub(super) fn member() -> Alone {
        let mut apart = Apart::new(2, 1);
        let [leader, kitchen] = [0, 1].map(|at| apart.home.own_key(at));
        apart.center(0).devices.seat_mut().run_on(kitchen);
        let record = apart.center(0).devices.seat().follower().unwrap().write();
        let center = apart.center(1);
        let seat = center.devices.seat_mut();
        seat.copy_follower(&record, leader).unwrap();
        center.fake = Some(FakeLine {
            ways: vec![(leader, WAY)],
            said: Vec::new(),
        });
        let mut alone = Alone {
            apart,
            at: 1,
            other: leader,
        };
        alone.go_on();
        alone
    }

    pub(super) fn fake(&mut self) -> &mut FakeLine {
        let at = self.at;
        self.apart.center(at).fake.as_mut().unwrap()
    }

    fn number(&mut self) -> u32 {
        let at = self.at;
        let seat = self.apart.center(at).devices.seat();
        seat.follower().unwrap().number()
    }

    pub(super) fn go_on(&mut self) -> Vec<Vec<u8>> {
        let at = self.at;
        let now = self.apart.home.now_of(at);
        for _ in 0..3 {
            let effects = self.apart.center(at).go_on(now);
            self.apart.home.follow(at, effects);
        }
        let said = core::mem::take(&mut self.fake().said).into_iter();
        said.map(|(_, data)| data).collect()
    }

    fn send_bytes(&mut self, from: PublicKey, data: &[u8]) -> Vec<Vec<u8>> {
        let at = self.at;
        let now = self.apart.home.now_of(at);
        let effects = self.apart.center(at).message(from, data, now);
        self.apart.home.follow(at, effects);
        self.go_on()
    }

    pub(super) fn send(&mut self, message: &impl Serialize) -> Vec<Vec<u8>> {
        let data = postcard::to_allocvec(message).unwrap();
        self.send_bytes(self.other, &data)
    }

    pub(super) fn pass(&mut self, seconds: u64) -> Vec<Vec<u8>> {
        self.apart.home.now += Duration::from_secs(seconds);
        self.go_on()
    }

    pub(super) fn begin(&mut self, stream: u32) -> Vec<FromLeader> {
        let number = self.number();
        from_leader(self.send(&ToLeader::Begin { number, stream }))
    }

    fn wish(&mut self, stream: u32, id: u32, thing: usize) -> Vec<FromLeader> {
        let thing = self.apart.light(thing);
        let on = true;
        from_leader(self.send(&ToLeader::Wish {
            stream,
            id,
            thing,
            on,
        }))
    }

    pub(super) fn answer(&mut self, stream: u32, number: u32) -> Vec<FromLeader> {
        let agreed = true;
        from_leader(self.send(&ToLeader::Answer {
            stream,
            number,
            agreed,
        }))
    }

    /// The number of the question in these messages.
    pub(super) fn asked(&mut self, stream: u32, id: u32, thing: usize) -> u32 {
        let said = self.wish(stream, id, thing);
        let mut questions = said.iter().filter_map(|message| match message {
            FromLeader::Question { question, .. } => question.as_ref(),
            FromLeader::Event { .. } | FromLeader::Taken { .. } => None,
        });
        questions.next().expect("a question").number
    }
}

fn from_leader(said: Vec<Vec<u8>>) -> Vec<FromLeader> {
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    said.collect()
}

fn to_leader(said: Vec<Vec<u8>>) -> Vec<ToLeader> {
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    said.collect()
}

#[test]
fn a_member_without_the_role_gets_nothing() {
    let mut alone = Alone::leader();
    let attic = alone.apart.home.own_key(2);
    let number = alone.number();
    let stream = 1;
    let wish = ToLeader::Wish {
        stream,
        id: 1,
        thing: alone.apart.light(0),
        on: true,
    };
    let answer = ToLeader::Answer {
        stream,
        number: (1 << 31) + 1,
        agreed: true,
    };
    let state = ToLeader::State {
        stream,
        data: b"lies".into(),
        last: true,
    };
    let all = [
        ToLeader::Begin { number, stream },
        wish,
        state,
        ToLeader::Heard { stream, count: 9 },
        answer,
    ];
    let send_all = |alone: &mut Alone, from| {
        for message in &all {
            let data = postcard::to_allocvec(message).unwrap();
            assert!(alone.send_bytes(from, &data).is_empty(), "{message:?}");
        }
    };
    send_all(&mut alone, attic);
    // Also while the right one is there.
    assert_eq!(alone.begin(stream).len(), 4);
    let question = alone.asked(stream, 1, 0);
    assert_eq!(question, (1 << 31) + 1);
    send_all(&mut alone, attic);
    send_all(&mut alone, PublicKey([5; 32]));
    alone.pass(1);
    assert!(!alone.apart.is_on(0));
    assert_eq!(alone.apart.kept(0), b"");
    alone.answer(stream, question);
    assert!(alone.apart.is_on(0));
}

#[test]
fn what_belongs_to_another_visit_does_not_count() {
    let mut alone = Alone::leader();
    let number = alone.number();
    // Before the beginning, and with an older or a newer record.
    assert!(alone.wish(0, 1, 0).is_empty());
    for number in [number - 1, number + 1] {
        assert!(
            alone
                .send(&ToLeader::Begin { number, stream: 1 })
                .is_empty()
        );
    }
    alone.begin(1);
    assert_eq!(alone.begin(2).len(), 4, "everything anew");
    assert!(alone.wish(1, 1, 0).is_empty());
    let question = alone.asked(2, 1, 0);
    alone.answer(1, question);
    for wrong in [0, 1, question + 1, question - (1 << 31)] {
        alone.answer(2, wrong);
    }
    assert!(!alone.apart.is_on(0));
    alone.begin(3);
    alone.answer(3, question);
    alone.answer(2, question);
    assert!(!alone.apart.is_on(0));
    // After a minute.
    let question = alone.asked(3, 1, 0);
    let said = from_leader(alone.pass(60));
    let is_over = |message: &FromLeader| {
        matches!(
            message,
            FromLeader::Question {
                question: None,
                stream: 3
            }
        )
    };
    assert!(said.iter().any(is_over), "{said:?}");
    alone.answer(3, question);
    assert!(!alone.apart.is_on(0));
    // Twice.
    let question = alone.asked(3, 2, 0);
    alone.answer(3, question);
    assert!(alone.apart.is_on(0));
    alone.apart.home.things[0].0.is_silent = count_switches;
    SWITCHED.set(0);
    alone.answer(3, question);
    assert_eq!(SWITCHED.get(), 0);
    // Another line.
    let question = alone.asked(3, 3, 1);
    alone.fake().ways[0].1 += 5;
    alone.answer(3, question);
    alone.go_on();
    alone.answer(3, question);
    // The question went with its line, whatever comes later.
    alone.fake().ways[0].1 -= 5;
    alone.answer(3, question);
    assert!(!alone.apart.is_on(1));
}

#[test]
fn nobody_is_asked_before_they_see_the_newest_names() {
    let mut alone = Alone::leader();
    alone.begin(1);
    // Nothing repairs it by itself.
    alone.apart.home.split();
    let kitchen = alone.other;
    let seat = alone.apart.center(0).devices.seat_mut();
    let newest = seat.seen(kitchen).has.take();
    assert_eq!(newest, seat.unit().map(|unit| unit.role.version));
    let is_question = |message: &FromLeader| matches!(message, FromLeader::Question { .. });
    let said = alone.wish(1, 1, 0);
    assert!(
        !said.is_empty() && !said.iter().any(is_question),
        "{said:?}"
    );
    let seat = alone.apart.center(0).devices.seat_mut();
    seat.seen(kitchen).has = newest;
    assert!(from_leader(alone.go_on()).iter().any(is_question));
}

#[test]
fn a_thousand_wishes_at_once_are_four() {
    let mut alone = Alone::leader();
    alone.begin(1);
    let count = u8::MAX;
    alone.send(&ToLeader::Heard { stream: 1, count });
    // The other one never takes an answer, so nothing piles up on the way either.
    let mut said = 0;
    for id in 0..1000 {
        said += alone.wish(1, id, 0).len();
    }
    assert!(said <= usize::from(ON_WAY) + 1, "{said}");
    let count = ON_WAY;
    let mut rest = 0;
    for _ in 0..100 {
        rest += alone.send(&ToLeader::Heard { stream: 1, count }).len();
    }
    assert!(rest <= MAX_WISHES, "{rest} answers waited");
    let begin = alone.begin(2);
    assert_eq!(begin.len(), 4, "the line is as good as before");
    alone.asked(2, 1, 0);
    let mut alone = Alone::leader();
    alone.begin(1);
    alone.apart.home.things[0].0.is_silent = |_| true;
    let device = alone.apart.home.things[0].0.key();
    alone.apart.home.ask(
        0,
        DevicesRequest::Say {
            device,
            function: LIGHT.into(),
            said: Said {
                about: String::new(),
                harm: Harm::Harmless,
            },
        },
    );
    for id in 0..1000 {
        alone.wish(1, id, 0);
    }
    let devices = &alone.apart.center(0).devices;
    let numbers = (1 << 31)..(1 << 31) + 1100;
    let device = &devices.all[0];
    let open = numbers.filter(|number| device.has_wish(*number)).count();
    assert_eq!(open, MAX_WISHES);
}

#[test]
fn what_nobody_understands_is_skipped() {
    let mut alone = Alone::leader();
    alone.begin(1);
    let kitchen = alone.other;
    let mut chance = Chance(3);
    for _ in 0..2000 {
        let length = chance.below(40);
        let mut data: Vec<u8> = (0..length).map(|_| chance.below(256) as u8).collect();
        // Most of them look like something.
        if let Some(first) = data.first_mut() {
            *first %= 7;
        }
        // But not like a new beginning.
        if data.first() != Some(&0) {
            alone.send_bytes(kitchen, &data);
        }
    }
    let heard = postcard::to_allocvec(&ToLeader::Heard {
        stream: 1,
        count: u8::MAX,
    });
    let heard = heard.unwrap();
    alone.send_bytes(kitchen, &[&heard[..], &[0]].concat());
    alone.send_bytes(kitchen, &heard);
    assert!(!alone.apart.is_on(0) && !alone.apart.is_on(1));
    alone.asked(1, 1, 0);
}

fn state(stream: u32, data: &[u8], last: bool) -> ToLeader {
    let data = data.into();
    ToLeader::State { stream, data, last }
}

#[test]
fn a_flood_of_states_reaches_the_stick_every_ten_seconds() {
    let mut alone = Alone::leader();
    alone.begin(1);
    let changes = |alone: &mut Alone| alone.apart.center(0).devices.seat().changes();
    let before = changes(&mut alone);
    for second in 0..60 {
        for number in 0..20 {
            alone.send(&state(1, &[second, number], true));
        }
        alone.pass(1);
    }
    assert_eq!(changes(&mut alone) - before, 7, "one at once");
    alone.pass(10);
    assert_eq!(alone.apart.kept(0), [59, 19]);

    // Half of one, and then a new beginning.
    alone.send(&state(1, b"half", false));
    alone.begin(2);
    alone.send(&state(2, b"whole", true));
    alone.pass(10);
    assert_eq!(alone.apart.kept(0), b"whole");
    let part = [7; 700];
    for _ in 0..100 {
        alone.send(&state(2, &part, false));
    }
    alone.send(&state(2, b"end", true));
    alone.pass(20);
    assert_eq!(alone.apart.kept(0), b"whole");
}

/// Half a state of one Automation says nothing about the next one of another.
#[test]
fn half_a_state_costs_only_whoever_sent_it() {
    let mut alone = Alone::leader();
    alone.begin(1);
    alone.send(&state(1, b"half", false));
    let me = alone.apart.home.own_key(0);
    alone.apart.center(0).devices.seat_mut().run_on(me);
    alone.go_on();
    alone.apart.keep(0, b"whole");
    alone.pass(20);
    assert_eq!(alone.apart.kept(0), b"whole");
}

fn event(stream: u32, event: ControlEvent) -> FromLeader {
    FromLeader::Event {
        stream,
        sent: Duration::from_secs(5),
        event,
    }
}

#[test]
fn a_member_sends_a_state_every_two_seconds_and_only_if_somebody_listens() {
    let mut alone = Alone::member();
    let stream = 1;
    alone.apart.keep(1, b"first");
    assert!(alone.pass(5).is_empty(), "nobody has answered");
    alone.send(&event(stream, ControlEvent::Active(true)));
    let mut sent = Vec::new();
    for second in 0..60 {
        for number in 0..20 {
            alone.apart.keep(1, &[second, number]);
        }
        sent.extend(to_leader(alone.pass(1)));
        alone.send(&FromLeader::Taken { stream });
    }
    let is_state = |message: &&ToLeader| matches!(message, ToLeader::State { .. });
    let count = sent.iter().filter(is_state).count();
    assert!((29..=31).contains(&count), "{count}");
    let long = vec![9; 1999];
    alone.apart.keep(1, &long);
    let long = written(&long);
    let sent = to_leader(alone.pass(2));
    let parts = [&long[..700], &long[700..1400], &long[1400..]];
    let lasts = [false, false, true];
    let expected = parts.iter().zip(lasts);
    let expected: Vec<_> = expected.map(|(part, last)| state(1, part, last)).collect();
    assert_eq!(sent, expected);
}

/// It waits in the network until it has left. More of them would end the line.
#[test]
fn a_state_waits_until_the_last_one_has_arrived() {
    let mut alone = Alone::member();
    alone.send(&event(1, ControlEvent::Active(true)));
    let mut sent = Vec::new();
    for second in 0..20 {
        alone.apart.keep(1, &[second]);
        sent.extend(to_leader(alone.pass(1)));
    }
    let is_state = |message: &&ToLeader| matches!(message, ToLeader::State { .. });
    assert_eq!(sent.iter().filter(is_state).count(), 1);
    // It only looks at the clock again once the other one has said so.
    let now = alone.apart.home.now_of(1);
    let deadline = |alone: &mut Alone| alone.apart.center(1).deadline(now).unwrap();
    assert!(deadline(&mut alone) > now);
    for stream in [0, 2] {
        assert!(alone.send(&FromLeader::Taken { stream }).is_empty());
    }
    let newest = state(1, &written(&[19]), true);
    let sent = alone.send(&FromLeader::Taken { stream: 1 });
    assert_eq!(to_leader(sent), [newest]);
}

#[test]
fn a_leader_that_lies_only_reaches_the_automation_that_listens() {
    let mut alone = Alone::member();
    let mind = |alone: &mut Alone| {
        alone.apart.listen(1);
        core::mem::take(&mut alone.apart.minds[1].heard)
    };
    alone.send(&event(1, ControlEvent::Active(true)));
    mind(&mut alone);
    alone.go_on();
    let open = 3;
    let thing = alone.apart.light(0);
    alone.apart.minds[1].open.insert(open);
    let on = true;
    alone.apart.tell(
        1,
        ControlRequest::Switch {
            id: open,
            thing: thing.clone(),
            on,
        },
    );
    let wish = ToLeader::Wish {
        stream: 1,
        id: open,
        thing: thing.clone(),
        on,
    };
    assert_eq!(to_leader(alone.go_on()), [wish]);
    // None of these has a meaning here.
    let lies = [
        event(2, ControlEvent::Active(true)),
        event(0, ControlEvent::Complete),
        event(1, ControlEvent::Active(false)),
        event(1, ControlEvent::Away),
        event(1, ControlEvent::Switched { id: 4, on }),
        event(1, ControlEvent::Waiting { id: 4 }),
        event(
            1,
            ControlEvent::State {
                data: b"lies".into(),
                last: true,
            },
        ),
    ];
    for lie in &lies {
        alone.send(lie);
    }
    assert_eq!(mind(&mut alone), []);
    let problem = ControlProblem::Passive;
    let refused = event(1, ControlEvent::Failed { id: open, problem });
    alone.send(&refused);
    alone.send(&refused);
    let problem = ControlProblem::Busy;
    assert_eq!(
        mind(&mut alone),
        [ControlEvent::Failed { id: open, problem }],
        "it only hands over the devices"
    );

    // An Automation that does not read, and a leader that does not wait.
    for _ in 0..5000 {
        alone.send(&event(1, ControlEvent::Gone(thing.clone())));
    }
    assert!(mind(&mut alone).len() <= usize::from(ON_WAY) + 1);
    // Somebody else, although the message is right.
    let data = postcard::to_allocvec(&event(1, ControlEvent::Complete)).unwrap();
    alone.send_bytes(PublicKey([5; 32]), &data);
    assert_eq!(mind(&mut alone), []);
}

#[test]
fn a_wish_that_no_message_can_hold_fails_here() {
    let mut alone = Alone::member();
    alone.send(&event(1, ControlEvent::Active(true)));
    alone.apart.listen(1);
    alone.go_on();
    let thing = ThingId {
        owner: [7; 16],
        name: "x".repeat(900),
    };
    alone.apart.minds[1].open.insert(1);
    let (id, on) = (1, true);
    alone
        .apart
        .tell(1, ControlRequest::Switch { id, thing, on });
    assert!(alone.go_on().is_empty());
    alone.apart.listen(1);
    let ends = alone.apart.minds[1].ends();
    assert_eq!(ends, [(1, Err(ControlProblem::Unknown))]);
}
