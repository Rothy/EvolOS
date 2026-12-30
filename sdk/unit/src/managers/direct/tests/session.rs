//! A call that becomes the connection of a session: who has it, and how it ends.

use super::*;
use evolos_protocol::{RemoteSecret, What};

fn open() -> Question {
    Question::Open {
        what: What::See,
        layout: "us".into(),
        secret: RemoteSecret([5; 32]),
        instead: false,
    }
}

impl Home {
    /// A session, with the numbers on both sides.
    fn session(&mut self, from: usize, to: usize) -> [(usize, u32); 2] {
        let number = self.call(from, to, &open());
        let id = self.pcs[to].asked.last().expect("a question").0;
        self.answer(to, &Answer::Yes);
        assert_eq!(self.answers(from), [(number, Ok(Answer::Yes))]);
        [(from, number), (to, id)]
    }

    fn passes(&self, pc: usize) -> Vec<u32> {
        let requests = self.pcs[pc].requests.iter();
        let passes = requests.filter_map(|request| match request {
            UnitConnectionRequest::Pass { id } => Some(*id),
            _ => None,
        });
        passes.collect()
    }

    fn end(&mut self, (pc, number): (usize, u32), has_goodbye: bool) {
        let acts = self.pcs[pc]
            .managers
            .end_call(number, has_goodbye, self.now);
        self.carry(pc, acts);
        self.deliver();
    }

    fn over(&mut self, pc: usize) -> Vec<(u32, RemoteEnd)> {
        core::mem::take(&mut self.pcs[pc].over)
    }
}

#[test]
fn after_a_yes_both_sides_pass_the_connection_on() {
    for asks_first in [false, true] {
        for (from, to) in [(0, 1), (1, 0), (1, 2)] {
            let mut home = Home::together(3);
            let number = home.call(from, to, &open());
            let id = home.pcs[to].asked[0].0;
            if asks_first {
                home.answer(to, &Answer::Asks);
                assert_eq!(home.answers(from), [(number, Ok(Answer::Asks))]);
                home.seconds(60);
            }
            let own = home.direct_line(from);
            assert_eq!((home.passes(from), home.passes(to)), (vec![], vec![]));
            home.answer(to, &Answer::Yes);
            assert_eq!(home.answers(from), [(number, Ok(Answer::Yes))]);
            assert_eq!((home.passes(from), home.passes(to)), (vec![own], vec![id]));
            // The yes left before, and nothing after it.
            let sent = [home.sent_on(from, own), home.sent_on(to, id)];
            home.seconds(600);
            assert_eq!([home.sent_on(from, own), home.sent_on(to, id)], sent);
            assert_eq!(home.direct_lines(), 2, "it lasts as long as it is needed");
            assert_eq!((home.over(from), home.over(to)), (vec![], vec![]));
            assert_eq!(home.pcs[to].gone, []);
            // The network ends it.
            home.cut(from, own);
            home.deliver();
            assert_eq!(home.over(from), [(number, RemoteEnd::Line)]);
            assert_eq!(home.over(to), [(id, RemoteEnd::Line)]);
            assert_eq!(home.direct_lines(), 0);
        }
    }
}

#[test]
fn a_yes_to_another_question_passes_nothing_on() {
    for call in [Question::Look, RESTART, Question::Why] {
        let mut home = Home::together(2);
        let number = home.call(0, 1, &call);
        home.answer(1, &Answer::Yes);
        assert_eq!(home.answers(0), [(number, Ok(Answer::Yes))]);
        assert_eq!((home.passes(0), home.passes(1)), (vec![], vec![]));
        assert_eq!(home.direct_lines(), 0);
    }
    // A session that is refused ends like every other call.
    let mut home = Home::together(2);
    home.call(0, 1, &open());
    home.answer(1, &Answer::Refused(RemoteRefusal::Never));
    assert_eq!((home.answers(0).len(), home.direct_lines()), (1, 0));
    assert_eq!((home.over(0), home.over(1)), (vec![], vec![]));
}

/// It does not go through the keeper of the order, and nobody has to notice.
#[test]
fn a_session_outlives_a_change_of_the_active_one() {
    for (from, to) in [(0, 1), (1, 0), (2, 0), (1, 2)] {
        for change in 0..3 {
            let mut home = Home::together(3);
            home.session(from, to);
            changes(&mut home, change);
            home.seconds(100);
            assert_eq!(home.active(), [(1, 2)]);
            assert_eq!(home.direct_lines(), 2, "{from} {to} {change}");
            assert_eq!((home.over(from), home.over(to)), (vec![], vec![]));
        }
    }
}

#[test]
fn a_session_ends_with_the_manager_but_not_without_a_goodbye() {
    for (from, to) in [(2, 0), (2, 1), (0, 2), (1, 2)] {
        let mut home = Home::together(3);
        let ends = home.session(from, to);
        let removed = home.key(2);
        home.order(0, Order::Remove(removed));
        home.pass(1);
        // The removed one may not know it yet.
        let (stays, number) = if from == 2 { ends[1] } else { ends[0] };
        assert_eq!(home.over(stays), [(number, RemoteEnd::Unit)]);
        home.seconds(1);
        assert_eq!((home.over(stays), home.direct_lines()), (vec![], 2));
        home.seconds(2);
        assert_eq!(home.direct_lines(), 0);
        assert_eq!(home.over(stays), [(number, RemoteEnd::Line)]);
        assert_eq!(home.over(2).last().unwrap().1, RemoteEnd::Line);
    }
}

#[test]
fn whoever_leaves_the_unit_can_say_why() {
    let mut home = Home::together(2);
    let [(_, first), (_, second)] = home.session(0, 1);
    home.order(1, Order::Leave);
    assert_eq!(home.over(1), [(second, RemoteEnd::Unit)]);
    home.pass(1);
    assert_eq!(home.over(0)[0], (first, RemoteEnd::Unit));
}

#[test]
fn a_session_can_be_ended_with_its_number() {
    for side in [0, 1] {
        let mut home = Home::together(2);
        let ends = home.session(0, 1);
        let other = ends[1 - side];
        home.end(ends[side], false);
        assert_eq!(home.direct_lines(), 0);
        assert_eq!(home.over(side), [], "it knows that already");
        assert_eq!(home.over(1 - side), [(other.1, RemoteEnd::Line)]);
        home.end(ends[side], false);

        // With time for the last word, but not more than that.
        let ends = home.session(0, 1);
        home.end(ends[side], true);
        assert_eq!(home.direct_lines(), 2);
        home.seconds(1);
        home.end(ends[side], true);
        assert_eq!(home.direct_lines(), 2);
        home.seconds(1);
        assert_eq!(home.direct_lines(), 0);
        for (pc, number) in ends {
            assert_eq!(home.over(pc), [(number, RemoteEnd::Line)]);
        }
        assert!(home.is_connected(0, 1));
    }
}

#[test]
fn a_call_that_nobody_wants_any_more_is_over_at_once() {
    for (asks, has_goodbye) in [(false, false), (true, false), (false, true)] {
        let mut home = Home::together(2);
        let number = home.call(0, 1, &open());
        let id = home.pcs[1].asked[0].0;
        if asks {
            home.answer(1, &Answer::Asks);
            home.answers(0);
        }
        home.end((0, number), has_goodbye);
        assert_eq!((home.answers(0), home.direct_lines()), (vec![], 0));
        assert_eq!(home.pcs[1].gone, [id]);
        home.answer(1, &Answer::Yes);
        assert_eq!(home.passes(1), [], "nobody is there");
        home.seconds(100);
        assert_eq!((home.answers(0), home.over(0)), (vec![], vec![]));
    }
    // Neither a question here nor a line of the unit ends with it.
    let mut home = Home::together(2);
    home.call(0, 1, &open());
    let ids: Vec<u32> = home.pcs[1]
        .managers
        .lines
        .iter()
        .map(|line| line.id)
        .collect();
    for id in ids {
        home.end((1, id), false);
    }
    assert!(home.is_connected(0, 1) && home.direct_lines() == 2);
}

/// It only takes one of the places for connections.
#[test]
fn during_a_session_all_calls_work() {
    let mut home = Home::together(3);
    home.session(0, 1);
    home.session(2, 0);
    for _ in 0..4 {
        home.call(0, 1, &Question::Look);
    }
    assert_eq!((home.pcs[1].asked.len(), home.answers(0)), (5, vec![]));
    assert!(home.is_connected(0, 1) && home.is_connected(0, 2));
}

/// The other side should not say anything, but it can.
#[test]
fn bytes_that_come_too_early_are_for_nobody() {
    let mut home = Home::together(2);
    let number = home.call(0, 1, &open());
    let id = home.direct_line(0);
    home.answer(1, &Answer::Yes);
    let passed = core::mem::take(&mut home.passed);
    let there = home.other_end(0, id).unwrap().1;
    for data in [&[0xFF; 700][..], &[0, 1, 2]] {
        let send = UnitConnectionRequest::Send {
            id: there,
            data: data.into(),
        };
        home.network(1, send);
        home.deliver();
    }
    assert_eq!(passed.len(), 2);
    assert_eq!(home.answers(0), [(number, Ok(Answer::Yes))]);
    assert_eq!((home.over(0), home.direct_lines()), (vec![], 2));
}

/// Whoever waits for this time must not wait forever or not at all.
#[test]
fn a_session_alone_needs_no_look_at_the_clock() {
    let mut home = Home::together(2);
    home.session(0, 1);
    let minute = home.now + Duration::from_secs(60);
    for pc in &home.pcs {
        let deadline = pc.managers.deadline(&pc.note, home.now);
        assert!(deadline.is_none_or(|at| at > home.now && at < minute));
    }
}

/// The network cell is gone, and all connections with it.
#[test]
fn without_a_network_a_session_is_over() {
    let mut home = Home::together(2);
    let [(_, number), _] = home.session(0, 1);
    let pc = &mut home.pcs[0];
    let acts = pc.managers.network_lost(&mut pc.note, home.now);
    home.carry(0, acts);
    assert_eq!(home.over(0), [(number, RemoteEnd::Line)]);
}
