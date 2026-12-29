//! Two and more EvolOS with a part that follows the one with the note, and
//! others that want to do harm.

use super::super::*;
use crate::{
    follower::Follower,
    seat::Seat,
    talk::{KNOWS_PARTS, PART, WINDOW},
    tests::{Home, Pc},
};

impl Pc {
    fn open(&mut self, to: PublicKey) -> &mut Line {
        let mut lines = self.managers.lines.iter_mut();
        let line = lines.find(|line| line.other() == Some(to));
        line.expect("a line that is open")
    }

    fn has_line(&self, to: PublicKey) -> bool {
        let mut lines = self.managers.lines.iter();
        lines.any(|line| line.other() == Some(to))
    }
}

impl Home {
    /// This one sends whatever it likes.
    fn send_bytes(&mut self, from: usize, to: usize, plain: &[u8]) {
        let key = self.key(to);
        let line = self.pcs[from].open(key);
        let State::Open(open) = &mut line.state else {
            unreachable!("it is open");
        };
        let (id, data) = (line.id, open.secured.encrypt(plain));
        self.send_raw(from, id, data);
    }

    fn send_raw(&mut self, from: usize, id: u32, data: Vec<u8>) {
        let send = UnitConnectionRequest::Send { id, data };
        self.carry(from, Vec::from([Act::Network(send)]));
        self.deliver();
    }

    fn are_connected(&self, one: usize, other: usize) -> bool {
        self.pcs[one].has_line(self.key(other)) && self.pcs[other].has_line(self.key(one))
    }

    /// All of them have read their stick, and nothing was on it.
    fn ready(count: usize) -> Home {
        let mut home = Home::together(count);
        for pc in &mut home.pcs {
            pc.note.seat.load_follower(&[]).unwrap();
        }
        home.pass(4);
        home
    }

    fn keep(&mut self, pc: usize, state: &[u8]) {
        assert!(self.pcs[pc].note.seat.keep(state.into()));
    }

    fn follower(&self, pc: usize) -> Follower {
        self.pcs[pc].note.seat.follower().unwrap().clone()
    }

    fn states(&self) -> Vec<Vec<u8>> {
        let pcs = 0..self.pcs.len();
        pcs.map(|pc| self.follower(pc).state().into()).collect()
    }

    /// Both PCs have a way to each other, over the same line.
    fn has_way(&self, one: usize, other: usize) -> bool {
        let [there, back] = [(one, other), (other, one)]
            .map(|(from, to)| self.pcs[from].managers.way(self.key(to)));
        assert_eq!(there.is_some(), back.is_some());
        there.is_some()
    }

    /// With what is on its stick.
    fn restart(&mut self, pc: usize) {
        self.turn_off(pc);
        let it = &mut self.pcs[pc];
        let old = core::mem::take(&mut it.note.seat);
        let mut new = Seat::default().with_unit(old.unit().cloned());
        new.set_me(old.me().unwrap());
        if let Some(follower) = old.follower() {
            new.load_follower(&follower.write()).unwrap();
        }
        it.note.seat = new;
        it.managers = Managers::new(crate::tests::random);
        self.turn_on(pc);
    }
}

#[test]
fn an_unknown_message_is_skipped_and_a_changed_one_ends_the_line() {
    for (from, to) in [(0, 1), (1, 0)] {
        let mut home = Home::together(2);
        // Another kind of message, and one with more behind it.
        for plain in [&[99, 1, 2][..], &[2, 0]] {
            home.send_bytes(from, to, plain);
            assert!(home.are_connected(0, 1));
        }
        home.write(0, "bread");
        home.pass(4);
        assert_eq!(home.texts(), ["bread", "bread"]);
        let key = home.key(to);
        let id = home.pcs[from].open(key).id;
        home.send_raw(from, id, crate::talk::frame(&[7; 30]));
        assert!(!home.are_connected(0, 1));
    }
}

fn bytes(talk: &Talk) -> Vec<u8> {
    postcard::to_allocvec(talk).unwrap()
}

#[test]
fn a_copy_reaches_all_and_is_there_again_after_a_restart() {
    let mut home = Home::ready(3);
    for state in [b"on", b"up"] {
        home.keep(0, state);
        home.pass(4);
        assert_eq!(home.states(), [state; 3]);
        for pc in [1, 2] {
            assert_eq!(home.follower(pc), home.follower(0));
            assert!(home.has_way(0, pc));
        }
        assert!(!home.has_way(1, 2), "only the active one is in the middle");
    }
    home.keep(0, b"off");
    for pc in [0, 1, 2] {
        home.restart(pc);
        assert_eq!(home.pcs[pc].managers.way(home.key(0)), None);
        home.pass(40);
        assert_eq!(home.states(), [b"off"; 3]);
        assert!(home.has_way(0, 1) && home.has_way(0, 2));
    }
}

#[test]
fn the_longest_state_reaches_the_others() {
    let mut home = Home::ready(2);
    let state: Vec<u8> = (0..Follower::MOST_STATE).map(|at| at as u8).collect();
    home.keep(0, &state);
    home.pass(4);
    assert!(home.follower(1).state() == state);
}

/// Otherwise names or rights could be older than what refers to them.
#[test]
fn the_list_always_comes_first() {
    for length in [10, PART * WINDOW * 2] {
        let mut home = Home::ready(2);
        home.write(0, &"x".repeat(length));
        home.keep(0, b"on");
        home.go_on(0);
        let mut has_waited = false;
        while let Some(pc) = home.deliver_next() {
            home.go_on(pc);
            let has_list = home.texts()[1].len() == length;
            has_waited |= has_list && home.follower(1).state().is_empty();
            assert!(has_list || home.follower(1).state().is_empty());
        }
        assert!(has_waited);
        assert_eq!(home.states(), [b"on", b"on"]);
    }
}

#[test]
fn only_one_copy_at_a_time_is_on_a_line() {
    let mut home = Home::ready(2);
    let sent = |home: &mut Home, state: &[u8]| {
        home.keep(0, state);
        home.go_on(0);
        home.waiting()
    };
    assert_eq!(sent(&mut home, b"1"), 2, "the size and one part");
    assert_eq!(sent(&mut home, b"2"), 2);
    assert_eq!(sent(&mut home, b"3"), 2);
    home.pass(2);
    assert_eq!(home.states(), [b"3", b"3"]);
}

/// Also what was wanted after the handover began.
#[test]
fn a_handover_waits_for_the_newest_copy() {
    let mut home = Home::ready(3);
    home.keep(0, b"1");
    home.go_on(0);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.keep(0, b"2");
    while home.active() == [(0, 1)] {
        home.go_on(0);
        home.deliver_next();
    }
    assert_eq!(home.states()[1], b"2");
    home.pass(40);
    assert_eq!(home.active(), [(1, 2)]);
    assert_eq!(home.states(), [b"2"; 3]);
    assert!(home.has_way(1, 0) && home.has_way(1, 2));
}

/// Devices are more important than notes.
#[test]
fn a_stick_that_was_never_read_does_not_stop_a_handover() {
    let mut home = Home::together(2);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.pass(8);
    assert_eq!(home.active(), [(1, 2)]);
}

/// Otherwise it would replace the good copy of the other one after each start.
#[test]
fn whoever_has_not_read_the_own_stick_sends_nothing() {
    let mut home = Home::together(2);
    home.pcs[1].note.seat.load_follower(&[]).unwrap();
    home.pass(60);
    assert!(!home.has_way(0, 1));
    home.pcs[0].note.seat.load_follower(&[]).unwrap();
    home.keep(0, b"on");
    home.pass(4);
    assert!(home.has_way(0, 1));
    assert_eq!(home.states(), [b"on", b"on"]);
}

/// It says so only once on each line, and the line outlives a handover that
/// failed.
#[test]
fn a_line_stays_known_after_a_handover_that_failed() {
    let mut home = Home::ready(3);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.breaks = Some((1, 0));
    home.pass(8);
    assert_eq!(home.breaks, None);
    assert_eq!(home.active()[0], (0, 3));
    home.keep(0, b"on");
    home.pass(4);
    assert_eq!(home.states()[2], b"on");
    assert!(home.has_way(0, 2));
    let unit = home.pcs[0].note.seat.show(|_| None).unwrap();
    assert!(unit.managers[2].can_run_automation);
}

#[test]
fn that_somebody_knows_parts_changes_nothing_else() {
    let mut home = Home::ready(2);
    let other = home.key(1);
    let seen = |home: &mut Home| *home.pcs[0].note.seat.seen(other);
    let before = seen(&mut home);
    let knows = Talk::Have {
        version: Some(KNOWS_PARTS),
        cannot_save: true,
    };
    home.send_bytes(1, 0, &bytes(&knows));
    let after = seen(&mut home);
    assert_eq!((after.has, after.cannot_save), (before.has, false));
    assert!(after.knows_parts);
    // Also while a long list is on its way.
    let text = "x".repeat(PART * WINDOW * 2);
    home.write(0, &text);
    home.go_on(0);
    home.send_bytes(1, 0, &bytes(&knows));
    assert_eq!(home.texts()[1], text);
}

#[test]
fn a_copy_counts_only_from_the_active_manager() {
    let copy = |home: &mut Home, from, to| {
        let mut state = Follower::default();
        assert!(state.keep(b"false".into()));
        let state = state.write();
        for talk in [
            Talk::Copy(PartName::Automation, state.len() as u32),
            Talk::Part(state),
        ] {
            if home.are_connected(from, to) {
                home.send_bytes(from, to, &bytes(&talk));
            }
        }
    };
    let mut home = Home::ready(2);
    copy(&mut home, 1, 0);
    assert_eq!(home.states(), [b"", b""]);
    assert!(!home.are_connected(0, 1));
    home.pass(40);
    copy(&mut home, 0, 1);
    assert_eq!(home.states(), [&b""[..], b"false"]);
    assert!(home.are_connected(0, 1));
    // The own list names somebody else.
    let mut home = Home::ready(3);
    let third = home.key(2);
    home.pcs[1].note.seat.lead(third, 5, 0);
    copy(&mut home, 0, 1);
    assert_eq!(home.states(), [b"", b"", b""]);
    assert!(!home.are_connected(0, 1));
}

#[test]
fn nonsense_in_place_of_a_copy_ends_the_line() {
    let size = |size: usize| Talk::Copy(PartName::Automation, size as u32);
    let part = |length| Talk::Part(alloc::vec![0; length]);
    for all in [
        Vec::from([size(0)]),
        Vec::from([size(Follower::MOST + 1)]),
        Vec::from([part(1)]),
        Vec::from([size(3), part(4)]),
        Vec::from([size(3), part(0)]),
    ] {
        let mut home = Home::ready(2);
        for talk in &all {
            assert!(home.are_connected(0, 1));
            home.send_bytes(0, 1, &bytes(talk));
        }
        assert!(!home.are_connected(0, 1), "{all:?}");
        assert_eq!(home.follower(1), Follower::default());
    }
}

#[test]
fn an_unreadable_copy_is_dropped_and_there_is_no_way() {
    let mut home = Home::ready(2);
    home.keep(0, b"on");
    home.pass(4);
    let key = home.key(0);
    home.send_bytes(0, 1, &bytes(&Talk::Copy(PartName::Automation, 2)));
    home.send_bytes(0, 1, &bytes(&Talk::Part(Vec::from([2, 0]))));
    assert!(home.are_connected(0, 1));
    assert_eq!(home.states(), [b"on", b"on"]);
    assert_eq!(home.pcs[1].managers.way(key), None);
    home.keep(0, b"off");
    home.pass(4);
    assert_eq!(home.states(), [b"off", b"off"]);
    assert!(home.pcs[1].managers.way(key).is_some());
}

const AUTOMATION: PartName = PartName::Automation;

impl Home {
    fn message(&mut self, from: usize, to: usize, data: &[u8]) {
        let key = self.key(to);
        let managers = &mut self.pcs[from].managers;
        let acts = managers.send_message(AUTOMATION, key, data);
        assert_eq!(acts.is_empty(), managers.way(key).is_none());
        self.carry(from, acts);
        self.deliver();
    }

    fn messages(&mut self, pc: usize) -> Vec<(PublicKey, Vec<u8>)> {
        core::mem::take(&mut self.pcs[pc].messages)
    }

    /// On the active manager, as soon as its view of the others is up to date.
    fn run_on(&mut self, active: usize, pc: usize) {
        self.order(active, Order::Run(AUTOMATION, self.key(pc)));
    }

    /// Who runs it, as each of them sees it.
    fn runs(&self) -> Vec<usize> {
        let who = |pc: &Pc| {
            let key = pc.note.seat.runs_on().unwrap();
            let mut all = 0..self.pcs.len();
            all.find(|pc| self.key(*pc) == key).unwrap()
        };
        self.pcs.iter().map(who).collect()
    }
}

#[test]
fn messages_go_both_ways_in_their_order() {
    let mut home = Home::ready(3);
    let longest = [0xFF; crate::MOST_MESSAGE];
    for (from, to) in [(0, 1), (1, 0), (2, 0)] {
        home.message(from, to, b"1");
        home.message(from, to, &longest);
        home.message(from, to, b"");
        let from = home.key(from);
        let expected = [b"1".to_vec(), longest.to_vec(), Vec::new()];
        assert_eq!(home.messages(to), expected.map(|data| (from, data)));
    }
    assert!(home.are_connected(0, 1) && home.are_connected(0, 2));
}

#[test]
fn what_is_too_long_or_has_no_way_is_not_sent() {
    let mut home = Home::ready(3);
    let key = home.key(1);
    let too_long = [0; crate::MOST_MESSAGE + 1];
    let managers = &mut home.pcs[0].managers;
    assert!(managers.send_message(AUTOMATION, key, &too_long).is_empty());
    home.message(1, 2, b"passive");
    home.turn_off(1);
    home.message(0, 1, b"gone");
    assert!((0..3).all(|pc| home.messages(pc).is_empty()));
}

/// A new line begins without a way, so nothing of the old one goes on.
#[test]
fn each_line_has_its_own_way() {
    let mut home = Home::ready(2);
    let key = home.key(1);
    let way = |home: &Home| home.pcs[0].managers.way(key);
    let before = way(&home);
    assert!(before.is_some());
    home.pass(60);
    assert_eq!(way(&home), before);
    home.keep(0, b"on");
    home.pass(4);
    assert_eq!(way(&home), before);
    home.turn_off(1);
    assert_eq!(way(&home), None);
    home.turn_on(1);
    home.pass(20);
    assert!(way(&home).is_some() && way(&home) != before);
}

#[test]
fn before_the_first_copy_no_message_counts() {
    let mut home = Home::together(2);
    let message = bytes(&Talk::Message(AUTOMATION, b"early".into()));
    for (from, to) in [(0, 1), (1, 0)] {
        home.send_bytes(from, to, &message);
        assert!(home.messages(to).is_empty() && home.are_connected(0, 1));
    }
}

/// Between a change and the end of the old lines, a message can still arrive.
#[test]
fn after_a_change_the_old_lines_have_no_way() {
    let mut home = Home::ready(3);
    home.order(0, Order::ChangeActive(home.key(1)));
    let message = bytes(&Talk::Message(AUTOMATION, b"late".into()));
    while home.active() != [(1, 2)] {
        home.go_on(0);
        home.deliver_next();
        if home.active().contains(&(1, 2)) {
            assert_eq!(home.pcs[1].managers.way(home.key(0)), None);
        }
    }
    let key = home.key(2);
    assert_eq!(home.pcs[0].managers.way(key), None);
    assert!(home.are_connected(0, 2), "until it goes on");
    home.send_bytes(2, 0, &message);
    assert!(home.messages(0).is_empty());
}

#[test]
fn a_person_moves_it_and_all_know() {
    let mut home = Home::ready(3);
    home.keep(0, b"on");
    home.pass(4);
    for (to, number) in [(1, 1), (2, 2), (0, 3)] {
        home.run_on(0, to);
        // Never two at once: this one stops first.
        assert!(!home.pcs[0].note.seat.runs_here() || to == 0);
        home.pass(4);
        assert_eq!(home.runs(), [to; 3]);
        assert_eq!(home.states(), [b"on"; 3]);
        assert!((0..3).all(|pc| home.follower(pc).number() == number));
    }
    assert_eq!(home.active(), [(0, 1)]);
}

#[test]
fn only_a_person_at_the_active_manager_moves_it_and_only_if_it_works() {
    let refuses = |home: &mut Home, active: usize, to: PublicKey| {
        let before = home.follower(active);
        home.order(active, Order::Run(AUTOMATION, to));
        assert_eq!(home.follower(active), before);
        home.pass(4);
        assert_eq!(home.runs(), alloc::vec![0; home.pcs.len()]);
    };
    let mut home = Home::ready(3);
    let [active, other, third] = [0, 1, 2].map(|pc| home.key(pc));
    for to in [active, other, third] {
        refuses(&mut home, 1, to);
    }
    refuses(&mut home, 0, PublicKey([9; 32]));
    refuses(&mut home, 0, active);
    home.pcs[0].note.seat.set_cannot_keep(true);
    refuses(&mut home, 0, other);
    home.pcs[0].note.seat.set_cannot_keep(false);
    // It does not have the newest list yet.
    home.write(0, "bread");
    home.go_on(0);
    refuses(&mut home, 0, other);
    // During a handover.
    home.order(0, Order::ChangeActive(third));
    home.order(0, Order::Run(AUTOMATION, other));
    assert_eq!(home.follower(0).number(), 0);
    home.pass(40);
    assert_eq!(home.runs(), [2; 3]);
    // It is away.
    let mut home = Home::ready(2);
    home.turn_off(1);
    home.order(0, Order::Run(AUTOMATION, home.key(1)));
    assert_eq!(home.runs(), [0, 0]);
}
