//! Direct calls between several EvolOS, with the real encryption, and others that
//! want to do harm.

use super::*;
use crate::tests::{Home, Note, address};
use evolos_protocol::{Choice, PcOrder, RemoteChoice};

const RESTART: Question = Question::Order(PcOrder::Restart);
const STEP: Duration = Duration::from_millis(250);

type Told = Result<Answer, RemoteRefusal>;

mod session;

fn here() -> Answer {
    Answer::Here {
        level: crate::LEVEL,
        version: "0.8.0".into(),
        choice: RemoteChoice::new(Choice::Always, Choice::Ask),
        state: Vec::from([1, 2, 3]),
    }
}

impl Home {
    /// What it sends stays on its way.
    fn begin_call(&mut self, from: usize, to: usize, call: &Question) -> u32 {
        self.has_calls = true;
        let key = self.key(to);
        let pc = &mut self.pcs[from];
        let called = pc.managers.call(key, call, &pc.me, self.now);
        let (number, acts) = called.expect("it knows where the other one is");
        self.carry(from, acts);
        number
    }

    /// Until the other side has the question.
    fn call(&mut self, from: usize, to: usize, call: &Question) -> u32 {
        let number = self.begin_call(from, to, call);
        self.deliver();
        number
    }

    /// To the last question that arrived there.
    fn answer(&mut self, pc: usize, answer: &Answer) {
        let id = self.pcs[pc].asked.last().expect("a question").0;
        let acts = self.pcs[pc].managers.answer(id, answer, self.now);
        self.carry(pc, acts);
        self.deliver();
    }

    /// The question arrived once, and nothing else happened there.
    fn assert_asked(&mut self, pc: usize, from: usize, call: &Question) {
        let key = self.key(from);
        let asked = core::mem::take(&mut self.pcs[pc].asked);
        assert_eq!(asked.len(), 1);
        assert_eq!((asked[0].1, &asked[0].2), (key, call));
        self.pcs[pc].asked = asked;
    }

    fn answers(&mut self, pc: usize) -> Vec<(u32, Told)> {
        let answered = core::mem::take(&mut self.pcs[pc].answered);
        answered.into_iter().map(|(id, _, it)| (id, it)).collect()
    }

    fn direct_lines(&self) -> usize {
        let lines = self.pcs.iter().flat_map(|pc| &pc.managers.lines);
        lines.filter(|line| line.is_direct()).count()
    }

    /// The number of the only direct connection.
    fn direct_line(&self, pc: usize) -> u32 {
        let mut lines = self.pcs[pc].managers.lines.iter();
        lines.find(|line| line.is_direct()).expect("a call").id
    }

    fn is_connected(&self, one: usize, other: usize) -> bool {
        let has = |from: usize, to| {
            let mut lines = self.pcs[from].managers.lines.iter();
            lines.any(|line| line.other() == Some(self.key(to)))
        };
        has(one, other) && has(other, one)
    }

    fn sent_on(&self, pc: usize, id: u32) -> usize {
        let mut sent = self.pcs[pc].sent.iter();
        sent.find(|(one, _)| *one == id)
            .map_or(0, |(_, count)| *count)
    }

    /// Sends whatever it likes in place of the next question or answer.
    fn say_directly(&mut self, pc: usize, plain: &[u8]) {
        let id = self.direct_line(pc);
        let mut lines = self.pcs[pc].managers.lines.iter_mut();
        let State::Direct(direct) = &mut lines.find(|line| line.id == id).unwrap().state else {
            unreachable!("it is direct");
        };
        let secured = match &mut **direct {
            Direct::Asked(asked) => &mut asked.secured,
            Direct::Asking(asking) => match &mut asking.stage {
                Stage::Waiting(secured) => secured,
                _ => panic!("the other side has not answered yet"),
            },
            Direct::Passed(_) => panic!("somebody else has it"),
        };
        let data = secured.encrypt(plain);
        self.network(pc, UnitConnectionRequest::Send { id, data });
        self.deliver();
    }

    fn seconds(&mut self, seconds: u32) {
        self.pass(seconds * 4);
    }

    /// Somebody who is only a key and a cable, on the line with this number.
    fn stranger(&mut self, pc: usize, to: usize, first: &[u8]) -> usize {
        let before = self.total_sent(to);
        let id = 5000;
        let open = UnitConnectionRequest::Open {
            id,
            to: address(to),
        };
        self.network(pc, open);
        let data = frame(first);
        self.network(pc, UnitConnectionRequest::Send { id, data });
        self.deliver();
        self.total_sent(to) - before
    }

    fn total_sent(&self, pc: usize) -> usize {
        self.pcs[pc].sent.iter().map(|(_, count)| count).sum()
    }

    fn first_message(&self, pc: usize, to: usize, what: u8) -> Vec<u8> {
        let started = Call::new(&self.pcs[pc].me, &self.key(to).0, crate::tests::random);
        let (_, first) = started.ok().unwrap();
        [&[what], &first[..]].concat()
    }
}

#[test]
fn every_manager_calls_every_other_one() {
    let mut home = Home::together(3);
    let lines = home.calls();
    for from in 0..3 {
        for to in (0..3).filter(|to| *to != from) {
            for (call, answer) in [
                (Question::Look, here()),
                (RESTART, Answer::Done),
                (RESTART, Answer::Refused(RemoteRefusal::Never)),
            ] {
                let number = home.call(from, to, &call);
                home.assert_asked(to, from, &call);
                assert_eq!(home.answers(from), []);
                home.answer(to, &answer);
                assert_eq!(home.answers(from), [(number, Ok(answer))]);
                assert_eq!(home.direct_lines(), 0);
                assert_eq!(home.pcs[to].gone, []);
                home.pcs[to].asked.clear();
            }
        }
    }
    assert_eq!(home.calls(), lines + 18);
    assert!(home.is_connected(0, 1) && home.is_connected(0, 2));
    assert!(!home.is_connected(1, 2), "a call is no line of the unit");
}

/// The main purpose: also the ones that only follow reach each other.
#[test]
fn without_the_active_one_the_others_still_reach_each_other() {
    let mut home = Home::together(3);
    home.turn_off(0);
    home.seconds(60);
    for (from, to) in [(1, 2), (2, 1)] {
        let number = home.call(from, to, &RESTART);
        home.answer(to, &Answer::Done);
        assert_eq!(home.answers(from), [(number, Ok(Answer::Done))]);
    }
    assert_eq!(home.active(), [(0, 1)], "nobody took over for that");
}

#[test]
fn a_person_there_has_a_minute() {
    let mut home = Home::together(2);
    let number = home.call(0, 1, &RESTART);
    home.seconds(1);
    home.answer(1, &Answer::Asks);
    assert_eq!(home.answers(0), [(number, Ok(Answer::Asks))]);
    home.seconds(61);
    home.answer(1, &Answer::Refused(RemoteRefusal::NoAnswer));
    let refused = Answer::Refused(RemoteRefusal::NoAnswer);
    assert_eq!(home.answers(0), [(number, Ok(refused))]);
    assert_eq!((home.direct_lines(), home.pcs[1].gone.len()), (0, 0));
}

#[test]
fn nobody_waits_forever() {
    // Without a word, and with a card that nobody answers.
    for (asks, seconds) in [(false, 8), (true, 70)] {
        let mut home = Home::together(2);
        let number = home.call(0, 1, &RESTART);
        if asks {
            home.answer(1, &Answer::Asks);
            home.answers(0);
        }
        home.pass(seconds * 4 - 1);
        assert_eq!((home.answers(0), home.pcs[1].gone.len()), (Vec::new(), 0));
        home.pass(1);
        let failed = Err(RemoteRefusal::Unreachable);
        assert_eq!(home.answers(0), [(number, failed)]);
        let id = home.pcs[1].asked[0].0;
        assert_eq!(home.pcs[1].gone, [id]);
        // Too late, and only once.
        home.answer(1, &Answer::Done);
        home.seconds(100);
        assert_eq!((home.answers(0), home.pcs[1].gone.len()), (Vec::new(), 1));
        assert_eq!(home.direct_lines(), 0);
        assert!(home.is_connected(0, 1));
    }
}

/// Nobody has to agree to a look. Whoever says so would only keep this manager from
/// calling the others.
#[test]
fn a_look_waits_for_no_person() {
    let mut home = Home::together(3);
    for _ in 0..8 {
        let number = home.call(0, 1, &Question::Look);
        home.answer(1, &Answer::Asks);
        let failed = Err(RemoteRefusal::Unreachable);
        assert_eq!(home.answers(0), [(number, failed)]);
        assert_eq!(home.direct_lines(), 0);
    }
    let number = home.call(0, 2, &RESTART);
    home.answer(2, &Answer::Done);
    assert_eq!(home.answers(0), [(number, Ok(Answer::Done))]);
}

/// Somebody who only knows the address keeps the connection open.
#[test]
fn the_other_side_does_not_wait_forever_either() {
    // The question is there, and all is said.
    for (last, seconds) in [(None, 80), (Some(Answer::Done), 8)] {
        let mut home = Home::together(2);
        home.call(0, 1, &RESTART);
        // Its power goes, and the network does not say so.
        let id = home.pcs[1].asked[0].0;
        let of = home.other_end(1, id).unwrap();
        home.pcs[0].managers.lines.retain(|line| line.id != of.1);
        if let Some(answer) = &last {
            home.answer(1, answer);
        }
        home.pass(seconds * 4 - 1);
        assert_eq!((home.direct_lines(), home.pcs[1].gone.len()), (1, 0));
        home.pass(1);
        assert_eq!(home.direct_lines(), 0);
        let gone = if last.is_none() { &[id][..] } else { &[] };
        assert_eq!(home.pcs[1].gone, gone);
        let close = UnitConnectionRequest::Close { id };
        assert!(home.pcs[1].requests.contains(&close));
    }
}

#[test]
fn a_number_that_nobody_waits_for_does_nothing() {
    let mut home = Home::together(2);
    let number = home.call(0, 1, &RESTART);
    let id = home.pcs[1].asked[0].0;
    for (pc, id) in [(1, id + 1), (1, 7), (0, number), (0, id)] {
        let acts = home.pcs[pc].managers.answer(id, &Answer::Done, home.now);
        assert_eq!(acts, []);
    }
    let lines = home.pcs[1].managers.lines.iter();
    let ids: Vec<u32> = lines.map(|line| line.id).filter(|one| *one != id).collect();
    for id in ids {
        let acts = home.pcs[1].managers.answer(id, &Answer::Done, home.now);
        assert_eq!(acts, [], "a line of the unit");
    }
    assert_eq!(home.answers(0), []);
    // The last answer is really the last one.
    home.answer(1, &Answer::Done);
    home.answer(1, &Answer::Refused(RemoteRefusal::No));
    assert_eq!(home.answers(0), [(number, Ok(Answer::Done))]);
}

#[test]
fn only_four_calls_at_the_same_time() {
    let mut home = Home::together(2);
    let numbers: Vec<u32> = (0..4).map(|_| home.call(0, 1, &Question::Look)).collect();
    assert_eq!((home.pcs[1].asked.len(), home.answers(0).len()), (4, 0));
    let more = home.call(0, 1, &RESTART);
    assert!(!numbers.contains(&more));
    assert_eq!(home.answers(0), [(more, Err(RemoteRefusal::NotNow))]);
    // The other direction is not full.
    home.call(1, 0, &RESTART);
    home.answer(0, &Answer::Done);
    assert_eq!(home.answers(1).len(), 1);
    home.answer(1, &here());
    assert_eq!(home.answers(0), [(numbers[3], Ok(here()))]);
    home.call(0, 1, &RESTART);
    assert_eq!(home.pcs[1].asked.len(), 5);
}

#[test]
fn whoever_is_unknown_or_this_one_has_no_place() {
    let mut home = Home::together(2);
    let own = home.key(0);
    for key in [own, PublicKey([9; 32])] {
        let pc = &mut home.pcs[0];
        let called = pc.managers.call(key, &RESTART, &pc.me, home.now);
        assert_eq!(called.err(), Some(NoPlace));
    }
}

#[test]
fn without_a_network_the_answer_comes_at_once() {
    let mut home = Home::together(2);
    let waiting = home.call(0, 1, &RESTART);
    let pc = &mut home.pcs[0];
    let acts = pc.managers.network_lost(&mut pc.note, home.now);
    home.carry(0, acts);
    let failed = || Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(0), [(waiting, failed())]);
    let number = home.begin_call(0, 1, &RESTART);
    assert_eq!(home.answers(0), [(number, failed())]);
}

/// 4.4 of the plan: a stranger, a removed manager and one of another unit.
#[test]
fn whoever_is_no_manager_of_the_unit_gets_not_one_byte() {
    for to in [0, 1] {
        // It never joined, or it has a unit of its own with the same name.
        for has_unit in [false, true] {
            let mut home = Home::founded(3);
            home.join(1);
            if has_unit {
                home.pcs[2].note.seat.start("Home", Some([8; 16]));
                home.pass(4);
            }
            home.has_calls = true;
            let first = home.first_message(2, to, DIRECT);
            assert_eq!(home.stranger(2, to, &first), 0);
            assert_eq!(home.other_end(2, 5000), None, "it is over");
            assert_eq!((home.pcs[to].asked.len(), home.direct_lines()), (0, 0));
        }
    }
}

#[test]
fn a_manager_that_does_not_know_that_it_was_removed_gets_not_one_byte() {
    let mut home = Home::together(3);
    let key = home.key(2);
    home.order(0, Order::Remove(key));
    home.pass(4);
    assert!(home.pcs[2].note.seat.unit().is_some(), "it still believes");
    for to in [1, 0] {
        let before = home.total_sent(to);
        let number = home.call(2, to, &RESTART);
        assert_eq!(home.total_sent(to), before);
        assert_eq!(home.answers(2), [(number, Err(RemoteRefusal::Unreachable))]);
        assert_eq!(home.pcs[to].asked, []);
    }
}

#[test]
fn only_the_active_one_lets_somebody_in_or_gives_the_list() {
    let mut home = Home::together(3);
    // A manager of the unit that takes the wrong one for the active one.
    for what in [TO_VISIT, TO_MEET, 0, 4] {
        let mut home = Home::together(3);
        let first = home.first_message(2, 1, what);
        assert_eq!(home.stranger(2, 1, &first), 0, "{what}");
        assert_eq!(home.other_end(2, 5000), None);
    }
    // Also if a person allowed it while this one was still active.
    home.order(0, Order::Allow("Attic".into()));
    let third = home.key(1);
    home.pcs[0].note.seat.lead(third, 2, 0);
    let started = Meeting::call(&home.pcs[2].me, crate::tests::random);
    let (_, first) = started.ok().unwrap();
    let first = [&[TO_MEET], &first[..]].concat();
    assert_eq!(home.stranger(2, 0, &first), 0);
}

/// The list and the key in it stay on the lines of the unit, whatever happens during
/// the call.
#[test]
fn a_direct_call_never_carries_a_byte_of_the_list() {
    for (from, to) in [(0, 1), (1, 0), (1, 2)] {
        let mut home = Home::together(3);
        home.call(from, to, &RESTART);
        home.answer(to, &Answer::Asks);
        let [here, there] = [from, to].map(|pc| (pc, home.direct_line(pc)));
        for text in ["bread", "eggs"] {
            home.write(0, text);
            home.pcs[0].note.seat.load_follower(&[]).unwrap();
            home.pcs[0].note.seat.keep(text.into());
            home.seconds(15);
            assert_eq!(home.texts(), [text; 3]);
        }
        // The first message and the question, its answer and that a person is asked.
        for (pc, id) in [here, there] {
            assert_eq!(home.sent_on(pc, id), 2);
        }
        home.answer(to, &Answer::Done);
        assert_eq!(home.answers(from).len(), 2);
    }
}

/// Neither for the picture of the unit nor for the search for the active one.
#[test]
fn a_direct_call_does_not_count_as_a_line() {
    let mut home = Home::together(3);
    home.turn_off(0);
    let show = |home: &Home| home.pcs[1].note.seat.show(|_| None).unwrap();
    let before = show(&home);
    home.call(1, 2, &RESTART);
    home.answer(2, &Answer::Asks);
    home.seconds(2);
    assert_eq!(show(&home), before);
    home.turn_on(0);
    home.seconds(40);
    assert!(home.is_connected(0, 1), "it was found in the meantime");
    home.answer(2, &Answer::Done);
    assert_eq!(home.answers(1).last().unwrap().1, Ok(Answer::Done));
}

/// The one who asks is not in the unit any more, so nobody may agree to it.
#[test]
fn a_question_ends_with_the_manager_that_asked_it() {
    // It asks the active one, or one that hears of it with the new list.
    for to in [0, 1] {
        let mut home = Home::together(3);
        let number = home.call(2, to, &RESTART);
        home.answer(to, &Answer::Asks);
        home.answers(2);
        let key = home.key(2);
        home.order(0, Order::Remove(key));
        home.pass(4);
        let id = home.pcs[to].asked[0].0;
        assert_eq!(home.pcs[to].gone, [id]);
        assert_eq!(home.answers(2), [(number, Err(RemoteRefusal::Unreachable))]);
        assert_eq!(home.direct_lines(), 0);
    }
}

#[test]
fn whoever_leaves_or_ends_the_unit_ends_its_calls() {
    for leaves in [0, 1] {
        let mut home = Home::together(2);
        let [asks, answers] = [(0, 1), (1, 0)].map(|(from, to)| home.call(from, to, &RESTART));
        match leaves {
            0 => home.pcs[0].note.seat.end(),
            _ => home.order(1, Order::Leave),
        }
        home.pass(4);
        let failed = || Err(RemoteRefusal::Unreachable);
        assert_eq!(home.answers(0), [(asks, failed())]);
        assert_eq!(home.answers(1), [(answers, failed())]);
        assert_eq!((home.pcs[0].gone.len(), home.pcs[1].gone.len()), (1, 1));
        assert_eq!(home.direct_lines(), 0);
        assert!(!home.pcs[leaves].listens, "nobody can call it any more");
    }
}

/// The unit is gone, but the manager has not gone on since then.
#[test]
fn a_question_after_the_end_of_the_unit_does_not_count() {
    let mut home = Home::together(2);
    home.begin_call(1, 0, &RESTART);
    while home.direct_lines() < 2 {
        home.deliver_next();
    }
    home.pcs[0].note.seat.end();
    home.deliver();
    assert_eq!(home.pcs[0].asked, []);
    assert_eq!(home.answers(1).len(), 1);
}

fn changes(home: &mut Home, change: usize) {
    let key = home.key(1);
    match change {
        0 => home.decide(0, Order::ChangeActive(key)),
        1 => home.decide(1, Order::ChangeActive(key)),
        _ => {
            let id = home.pcs[0].managers.lines.iter();
            let mut id = id.filter(|line| line.other() == Some(key));
            let id = id.next().unwrap().id;
            home.cut(0, id);
            home.deliver();
            home.order(1, Order::TakeOver);
        }
    }
}

/// A planned change in both ways, and a takeover, before the question arrives and
/// while a person decides.
#[test]
fn a_call_outlives_a_change_of_the_active_one() {
    for (from, to) in [(0, 1), (1, 0), (2, 0), (1, 2)] {
        for change in 0..3 {
            for is_asked in [false, true] {
                let mut home = Home::together(3);
                let number = home.begin_call(from, to, &RESTART);
                if is_asked {
                    home.deliver();
                    home.answer(to, &Answer::Asks);
                    home.answers(from);
                }
                changes(&mut home, change);
                home.seconds(5);
                home.assert_asked(to, from, &RESTART);
                home.answer(to, &Answer::Done);
                assert_eq!(home.answers(from), [(number, Ok(Answer::Done))]);
                home.seconds(100);
                assert_eq!(home.active(), [(1, 2)]);
                assert_eq!(home.texts(), ["milk"; 3]);
            }
        }
    }
}

/// It has connected, and nobody knows yet what it wants.
#[test]
fn whoever_has_not_said_anything_yet_can_still_ask() {
    let mut home = Home::together(3);
    let number = home.begin_call(2, 0, &RESTART);
    let is_called = |line: &Line| matches!(line.state, State::Called);
    while !home.pcs[0].managers.lines.iter().any(is_called) {
        home.deliver_next();
    }
    let next = home.key(1);
    home.pcs[0].note.seat.lead(next, 2, 0);
    home.go_on(0);
    home.deliver();
    home.answer(0, &Answer::Done);
    assert_eq!(home.answers(2), [(number, Ok(Answer::Done))]);
}

/// Each message gets lost once, and with it the line or the whole EvolOS.
#[test]
fn an_order_arrives_once_or_never_and_the_caller_knows_which() {
    let all = [(0, 1), (1, 0), (1, 2)].map(|pair| [(pair, false), (pair, true)]);
    for ((from, to), is_known) in all.into_iter().flatten() {
        for (breaks, restarts) in [(from, false), (to, false), (from, true), (to, true)] {
            let mut count = 0;
            loop {
                let mut home = Home::together(3);
                if is_known {
                    home.call(from, to, &Question::Look);
                    home.answer(to, &here());
                    home.answers(from);
                    home.pcs[to].asked.clear();
                }
                home.breaks = Some((breaks, count));
                home.restarts = restarts;
                let number = home.call(from, to, &RESTART);
                let asked = home.pcs[to].asked.len();
                if asked == 1 && home.pcs[to].gone.is_empty() {
                    home.answer(to, &Answer::Done);
                }
                if home.breaks.is_some() {
                    break;
                }
                home.seconds(90);
                assert_eq!(home.pcs[to].asked.len(), asked);
                assert!(asked <= 1);
                assert_eq!(home.direct_lines(), 0);
                let answers = home.answers(from);
                if restarts && breaks == from {
                    // It knows nothing any more.
                    assert_eq!(answers, []);
                } else if asked == 0 && !is_known {
                    // It can also look like one that is too old. Nothing was done.
                    assert_eq!(answers.len(), 1);
                    let (id, answer) = &answers[0];
                    assert!(*id == number && answer.is_err());
                } else {
                    let failed = Err(RemoteRefusal::Unreachable);
                    assert_eq!(answers, [(number, failed)], "{breaks} {count}");
                }
                assert!(home.is_connected(0, 1) && home.is_connected(0, 2));
                count += 1;
            }
            assert_eq!(count, 2, "both sides say two things");
        }
    }
}

/// An EvolOS from before direct calls. The unit goes on as before.
#[test]
fn an_old_one_is_too_old_as_long_as_it_is_there() {
    // The old one is the active one, or one that follows and that nobody can call.
    for (old, from) in [(0, 1), (1, 0)] {
        let mut home = Home::with_old(3, old);
        let number = home.call(from, old, &RESTART);
        assert_eq!(home.answers(from), [(number, Err(RemoteRefusal::TooOld))]);
        home.write(0, "bread");
        home.seconds(100);
        home.assert_same(0, "bread");
        assert_eq!(home.calls(), 2 + u32::from(old == 0), "all lines go on");
        home.turn_off(old);
        home.seconds(1);
        let number = home.call(from, old, &RESTART);
        let failed = Err(RemoteRefusal::Unreachable);
        assert_eq!(home.answers(from), [(number, failed)]);
    }
}

/// Between two that only follow there is no line, so nobody knows why.
#[test]
fn an_old_one_without_a_line_is_not_reached() {
    let mut home = Home::with_old(3, 1);
    let number = home.call(2, 1, &RESTART);
    let failed = Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(2), [(number, failed)]);
}

/// It has answered before, and its old line still looks open.
#[test]
fn one_that_is_only_starting_is_not_too_old() {
    let mut home = Home::together(2);
    home.call(0, 1, &RESTART);
    home.answer(1, &Answer::Done);
    home.answers(0);
    home.pcs[1].listens = false;
    let number = home.call(0, 1, &Question::Look);
    let failed = Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(0), [(number, failed)]);
}

/// The network gives up after a few seconds. That is no refusal.
#[test]
fn whoever_does_not_answer_at_all_is_not_too_old() {
    let mut home = Home::together(2);
    home.silent = Vec::from([address(1)]);
    let number = home.call(0, 1, &RESTART);
    home.seconds(3);
    let id = home.direct_line(0);
    home.cut(0, id);
    home.deliver();
    let failed = || Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(0), [(number, failed())]);
    // Without a word of the network, it is the same.
    let number = home.call(0, 1, &RESTART);
    home.pass(31);
    assert_eq!(home.answers(0), []);
    home.pass(1);
    assert_eq!(home.answers(0), [(number, failed())]);
}

#[test]
fn a_question_that_only_a_newer_one_understands_is_refused() {
    let mut home = Home::together(2);
    // The question is still on its way when the connection stands.
    let number = home.begin_call(0, 1, &Question::Look);
    let mut lines = home.pcs[0].managers.lines.iter_mut();
    let State::Direct(direct) = &mut lines.next_back().unwrap().state else {
        panic!("a call");
    };
    let Direct::Asking(asking) = &mut **direct else {
        panic!("this side calls");
    };
    asking.question = Vec::from([99, 1, 2]);
    home.deliver();
    let refused = Answer::Refused(RemoteRefusal::TooOld);
    assert_eq!(home.answers(0), [(number, Ok(refused))]);
    assert_eq!((home.pcs[1].asked.len(), home.pcs[1].gone.len()), (0, 0));
    assert_eq!(home.direct_lines(), 0);
}

#[test]
fn nonsense_in_place_of_an_answer_ends_the_call() {
    let done = postcard::to_allocvec(&Answer::Done).unwrap();
    let asks = postcard::to_allocvec(&Answer::Asks).unwrap();
    let more = [&done[..], &[1]].concat();
    for plain in [&[99, 1][..], &[], &more, &[0, 1, 200], &[0; 800]] {
        for needs_consent in [false, true] {
            let mut home = Home::together(2);
            let number = home.call(0, 1, &RESTART);
            if needs_consent {
                home.say_directly(1, &asks);
                home.answers(0);
            }
            home.say_directly(1, plain);
            let failed = Err(RemoteRefusal::Unreachable);
            assert_eq!(home.answers(0), [(number, failed)], "{plain:?}");
            assert_eq!(home.pcs[1].gone.len(), 1);
            assert!(home.is_connected(0, 1));
        }
    }
    // Asking twice would keep the page waiting forever.
    let mut home = Home::together(2);
    home.call(0, 1, &RESTART);
    home.say_directly(1, &asks);
    home.say_directly(1, &asks);
    assert_eq!(home.answers(0).len(), 2);
    assert_eq!(home.direct_lines(), 0);
}

#[test]
fn a_caller_that_says_more_than_its_question_is_gone() {
    let mut home = Home::together(2);
    home.call(0, 1, &RESTART);
    home.say_directly(0, &[1, 1]);
    assert_eq!((home.pcs[1].asked.len(), home.pcs[1].gone.len()), (1, 1));
    assert_eq!((home.answers(0).len(), home.direct_lines()), (1, 0));
}

/// The first byte is not protected, so somebody in between can turn a visit into a
/// call and back. The words of the one must never count for the other.
#[test]
fn a_changed_first_byte_orders_nothing() {
    let swap = |home: &mut Home, from: usize, to: usize| {
        let mut events = 0;
        // The first message is on its way right after the connection.
        while home.waiting() > 0 {
            home.change_next(|pc, data| {
                if pc == to && data.len() == 2 + 1 + FIRST && data[2] >= TO_VISIT {
                    data[2] = TO_VISIT + DIRECT - data[2];
                    events += 1;
                }
            });
            home.deliver_next();
        }
        assert_eq!(events, 1, "{from}");
    };
    // A visit becomes a call.
    let mut home = Home::together(2);
    home.has_calls = true;
    home.turn_off(1);
    home.turn_on(1);
    while home.waiting() == 0 {
        home.now += STEP;
        home.go_on(1);
    }
    swap(&mut home, 1, 0);
    assert_eq!(home.pcs[0].asked, []);
    home.seconds(60);
    assert!(home.is_connected(0, 1), "the next one works");
    // A call becomes a visit.
    for call in [Question::Look, RESTART, Question::Order(PcOrder::Install)] {
        let mut home = Home::together(2);
        let number = home.begin_call(1, 0, &call);
        swap(&mut home, 1, 0);
        home.seconds(10);
        assert_eq!(home.pcs[0].asked, []);
        let failed = Err(RemoteRefusal::Unreachable);
        assert_eq!(home.answers(1), [(number, failed)], "{call:?}");
    }
}

/// It answers to nobody who only repeats an old call.
#[test]
fn a_repeated_first_message_asks_nothing() {
    let mut home = Home::together(3);
    let first = home.first_message(1, 0, DIRECT);
    assert_eq!(home.stranger(2, 0, &first), 1, "only the greeting");
    let question = frame(&[7; 18]);
    let send = UnitConnectionRequest::Send {
        id: 5000,
        data: question,
    };
    home.network(2, send);
    home.deliver();
    assert_eq!((home.pcs[0].asked.len(), home.direct_lines()), (0, 0));
    let places = home.pcs[0].managers.places_of(home.key(1));
    assert_eq!(places, [address(1)], "not where the copy came from");
}

#[test]
fn the_second_address_is_tried_if_the_first_one_is_old() {
    // The old address is empty, or somebody else has it now.
    for old in [200, 2] {
        let mut home = Home::together(3);
        if old == 200 {
            home.silent = Vec::from([address(old)]);
        }
        let key = home.key(1);
        home.pcs[0]
            .managers
            .move_to(key, &[address(old), address(1)]);
        let number = home.call(0, 1, &RESTART);
        home.seconds(5);
        home.assert_asked(1, 0, &RESTART);
        home.answer(1, &Answer::Done);
        assert_eq!(home.answers(0), [(number, Ok(Answer::Done))]);
        assert_eq!(home.pcs[2].asked, []);
        // From now on, the right one comes first.
        let places = home.pcs[0].managers.places_of(key);
        assert_eq!(places, [address(1), address(old)]);
    }
}

/// Otherwise an order could be carried out twice.
#[test]
fn the_question_is_sent_to_one_address_only() {
    let mut home = Home::together(2);
    home.silent = Vec::from([address(200)]);
    let key = home.key(1);
    home.pcs[0]
        .managers
        .move_to(key, &[address(1), address(200)]);
    let number = home.call(0, 1, &RESTART);
    home.assert_asked(1, 0, &RESTART);
    let id = home.direct_line(0);
    home.cut(0, id);
    home.deliver();
    let failed = Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(0), [(number, failed)]);
    assert_eq!(home.direct_lines(), 0);
}

/// Both together get no more time than one.
#[test]
fn two_empty_addresses_take_no_longer() {
    let mut home = Home::together(2);
    let places = [address(200), address(201)];
    home.silent = places.into();
    let key = home.key(1);
    home.pcs[0].managers.move_to(key, &places);
    let number = home.call(0, 1, &RESTART);
    home.pass(31);
    assert_eq!(home.answers(0), []);
    home.pass(1);
    let failed = Err(RemoteRefusal::Unreachable);
    assert_eq!(home.answers(0), [(number, failed)]);
    let is_open = |one: &&UnitConnectionRequest| matches!(one, UnitConnectionRequest::Open { to, .. } if places.contains(to));
    assert_eq!(home.pcs[0].requests.iter().filter(is_open).count(), 2);
}

impl Managers<Note> {
    fn move_to(&mut self, key: PublicKey, places: &[SocketAddr]) {
        self.reach.retain(|one| !one.is(key));
        for at in places.iter().rev() {
            self.reach(key).add_first(&[*at]);
        }
    }
}

/// Whoever becomes passive still answers, but nobody follows it any more.
#[test]
fn who_can_call_follows_from_the_unit() {
    let listen = UnitConnectionRequest::Listen;
    let is_about = |one: &UnitConnectionRequest| {
        matches!(
            one,
            UnitConnectionRequest::Listen(_) | UnitConnectionRequest::Announce(None)
        )
    };
    let about = |home: &mut Home, pc: usize| {
        let mut all = core::mem::take(&mut home.pcs[pc].requests);
        all.retain(is_about);
        all
    };
    let mut home = Home::together(3);
    for pc in 0..3 {
        assert_eq!(about(&mut home, pc), [listen(true)]);
    }
    // The network is another one, so it has to hear it again.
    home.turn_off(1);
    home.turn_on(1);
    home.seconds(20);
    assert_eq!(about(&mut home, 1), [listen(true)]);
    home.call(2, 0, &RESTART);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.seconds(1);
    assert_eq!(about(&mut home, 0), [UnitConnectionRequest::Announce(None)]);
    let lines = home.pcs[0].managers.lines.iter();
    let of_others: Vec<&Line> = lines.filter(|line| line.id >= FIRST_ACCEPTED).collect();
    assert!(of_others.iter().all(|line| line.is_direct()) && of_others.len() == 1);
    home.answer(0, &Answer::Done);
    assert_eq!(home.answers(2).len(), 1);
    home.order(0, Order::Leave);
    home.pass(1);
    assert_eq!(about(&mut home, 0), [listen(false)]);
    home.pcs[1].note.seat.end();
    home.pass(1);
    let end = [UnitConnectionRequest::Announce(None), listen(false)];
    assert_eq!(about(&mut home, 1), end);
}

/// All of them need a `Close` now, because the network keeps them.
#[test]
fn the_lines_of_others_are_closed_one_by_one() {
    let mut home = Home::together(3);
    let lines = home.pcs[0].managers.lines.iter();
    let ids: Vec<u32> = lines.map(|line| line.id).collect();
    assert_eq!(ids.len(), 2);
    home.pcs[0].requests.clear();
    let next = home.key(1);
    home.pcs[0].note.seat.lead(next, 2, 0);
    home.go_on(0);
    for id in ids {
        let close = UnitConnectionRequest::Close { id };
        assert!(home.pcs[0].requests.contains(&close));
    }
}
