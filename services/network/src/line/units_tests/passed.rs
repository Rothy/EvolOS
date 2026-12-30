//! Connections that belong to the small cells of a session: nothing gets lost when they
//! are passed on, and nothing when they end.

use super::*;
use crate::{
    connections::{LISTENERS, MOST, MOST_ACCEPTED, MOST_WAITING, SEND},
    line::RECEIVE,
    passed::{Passed, SmallCell},
    units::BUFFERS,
};
use evolos_cell::api::Error;
use evolos_protocol::{MAX_LINES, MAX_TEXT, PassedEvent, PassedRequest, RemoteSide};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

/// The channel to a small cell, as both ends see it.
#[derive(Default)]
struct Channel {
    for_cell: VecDeque<u8>,
    /// Messages that have not been read, and how many fit.
    unread: usize,
    room: usize,
    from_cell: VecDeque<Vec<u8>>,
    /// The cell is gone.
    is_over: bool,
}

/// The end of the network.
struct End(Rc<RefCell<Channel>>);

/// The end of the small cell.
struct Small(Rc<RefCell<Channel>>);

fn small() -> (Small, End) {
    let channel = Rc::new(RefCell::new(Channel {
        room: usize::MAX,
        ..Channel::default()
    }));
    (Small(channel.clone()), End(channel))
}

impl SmallCell for End {
    fn flush(&mut self) -> Result<(), Error> {
        let is_over = self.0.borrow().is_over;
        if is_over { Err(Error::Closed) } else { Ok(()) }
    }

    fn is_behind(&self) -> bool {
        let channel = self.0.borrow();
        channel.unread >= channel.room
    }

    fn send(&mut self, event: &PassedEvent) -> Result<(), Error> {
        assert!(!self.is_behind(), "it should wait");
        let PassedEvent::Data(data) = event;
        assert!((1..=MAX_TEXT).contains(&data.len()));
        let mut channel = self.0.borrow_mut();
        channel.unread += 1;
        channel.for_cell.extend(data);
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<PassedRequest>, Error> {
        let mut channel = self.0.borrow_mut();
        match channel.from_cell.pop_front() {
            Some(data) => Ok(Some(PassedRequest::Send(data))),
            None if channel.is_over => Err(Error::Closed),
            None => Ok(None),
        }
    }
}

impl Small {
    fn say(&self, data: &[u8]) {
        let mut channel = self.0.borrow_mut();
        let parts = data.chunks(MAX_TEXT).map(Vec::from);
        channel.from_cell.extend(parts);
    }

    fn hear(&self) -> Vec<u8> {
        let mut channel = self.0.borrow_mut();
        channel.unread = 0;
        channel.for_cell.drain(..).collect()
    }

    /// The network has dropped its end.
    fn is_closed(&self) -> bool {
        Rc::strong_count(&self.0) == 1
    }

    fn stops_reading_after(&self, room: usize) {
        self.0.borrow_mut().room = room;
    }
}

impl Drop for Small {
    fn drop(&mut self) {
        self.0.borrow_mut().is_over = true;
    }
}

/// Two managers. The second one called the first one with number 1.
struct Pair {
    home: Home,
    passed: [Passed<End>; 2],
}

const LOOKER: u8 = 2;
const SHOWN: u8 = 1;
const CALL: u32 = 1;

impl Pair {
    fn new() -> Pair {
        let mut home = Home::new(2);
        home.listen(SHOWN, true);
        home.pass(1);
        assert_eq!(home.connect(LOOKER, CALL, six_of(SHOWN)), [opened(CALL)]);
        home.events(SHOWN);
        Pair {
            home,
            passed: Default::default(),
        }
    }

    fn id(who: u8) -> u32 {
        if who == SHOWN { FIRST_ACCEPTED } else { CALL }
    }

    fn side(who: u8) -> RemoteSide {
        match who == SHOWN {
            true => RemoteSide::Shown,
            false => RemoteSide::Looker,
        }
    }

    fn pass_on(&mut self, who: u8, id: u32) {
        let now = self.home.now;
        let passed = &mut self.passed[usize::from(who) - 1];
        passed.pass(id, self.home.one(who), now);
    }

    fn start_cell(&mut self, who: u8) -> Small {
        let (small, end) = small();
        self.passed[usize::from(who) - 1].connected(Pair::side(who), end);
        small
    }

    /// Both sides have a small cell with the connection.
    fn session() -> (Pair, Small, Small) {
        let mut pair = Pair::new();
        let cells = [SHOWN, LOOKER].map(|who| {
            pair.pass_on(who, Pair::id(who));
            pair.start_cell(who)
        });
        let [shown, looker] = cells;
        (pair, shown, looker)
    }

    fn wait(&mut self, milliseconds: u64) {
        let end = self.home.now + Duration::from_millis(milliseconds);
        while self.home.now < end {
            for who in [SHOWN, LOOKER] {
                let now = self.home.now;
                self.passed[usize::from(who) - 1].serve(self.home.one(who), now);
            }
            self.home.pass_for(STEP);
        }
    }

    fn connections(&mut self, who: u8) -> usize {
        let line = &mut self.home.one(who).all[0].line;
        let (connections, _) = line.units();
        connections.count()
    }
}

/// Bytes that are not the same twice in a row.
fn long(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at / 7 + at % 251) as u8).collect()
}

/// Everything before belongs to the one that opened it, everything after to the cell.
#[test]
fn bytes_around_the_moment_of_passing_go_to_the_right_one() {
    for cell_is_first in [true, false] {
        let mut pair = Pair::new();
        pair.home
            .one(LOOKER)
            .send(Side::Units, CALL, b"open".into());
        pair.wait(200);
        assert_eq!(pair.home.events(SHOWN), [data(FIRST_ACCEPTED, b"open")]);
        // The yes and the pass follow each other in the same moment.
        let early = cell_is_first.then(|| pair.start_cell(SHOWN));
        let yes = b"yes".into();
        pair.home.one(SHOWN).send(Side::Units, FIRST_ACCEPTED, yes);
        pair.pass_on(SHOWN, FIRST_ACCEPTED);
        pair.wait(200);
        assert_eq!(pair.home.events(LOOKER), [data(CALL, b"yes")]);
        let looker = if cell_is_first {
            let looker = pair.start_cell(LOOKER);
            looker.say(b"hello ");
            pair.wait(500);
            pair.pass_on(LOOKER, CALL);
            looker
        } else {
            pair.pass_on(LOOKER, CALL);
            pair.wait(500);
            let looker = pair.start_cell(LOOKER);
            looker.say(b"hello ");
            looker
        };
        looker.say(b"from here");
        pair.wait(500);
        let shown = early.unwrap_or_else(|| pair.start_cell(SHOWN));
        shown.say(b"picture");
        pair.wait(200);
        assert_eq!(shown.hear(), b"hello from here", "{cell_is_first}");
        assert_eq!(looker.hear(), b"picture");
        let nothing = (vec![], vec![]);
        assert_eq!((pair.home.events(SHOWN), pair.home.events(LOOKER)), nothing);
    }
}

#[test]
fn much_more_than_fits_into_memory_arrives_whole() {
    let (mut pair, shown, looker) = Pair::session();
    let pictures = long(1 << 20);
    shown.say(&pictures);
    looker.say(&long(100_000));
    looker.stops_reading_after(3);
    let mut arrived = Vec::new();
    for _ in 0..4000 {
        pair.wait(50);
        arrived.extend(looker.hear());
        if arrived.len() == pictures.len() {
            break;
        }
    }
    assert!(arrived == pictures, "{} bytes", arrived.len());
    assert!(shown.hear() == long(100_000));
}

/// A click or a key is a few bytes. It leaves at once, also while the other side has not
/// confirmed the one before.
#[test]
fn a_few_bytes_never_wait_for_more() {
    let (mut pair, shown, looker) = Pair::session();
    pair.wait(200);
    for (who, small) in [(LOOKER, looker), (SHOWN, shown)] {
        for word in [b"click 1", b"click 2", b"click 3"] {
            small.say(word);
            let now = pair.home.now;
            let network = pair.home.one(who);
            pair.passed[usize::from(who) - 1].serve(network, now);
            network.poll(now);
            let mut frames = network.frames().into_iter();
            let has_left = frames.any(|frame| frame.windows(word.len()).any(|it| it == word));
            // Nobody gets this frame, so nobody confirms it.
            assert!(has_left, "{who}: {word:?}");
        }
    }
}

/// It stops the one that sends, not the memory here.
#[test]
fn a_cell_that_reads_nothing_slows_the_other_side_down() {
    let (mut pair, shown, looker) = Pair::session();
    looker.stops_reading_after(1);
    shown.say(&long(1 << 20));
    pair.wait(5000);
    let left: usize = shown.0.borrow().from_cell.iter().map(Vec::len).sum();
    let most = BUFFERS.0 + BUFFERS.1 + (32 << 10);
    assert!((1 << 20) - left <= most, "{left} bytes are left");
    assert_eq!(looker.0.borrow().for_cell.len(), MAX_TEXT);
    // The unit goes on beside it.
    let next = pair.home.connect(LOOKER, 2, six_of(SHOWN));
    assert_eq!(next, [opened(2)]);
}

#[test]
fn a_goodbye_arrives_before_the_end() {
    for who in [SHOWN, LOOKER] {
        let (mut pair, shown, looker) = Pair::session();
        let other = SHOWN + LOOKER - who;
        let (ends, stays) = match who == SHOWN {
            true => (shown, looker),
            false => (looker, shown),
        };
        let words = long(20_000);
        ends.say(&words);
        drop(ends);
        pair.wait(1000);
        assert!(stays.hear() == words && stays.is_closed(), "{who}");
        for one in [who, other] {
            assert_eq!(pair.home.events(one), [closed(Pair::id(one))]);
            assert_eq!(pair.connections(one), 0);
        }
    }
}

/// Neither a cell that hangs nor another computer that hangs keeps the connection.
#[test]
fn a_goodbye_that_nobody_takes_ends_after_two_seconds() {
    // The other computer is not there any more.
    let (mut pair, shown, _looker) = Pair::session();
    pair.wait(100);
    let now = pair.home.now;
    pair.home.one(LOOKER).set_cable(false, now);
    pair.home.events(SHOWN);
    shown.say(b"bye");
    drop(shown);
    pair.wait(1900);
    assert_eq!(pair.home.events(SHOWN), []);
    pair.wait(200);
    assert_eq!(pair.home.events(SHOWN), [closed(FIRST_ACCEPTED)]);

    // The cell there does not read.
    let (mut pair, shown, looker) = Pair::session();
    looker.stops_reading_after(1);
    shown.say(&long(10_000));
    drop(shown);
    pair.wait(1500);
    assert!(!looker.is_closed());
    pair.wait(1000);
    assert!(looker.is_closed());
    assert_eq!(pair.home.events(LOOKER), [closed(CALL)]);
}

#[test]
fn whoever_opened_it_can_end_it_at_once() {
    for who in [SHOWN, LOOKER] {
        let (mut pair, shown, looker) = Pair::session();
        pair.wait(100);
        pair.home.one(who).close(Side::Units, Pair::id(who));
        pair.wait(200);
        assert!(shown.is_closed() && looker.is_closed(), "{who}");
        let other = SHOWN + LOOKER - who;
        assert_eq!(pair.home.events(who), [], "it knows");
        assert_eq!(pair.home.events(other), [closed(Pair::id(other))]);
    }
}

#[test]
fn a_connection_waits_two_seconds_for_its_cell() {
    let mut pair = Pair::new();
    pair.pass_on(SHOWN, FIRST_ACCEPTED);
    pair.wait(1900);
    assert_eq!(pair.home.events(SHOWN), []);
    pair.wait(200);
    assert_eq!(pair.home.events(SHOWN), [closed(FIRST_ACCEPTED)]);
    assert_eq!(pair.home.events(LOOKER), [closed(CALL)]);
    // This one is for the next connection.
    let late = pair.start_cell(SHOWN);
    pair.wait(1000);
    assert!(!late.is_closed());
}

#[test]
fn an_unknown_connection_and_one_that_was_passed_on_change_nothing() {
    let (mut pair, shown, looker) = Pair::session();
    let next = pair.start_cell(SHOWN);
    for id in [FIRST_ACCEPTED, FIRST_ACCEPTED + 1, 7, CALL] {
        pair.pass_on(SHOWN, id);
    }
    looker.say(b"still here");
    pair.wait(3000);
    assert_eq!(shown.hear(), b"still here");
    assert!(next.hear().is_empty() && !next.is_closed());
    assert_eq!(pair.home.events(SHOWN), []);
}

/// One that is not open yet has nothing to pass on.
#[test]
fn a_connection_that_is_not_open_is_not_passed_on() {
    let mut pair = Pair::new();
    let now = pair.home.now;
    pair.home.one(LOOKER).open_unit(2, six_of(SHOWN), now);
    pair.pass_on(LOOKER, 2);
    pair.wait(500);
    assert_eq!(pair.home.events(LOOKER), [opened(2)]);
}

/// A view that waits for the card of the first computer is closed, and another one asks
/// a second computer.
#[test]
fn of_two_cells_that_wait_the_newer_one_counts() {
    // The first one is still there, or it has ended already.
    for has_ended in [false, true] {
        let mut pair = Pair::new();
        let old = pair.start_cell(LOOKER);
        let mut old = Some(old);
        if has_ended {
            old = None;
            pair.pass_on(LOOKER, CALL);
        }
        let new = pair.start_cell(LOOKER);
        if !has_ended {
            pair.pass_on(LOOKER, CALL);
        }
        pair.pass_on(SHOWN, FIRST_ACCEPTED);
        let shown = pair.start_cell(SHOWN);
        shown.say(b"picture");
        pair.wait(200);
        assert_eq!(new.hear(), b"picture");
        assert!(old.is_none_or(|old| old.is_closed() && old.hear().is_empty()));
        // One that has its connection stays as it is.
        let next = pair.start_cell(LOOKER);
        shown.say(b"more");
        pair.wait(200);
        assert_eq!((new.hear(), next.hear()), (b"more".into(), vec![]));
    }
}

/// Whoever uses this computer from elsewhere looks at a third one from here.
#[test]
fn both_sides_at_once_do_not_disturb_each_other() {
    let mut home = Home::new(3);
    home.listen(1, true);
    home.listen(3, true);
    home.pass(1);
    // The second one looks at the first one, and that one at the third one.
    home.connect(2, 1, six_of(1));
    home.connect(1, 1, six_of(3));
    home.events(1);
    home.events(3);
    let mut passed: [Passed<End>; 3] = Default::default();
    let mut cell = |home: &mut Home, who: u8, side, id| {
        let (small, end) = small();
        passed[usize::from(who) - 1].connected(side, end);
        let now = home.now;
        passed[usize::from(who) - 1].pass(id, home.one(who), now);
        small
    };
    let shown = cell(&mut home, 1, RemoteSide::Shown, FIRST_ACCEPTED);
    let looks = cell(&mut home, 1, RemoteSide::Looker, 1);
    let first = cell(&mut home, 2, RemoteSide::Looker, 1);
    let third = cell(&mut home, 3, RemoteSide::Shown, FIRST_ACCEPTED);
    let mut wait = |home: &mut Home| {
        for _ in 0..10 {
            for who in 1..=3 {
                let now = home.now;
                passed[usize::from(who) - 1].serve(home.one(who), now);
            }
            home.pass_for(STEP);
        }
    };
    first.say(b"to the first");
    third.say(b"from the third");
    wait(&mut home);
    assert_eq!(shown.hear(), b"to the first");
    assert_eq!(looks.hear(), b"from the third");
    drop(third);
    wait(&mut home);
    assert!(looks.is_closed() && !shown.is_closed());
    shown.say(b"still here");
    wait(&mut home);
    assert_eq!(first.hear(), b"still here");
}

#[test]
fn the_end_of_either_cell_leaves_the_lines_of_the_unit() {
    for who in [SHOWN, LOOKER] {
        let mut pair = Pair::new();
        let line = pair.home.connect(LOOKER, 2, six_of(SHOWN));
        assert_eq!(line, [opened(2)]);
        pair.home.events(SHOWN);
        let mut cells = [SHOWN, LOOKER].map(|one| {
            pair.pass_on(one, Pair::id(one));
            Some(pair.start_cell(one))
        });
        pair.wait(100);
        cells[usize::from(who) - 1] = None;
        pair.wait(3000);
        assert_eq!(pair.home.events(SHOWN), [closed(FIRST_ACCEPTED)]);
        assert_eq!(pair.home.events(LOOKER), [closed(CALL)]);
        let word = b"list".into();
        pair.home.one(LOOKER).send(Side::Units, 2, word);
        pair.wait(200);
        assert_eq!(pair.home.events(SHOWN), [data(FIRST_ACCEPTED + 1, b"list")]);
    }
}

/// This computer has left the unit. Whoever sees its screen still hears why.
#[test]
fn when_nobody_can_call_any_more_a_goodbye_still_leaves() {
    let (mut pair, shown, looker) = Pair::session();
    pair.wait(100);
    pair.home.listen(SHOWN, false);
    pair.wait(1000);
    assert!(!shown.is_closed() && !looker.is_closed());
    shown.say(b"bye");
    pair.wait(500);
    assert_eq!(looker.hear(), b"bye");
    pair.wait(1000);
    assert!(shown.is_closed() && looker.is_closed());
    assert_eq!(pair.home.events(SHOWN), [closed(FIRST_ACCEPTED)]);
    assert!(!is_open(pair.home.one(SHOWN)));
}

/// The next cell for devices uses the same numbers again.
#[test]
fn without_the_cell_that_opened_it_a_connection_ends() {
    let (mut pair, shown, looker) = Pair::session();
    pair.wait(100);
    pair.home.one(LOOKER).disconnect(Side::Units);
    pair.home.events(LOOKER);
    pair.wait(200);
    assert!(shown.is_closed() && looker.is_closed());
    let next = pair.home.connect(LOOKER, CALL, six_of(SHOWN));
    assert_eq!(next, [opened(CALL)]);
}

/// The cable is out, or the address is another one.
#[test]
fn a_network_that_goes_away_ends_the_session() {
    let (mut pair, _shown, looker) = Pair::session();
    pair.wait(100);
    let now = pair.home.now;
    pair.home.one(LOOKER).set_cable(false, now);
    pair.wait(100);
    assert!(looker.is_closed());
    assert_eq!(pair.home.events(LOOKER), [closed(CALL)]);
}

/// In a round, the cell only waits for whoever may say something.
#[test]
fn nobody_waits_for_a_cell_that_has_to_wait_itself() {
    let mut pair = Pair::new();
    let looker = pair.start_cell(LOOKER);
    let count = |pair: &mut Pair| {
        let passed = &pair.passed[usize::from(LOOKER) - 1];
        passed.speakers(pair.home.one(LOOKER)).len()
    };
    assert_eq!(count(&mut pair), 1);
    looker.say(b"too early");
    pair.wait(50);
    assert_eq!(count(&mut pair), 0, "its first words are here");
    pair.pass_on(LOOKER, CALL);
    assert_eq!(count(&mut pair), 1);
    assert_eq!(pair.passed[usize::from(LOOKER) - 1].deadline(), None);
    looker.say(&long(1 << 20));
    let now = pair.home.now;
    pair.passed[usize::from(LOOKER) - 1].serve(pair.home.one(LOOKER), now);
    assert_eq!(count(&mut pair), 0, "the connection is full");
}

/// All connections of all lines, with everything that waits for somebody slow.
#[test]
fn all_connections_fit_into_the_memory_of_the_cell() {
    const HEAP: usize = 12 << 20;
    let main = include_str!("../../main.rs");
    assert!(main.contains("heap: 12 << 20"));
    let unit = BUFFERS.0 + BUFFERS.1;
    // Whoever calls is on its line before the limit for all lines counts.
    let units = MAX_LINES * (LISTENERS + MOST_ACCEPTED) * unit + (MOST - MOST_ACCEPTED) * unit;
    let homes = 2 * MOST * (RECEIVE + SEND);
    let internet = 2 * MOST * ((64 << 10) + SEND);
    let waiting = Side::ALL.len() * MOST * MOST_WAITING;
    let all = units + homes + internet + waiting;
    assert!(all + (256 << 10) < HEAP, "{all} bytes");
}
