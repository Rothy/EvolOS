//! Two and more EvolOS with a part that follows the one with the note, and
//! others that want to do harm.

use super::super::*;
use crate::{
    follower::Follower,
    talk::{KNOWS_PARTS, PART, WINDOW},
    tests::{Home, Note, Pc},
};

impl Managers<Note> {
    /// The last copy on each line that somebody else opened.
    pub(crate) fn copies(&self) -> Vec<(u32, u32)> {
        let lines = self.lines.iter().filter(|line| line.id >= FIRST_ACCEPTED);
        let copies = lines.filter_map(|line| match &line.state {
            State::Open(open) => Some((line.id, open.parts.copy?)),
            _ => None,
        });
        copies.collect()
    }
}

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
    /// Whoever got a copy just now has the newest list. Otherwise names or rights
    /// could be older than what refers to them.
    pub(crate) fn assert_list_was_first(&self, active: usize, before: &[(u32, u32)]) {
        let copies = self.pcs[active].managers.copies();
        for (id, _) in copies.iter().filter(|copy| !before.contains(copy)) {
            // It may have lost its power in the meantime.
            if let Some((other, _)) = self.other_end(active, *id) {
                let [newest, has] = [active, other].map(|pc| {
                    let unit = self.pcs[pc].note.seat.unit();
                    unit.map(|unit| unit.role.version)
                });
                assert_eq!(has, newest, "a copy came before the list");
            }
        }
    }

    /// This one sends whatever it likes.
    fn send_bytes(&mut self, from: usize, to: usize, plain: &[u8]) {
        self.put_on_way(from, to, &[plain]);
        self.deliver();
    }

    /// All of it at once.
    fn put_on_way(&mut self, from: usize, to: usize, all: &[&[u8]]) {
        let key = self.key(to);
        let line = self.pcs[from].open(key);
        let State::Open(open) = &mut line.state else {
            unreachable!("it is open");
        };
        let all = all.iter().map(|plain| open.secured.encrypt(plain));
        let (data, id) = (all.collect::<Vec<_>>().concat(), line.id);
        let send = UnitConnectionRequest::Send { id, data };
        self.carry(from, Vec::from([Act::Network(send)]));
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
        let [there, back] =
            [(one, other), (other, one)].map(|(from, to)| self.pcs[from].way(self.key(to)));
        assert_eq!(there.is_some(), back.is_some());
        there.is_some()
    }
}

fn bytes(talk: &Talk) -> Vec<u8> {
    postcard::to_allocvec(talk).unwrap()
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
        assert_eq!(home.pcs[pc].way(home.key(0)), None);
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

/// What the active manager knows of it from an earlier line is wrong then.
#[test]
fn after_a_power_cut_the_list_comes_first_too() {
    for is_separated in [false, true] {
        let mut home = Home::ready(2);
        home.is_busy = true;
        let stick = home.stick(1);
        home.write(0, "bread");
        home.keep(0, b"new");
        home.pass(4);
        if is_separated {
            home.run_on(0, 1);
            home.pass(4);
        }
        assert_eq!(home.texts(), ["bread", "bread"]);
        home.restart_with(1, stick);
        home.pass(40);
        assert_eq!(home.assert_agreed(), 0);
        assert_eq!(home.texts(), ["bread", "bread"]);
        assert_eq!(home.states(), [b"new", b"new"]);
        assert_eq!(home.runs(), [usize::from(is_separated); 2]);
    }
}

/// Its old list names the manager from before, so it would refuse the copy.
#[test]
fn with_a_list_from_before_a_change_one_line_is_enough() {
    let mut home = Home::ready(3);
    home.is_busy = true;
    let stick = home.stick(2);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.pass(40);
    home.keep(1, b"new");
    home.pass(4);
    let calls = home.calls();
    home.restart_with(2, stick);
    home.pass(60);
    assert_eq!(home.assert_agreed(), 1);
    assert_eq!(home.states(), [b"new"; 3]);
    assert_eq!(home.calls(), calls + 1);
}

/// Nobody knows yet whether it has the newest copy, or whether it knows copies.
#[test]
fn a_handover_waits_for_the_first_word_on_a_new_line() {
    let mut home = Home::ready(2);
    home.turn_off(1);
    home.keep(0, b"new");
    home.turn_on(1);
    let key = home.key(1);
    while !home.pcs[0].has_line(key) {
        home.go_on(1);
        home.deliver_next();
    }
    home.decide(0, Order::ChangeActive(key));
    home.go_on(0);
    home.pass(40);
    assert_eq!(home.active(), [(1, 2)]);
    assert_eq!(home.states(), [b"new", b"new"]);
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
    assert_eq!(home.pcs[1].way(key), None);
    home.keep(0, b"off");
    home.pass(4);
    assert_eq!(home.states(), [b"off", b"off"]);
    assert!(home.pcs[1].way(key).is_some());
}

const AUTOMATION: PartName = PartName::Automation;

impl Home {
    fn message(&mut self, from: usize, to: usize, data: &[u8]) {
        let key = self.key(to);
        let pc = &mut self.pcs[from];
        let acts = pc.managers.send_message(AUTOMATION, key, data, &pc.note);
        assert_eq!(acts.is_empty(), pc.way(key).is_none());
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
    let Pc { managers, note, .. } = &mut home.pcs[0];
    let acts = managers.send_message(AUTOMATION, key, &too_long, note);
    assert!(acts.is_empty());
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
    let way = |home: &Home| home.pcs[0].way(key);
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
            assert_eq!(home.pcs[1].way(home.key(0)), None);
        }
    }
    let key = home.key(2);
    assert_eq!(home.pcs[0].way(key), None);
    assert!(home.are_connected(0, 2), "until it goes on");
    home.send_bytes(2, 0, &message);
    assert!(home.messages(0).is_empty());
}

/// It only claims that. In the middle of the list, the copy would replace it.
#[test]
fn whoever_claims_to_have_the_list_does_not_stop_it() {
    let mut home = Home::ready(2);
    let text = "x".repeat(PART * WINDOW * 2);
    home.write(0, &text);
    home.keep(0, b"on");
    home.go_on(0);
    let (version, _) = home.pcs[0].note.seat.shared().unwrap();
    let claims = Talk::Have {
        version: Some(version),
        cannot_save: false,
    };
    let sent = home.waiting();
    home.put_on_way(1, 0, &[&bytes(&claims)]);
    // The claim overtakes the list, so nobody has asked for more yet.
    home.deliver_last();
    home.go_on(0);
    assert_eq!(home.waiting(), sent + 2, "only the answer");
    home.pass(4);
    assert_eq!(home.texts()[1], text);
    assert_eq!(home.states(), [b"on", b"on"]);
}

/// It could be active already, and takes a copy from nobody then.
#[test]
fn the_next_active_manager_gets_no_copy_any_more() {
    let mut home = Home::ready(2);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.go_on(0);
    assert_eq!(home.waiting(), 1, "that it is the next one");
    home.keep(0, b"late");
    home.go_on(0);
    assert_eq!(home.waiting(), 1);
    home.pass(20);
    assert_eq!(home.active(), [(1, 2)]);
    assert_eq!(home.states(), [b"", b""]);
}

#[test]
fn a_message_right_after_the_change_does_not_count() {
    let mut home = Home::ready(2);
    home.order(0, Order::ChangeActive(home.key(1)));
    home.go_on(0);
    let leads = bytes(&Talk::Leads(2));
    let message = bytes(&Talk::Message(AUTOMATION, b"late".into()));
    home.put_on_way(1, 0, &[&leads, &message]);
    home.deliver_last();
    assert_eq!(home.active(), []);
    assert!(home.messages(0).is_empty());
}

impl Home {
    /// The line on which this one can say something to the desk of the other one.
    pub(crate) fn desk_way(&self, from: usize, to: usize) -> Option<u32> {
        let Pc { managers, note, .. } = &self.pcs[from];
        managers.way(PartName::Desk, self.key(to), note)
    }

    fn at_desk(&mut self, from: usize, to: usize, data: &[u8]) {
        let key = self.key(to);
        let Pc { managers, note, .. } = &mut self.pcs[from];
        let acts = managers.send_message(PartName::Desk, key, data, note);
        self.carry(from, acts);
        self.deliver();
    }

    /// What the desk of this one heard, and whether it was the active one then.
    fn heard_at_desk(&mut self, pc: usize) -> Vec<(PublicKey, bool, Vec<u8>)> {
        let heard = core::mem::take(&mut self.pcs[pc].at_desk).into_iter();
        let heard = heard.map(|(from, line, data)| (from, line >= FIRST_ACCEPTED, data));
        heard.collect()
    }
}

/// Nobody has read a stick here, so there is no copy of Automation.
#[test]
fn the_desk_needs_no_copy_of_automation() {
    let mut home = Home::together(3);
    let keys = [0, 1, 2].map(|pc| home.key(pc));
    for pc in [1, 2] {
        assert!(home.pcs[0].way(keys[pc]).is_none() && home.pcs[pc].way(keys[0]).is_none());
        assert!(home.desk_way(0, pc).is_some() && home.desk_way(pc, 0).is_some());
        home.at_desk(0, pc, b"here");
        home.at_desk(pc, 0, b"open");
        assert_eq!(home.heard_at_desk(pc), [(keys[0], false, b"here".into())]);
        assert_eq!(home.heard_at_desk(0), [(keys[pc], true, b"open".into())]);
    }
    // Neither of these two has the devices.
    assert_eq!([home.desk_way(1, 2), home.desk_way(2, 1)], [None; 2]);
    home.at_desk(1, 2, b"open");
    assert_eq!(home.heard_at_desk(2), []);
    assert!((0..3).all(|pc| home.messages(pc).is_empty()));
    // It runs nowhere, so nobody moves it.
    home.order(0, Order::Run(PartName::Desk, keys[1]));
    assert!(home.are_connected(0, 1) && home.are_connected(0, 2));
}

#[test]
fn who_joins_or_was_removed_has_no_desk() {
    let mut home = Home::founded(2);
    home.compare(1);
    let have_way = |home: &Home| [home.desk_way(0, 1), home.desk_way(1, 0)].map(|it| it.is_some());
    assert_eq!(have_way(&home), [false; 2]);
    home.order(0, Order::SameDigits);
    home.decide(1, Order::SameDigits);
    while home.pcs[1].note.seat.unit().is_none() {
        assert_eq!(have_way(&home), [false; 2]);
        home.go_on(0);
        home.deliver_next();
    }
    // It has the list, and the other one does not know that yet.
    assert_eq!(have_way(&home), [false, true]);
    home.pass(4);
    assert_eq!(have_way(&home), [true; 2]);
    home.order(0, Order::Remove(home.key(1)));
    assert_eq!(have_way(&home), [false; 2]);
    home.pass(60);
    assert_eq!(have_way(&home), [false; 2]);
}

/// Before that, its own list can name another one, and it would drop the first word.
#[test]
fn the_desk_waits_until_the_other_one_has_the_newest_list() {
    let mut home = Home::together(3);
    let stick = home.stick(2);
    home.write(0, &"x".repeat(PART * WINDOW * 2));
    home.order(0, Order::ChangeActive(home.key(1)));
    home.pass(40);
    home.restart_with(2, stick);
    let mut has_waited = false;
    for _ in 0..400 {
        if home.desk_way(1, 2).is_some() {
            break;
        }
        home.now += Duration::from_millis(250);
        for pc in 0..3 {
            home.go_on(pc);
        }
        while home.desk_way(1, 2).is_none() && home.deliver_next().is_some() {
            let is_there = home.pcs[1].has_line(home.key(2));
            has_waited |= is_there && home.texts()[2] == "milk";
        }
    }
    assert!(has_waited);
    home.at_desk(1, 2, b"here");
    assert_eq!(home.heard_at_desk(2).len(), 1);
    assert_eq!(home.texts()[2], home.texts()[1]);
    // From then on, it stays, also while a newer list is on its way.
    let way = home.desk_way(1, 2);
    home.write(1, "bread");
    home.go_on(1);
    assert!(way.is_some() && home.desk_way(1, 2) == way);
}

/// The line says who was the active one when the message was read.
#[test]
fn the_last_words_of_a_desk_say_who_was_active() {
    let mut home = Home::together(2);
    let key = home.key(1);
    home.order(0, Order::ChangeActive(key));
    home.go_on(0);
    let word = bytes(&Talk::Message(PartName::Desk, b"ask".into()));
    let leads = bytes(&Talk::Leads(2));
    home.put_on_way(1, 0, &[&word, &leads, &word]);
    home.deliver_last();
    assert_eq!(home.active(), []);
    assert_eq!(home.heard_at_desk(0), [(key, true, b"ask".into())]);
    assert_eq!(home.desk_way(0, 1), None);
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

impl Home {
    /// All have what the active manager has, and there is only one.
    fn assert_agreed(&mut self) -> usize {
        let active = self.active();
        assert_eq!(active.len(), 1, "{active:?}");
        let active = active[0].0;
        for pc in 0..self.pcs.len() {
            assert_eq!(self.follower(pc), self.follower(active), "{pc}");
            assert_eq!(self.texts()[pc], self.texts()[active], "{pc}");
            assert!(pc == active || self.has_way(active, pc), "{pc}");
        }
        active
    }

    fn leads(&mut self, pc: usize) -> bool {
        self.pcs[pc].note.seat.own_unit().is_some()
    }

    /// The next active manager can lose its power before it knows that it is
    /// one. A person decides then.
    fn agree(&mut self) -> usize {
        if self.active().is_empty() {
            for pc in 0..self.pcs.len() {
                self.order(pc, Order::TakeOver);
            }
            self.pass(600);
        }
        self.assert_agreed()
    }

    /// The first one has the devices, the second one runs Automation.
    fn separated(count: usize) -> Home {
        let mut home = Home::ready(count);
        home.keep(0, b"on");
        home.run_on(0, 1);
        home.pass(4);
        assert_eq!(home.runs(), alloc::vec![1; count]);
        home
    }
}

#[test]
fn whoever_goes_gives_the_role_back() {
    for leaves in [true, false] {
        let mut home = Home::separated(3);
        let key = home.key(1);
        match leaves {
            true => home.order(1, Order::Leave),
            false => home.order(0, Order::Remove(key)),
        }
        home.pass(8);
        let runs = [0, 2].map(|pc| home.pcs[pc].note.seat.runs_on());
        assert_eq!(runs, [Some(home.key(0)); 2]);
        assert_eq!(home.follower(0).number(), 2);
        assert_eq!(home.follower(2), home.follower(0));
        assert_eq!(home.follower(0).state(), b"on");
        if !leaves {
            // It still believes in the old unit, so it has to leave first.
            home.order(1, Order::Leave);
        }
        assert_eq!(home.follower(1), Follower::default());
        assert!(home.pcs[1].note.seat.runs_here());
        // With the same key again, it is one like any other.
        home.pcs[1].news.clear();
        home.join(1);
        home.pass(4);
        assert_eq!(home.assert_agreed(), 0);
        assert_eq!(home.runs(), [0; 3]);
    }
}

#[test]
fn at_the_end_of_the_unit_it_runs_here() {
    let mut home = Home::separated(2);
    home.pcs[0].note.seat.end();
    home.pass(4);
    assert!(home.pcs[0].note.seat.runs_here());
    assert_eq!(home.follower(0).state(), b"on");
    assert!(!home.are_connected(0, 1));
    assert!(!home.has_way(0, 1));
}

#[test]
fn a_planned_change_keeps_who_runs_it() {
    for (is_separated, to, runs) in [(false, 1, 1), (true, 1, 1), (true, 2, 1)] {
        let mut home = match is_separated {
            true => Home::separated(3),
            false => Home::ready(3),
        };
        home.keep(0, b"last");
        home.order(0, Order::ChangeActive(home.key(to)));
        home.pass(40);
        assert_eq!(home.assert_agreed(), to);
        assert_eq!(home.runs(), [runs; 3]);
        assert_eq!(home.states(), [b"last"; 3]);
        // Together again: from now on, it goes along.
        if to == runs {
            home.order(to, Order::ChangeActive(home.key(0)));
            home.pass(40);
            assert_eq!(home.assert_agreed(), 0);
            assert_eq!(home.runs(), [0; 3]);
        }
    }
}

#[test]
fn after_a_failure_the_record_of_the_new_one_counts() {
    for (to, runs) in [(1, 1), (2, 1)] {
        let mut home = Home::separated(3);
        home.turn_off(0);
        home.order(to, Order::TakeOver);
        home.pass(40);
        home.keep(to, b"new");
        home.pass(8);
        // It comes back with an old state, and it ran nothing.
        home.turn_on(0);
        home.pass(300);
        assert_eq!(home.assert_agreed(), to);
        assert_eq!(home.runs(), [runs; 3]);
        assert_eq!(home.states(), [b"new"; 3]);
    }
}

/// A change of who runs it, a new state and a planned change, one after the
/// other.
fn change_all(home: &mut Home) {
    home.run_on(0, 1);
    home.pass(4);
    home.keep(0, b"new");
    home.pass(4);
    home.order(0, Order::ChangeActive(home.key(2)));
    home.pass(8);
}

/// Each message gets lost once, and with it the line.
#[test]
fn whatever_gets_lost_all_have_the_same_in_the_end() {
    for pc in 0..3 {
        let mut count = 0;
        loop {
            let mut home = Home::ready(3);
            home.breaks = Some((pc, count));
            change_all(&mut home);
            if home.breaks.is_some() {
                break;
            }
            home.pass(400);
            home.assert_agreed();
            assert_eq!(home.states(), [b"new"; 3], "{pc} {count}");
            count += 1;
        }
        assert!(count > 3, "{pc} {count}");
    }
}

/// Each EvolOS loses its power at each of its messages.
#[test]
fn whoever_starts_again_has_the_same_in_the_end() {
    for pc in 0..3 {
        let mut count = 0;
        loop {
            let mut home = Home::ready(3);
            home.breaks = Some((pc, count));
            home.restarts = true;
            change_all(&mut home);
            if home.breaks.is_some() {
                break;
            }
            home.pass(400);
            home.assert_agreed();
            assert_eq!(home.states(), [b"new"; 3], "{pc} {count}");
            count += 1;
        }
        assert!(count > 3, "{pc} {count}");
    }
}

/// The same, but the stick has one or both files only from before.
#[test]
fn whoever_starts_again_with_old_files_agrees_in_the_end() {
    let old_files = [[true, false], [false, true], [true, true]];
    for (pc, is_old) in (0..3).flat_map(|pc| old_files.map(|is_old| (pc, is_old))) {
        let mut count = 0;
        loop {
            let mut home = Home::ready(3);
            home.is_busy = true;
            let before = home.stick(pc);
            home.write(0, "bread");
            home.pass(4);
            home.breaks = Some((pc, count));
            home.restarts = true;
            home.old_files = Some((before, is_old));
            change_all(&mut home);
            if home.breaks.is_some() {
                break;
            }
            home.pass(400);
            home.agree();
            if pc == 1 {
                // It was never the active one, so nothing is lost.
                assert_eq!(home.states(), [b"new"; 3], "{is_old:?} {count}");
                assert_eq!(home.texts(), ["bread"; 3], "{is_old:?} {count}");
            }
            count += 1;
        }
        assert!(count > 3, "{pc} {count}");
    }
}

/// With one active manager, the number never gets smaller for anybody, except for
/// one that lost its power until it has the copy again.
#[test]
fn with_one_active_manager_the_number_only_grows() {
    let mut chance = Chance(5);
    let mut home = Home::ready(3);
    home.is_busy = true;
    let mut numbers = [0; 3];
    let mut before = [0, 1, 2].map(|pc| home.stick(pc));
    for step in 0..2000 {
        match chance.below(8) {
            0 => home.run_on(0, chance.below(3)),
            1 => {
                home.write(0, &alloc::format!("{step}"));
                home.keep(0, &u32::to_be_bytes(step));
            }
            2 => home.breaks = Some((chance.below(3), chance.below(9))),
            3 => home.restart(chance.below(3)),
            4 => before = [0, 1, 2].map(|pc| home.stick(pc)),
            5 => {
                let pc = 1 + chance.below(2);
                home.restart_with(pc, before[pc].clone());
                numbers[pc] = 0;
            }
            _ => home.pass(1 + chance.below(9) as u32),
        }
        for (pc, last) in numbers.iter_mut().enumerate() {
            let number = home.follower(pc).number();
            assert!(number >= *last, "{step} {pc}");
            *last = number;
        }
    }
    home.breaks = None;
    home.pass(400);
    assert_eq!(home.assert_agreed(), 0);
    assert!(numbers[0] > 50, "{numbers:?}");
}

/// Not random, so that a failure comes again.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
        (self.0 >> 33) as usize % end
    }
}

#[test]
fn after_any_trouble_all_have_the_record_of_the_active_one() {
    for seed in 0..40 {
        let mut chance = Chance(seed);
        let mut home = Home::ready(3);
        home.is_busy = seed % 2 == 0;
        let mut before = [0, 1, 2].map(|pc| home.stick(pc));
        for step in 0..80 {
            let (pc, other) = (chance.below(3), chance.below(3));
            match chance.below(11) {
                0 => home.run_on(pc, other),
                1 => {
                    let state = u32::to_be_bytes(step);
                    home.pcs[pc].note.seat.keep(state.into());
                }
                2 => home.breaks = Some((pc, chance.below(9))),
                3 => home.restart(pc),
                4 => home.order(pc, Order::ChangeActive(home.key(other))),
                5 => home.order(pc, Order::TakeOver),
                6 if home.leads(pc) => {
                    // After a start, it counts from what the stick had.
                    home.go_on(pc);
                    home.write(pc, &alloc::format!("{step}"));
                    home.go_on(pc);
                }
                7 => before[pc] = home.stick(pc),
                8 => {
                    // Whoever forgets that it is the active one leaves the others
                    // without one. Only a person can help then.
                    let old = before[pc].list.0.as_ref().map(|unit| unit.role.rank());
                    let new = home.pcs[pc].note.seat.unit().map(|unit| unit.role.rank());
                    let can_be_old = !home.leads(pc) || old == new;
                    let is_old = [can_be_old && chance.below(2) == 0, chance.below(2) == 0];
                    let stick = home.stick_with(pc, before[pc].clone(), is_old);
                    home.restart_with(pc, stick);
                }
                _ => home.pass(1 + chance.below(40) as u32),
            }
        }
        home.breaks = None;
        home.pass(600);
        home.agree();
    }
}
