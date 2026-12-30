//! Two and three computers use each other's mouse and keyboard.

use evolos_protocol::RemoteWish;

use super::*;

const OPERATES: [RemoteAway; 2] = [RemoteAway::Calls, RemoteAway::Open(What::Operate)];

fn operated_home(count: usize, operate: Choice) -> Home {
    let mut home = seen_home(count, Choice::Never);
    for at in 0..count {
        home.allow_managers(at, operate);
    }
    home.pass(1);
    home.forget();
    home
}

impl Home {
    fn wants_to_operate(&mut self, from: usize, to: usize, instead: bool) {
        self.open_view(from);
        let open = DevicesRequest::OpenRemote {
            id: 5,
            to: self.key_of(to),
            what: What::Operate,
            layout: "german".into(),
            instead,
        };
        self.ask(from, open);
    }

    fn operate(&mut self, from: usize, to: usize) {
        self.wants_to_operate(from, to, false);
        assert_eq!(self.away(from), OPERATES, "{from} to {to}");
        assert_eq!(self.sees(from), Some(to));
    }
}

#[test]
fn every_manager_operates_every_other_one() {
    let mut home = operated_home(3, Choice::Always);
    for (from, to) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        home.operate(from, to);
        let events = home.pcs[to].events.iter();
        let mut told = events.filter_map(|event| match event {
            DevicesEvent::Session(session) => Some(session.clone()),
            _ => None,
        });
        let session = told.next().expect("the bar says it");
        assert_eq!((session.what, session.end), (What::Operate, None));
        assert_eq!((&*session.with, &*session.layout), (NAMES[from], "german"));
        home.pass(100);
        assert_eq!(home.sees(from), Some(to));
        home.close(from, Looker);
        assert_eq!(home.away(from), [ended(RemoteEnd::Closed)]);
        home.pass(3);
        home.assert_no_sessions();
        let visit = home.visits(to).remove(0);
        assert_eq!((visit.what, visit.seconds), (What::Operate, Some(100)));
        assert_eq!((visit.who, &*visit.name), (home.key_of(from), NAMES[from]));
    }
}

/// Mouse and keyboard need their own yes.
#[test]
fn whoever_may_only_see_does_not_operate() {
    let mut home = seen_home(2, Choice::Always);
    home.wants_to_operate(0, 1, true);
    let never = RemoteAway::Refused(RemoteRefusal::Never);
    assert_eq!(home.away(0), [RemoteAway::Calls, never]);
    home.look_in(0, 1);
    let mut home = operated_home(2, Choice::Ask);
    home.wants_to_operate(0, 1, false);
    let card = home.card(1);
    assert_eq!(card.wish, RemoteWish::Session(What::Operate));
    home.say(1, card.number, RemoteAnswer::Yes);
    let states = [
        RemoteAway::Calls,
        RemoteAway::Asks,
        RemoteAway::Open(What::Operate),
    ];
    assert_eq!(home.away(0), states);
    // Whoever may operate may also see.
    home.close(0, Looker);
    home.away(0);
    home.allow_managers(1, Choice::Always);
    home.look_in(0, 1);
}

#[test]
fn the_x_there_with_the_mouse_from_here_is_no_stop() {
    for hangs in [false, true] {
        let mut home = operated_home(3, Choice::Always);
        home.operate(2, 1);
        home.bar(1);
        // Without the goodbye, the one that looked asks.
        home.pcs[1].small.hang = hangs;
        home.ask(1, DevicesRequest::CloseFromAfar);
        home.pass(5);
        assert_eq!(home.away(2), [ended(RemoteEnd::Closed)], "{hangs}");
        let closed = Some(RemoteEnd::Closed);
        assert_eq!(home.bar(1), [("Office".into(), closed.clone())]);
        assert_eq!(home.how_visits_ended(1), [closed]);
        home.assert_no_sessions();
        home.pcs[1].small.hang = false;
        home.operate(2, 1);
        // With a hand there, it is one.
        home.close(1, Shown);
        assert_eq!(home.away(2), [ended(RemoteEnd::StoppedThere)]);
    }
}

#[test]
fn whoever_loses_the_right_is_out_at_once() {
    type Do = fn(&mut Home);
    let all: [(Do, RemoteEnd); 5] = [
        (
            |home| home.allow_managers(1, Choice::Never),
            RemoteEnd::Choice,
        ),
        (
            |home| home.allow_managers(1, Choice::Ask),
            RemoteEnd::Choice,
        ),
        // It may still see, but this is less.
        (
            |home| home.allow_to_see(1, Choice::Always),
            RemoteEnd::Choice,
        ),
        (
            |home| {
                let office = home.key_of(2);
                home.ask(0, DevicesRequest::RemoveManager(office));
            },
            RemoteEnd::Unit,
        ),
        (
            |home| home.ask(1, DevicesRequest::LeaveUnit),
            RemoteEnd::Unit,
        ),
    ];
    for (act, why) in all {
        let mut home = operated_home(3, Choice::Always);
        home.operate(2, 1);
        home.bar(1);
        act(&mut home);
        home.pass(5);
        assert_eq!(home.away(2), [ended(why.clone())]);
        assert_eq!(home.bar(1), [("Office".into(), Some(why))]);
        home.assert_no_sessions();
        let is_removed = home.pcs[0].center.devices.unit().unwrap().members.all.len() < 3;
        if is_removed {
            home.wants_to_operate(2, 1, true);
            home.pass(30);
            assert_eq!(home.sees(2), None, "it is out for good");
        }
    }
}

#[test]
fn removing_one_manager_leaves_the_other_one_alone() {
    let mut home = operated_home(3, Choice::Always);
    home.operate(0, 1);
    let office = home.key_of(2);
    home.ask(0, DevicesRequest::RemoveManager(office));
    home.pass(30);
    assert_eq!(home.sees(0), Some(1));
    assert_eq!(home.away(0), []);
}

#[test]
fn two_managers_want_to_operate_the_same_computer() {
    let mut home = operated_home(3, Choice::Always);
    home.operate(1, 0);
    home.wants_to_operate(2, 0, false);
    assert_eq!(home.away(2), [RemoteAway::Calls, busy("Kitchen")]);
    // Also somebody who only wants to see.
    home.see(2, 0, false);
    assert_eq!(home.away(2), [RemoteAway::Calls, busy("Kitchen")]);
    assert_eq!(home.sees(1), Some(0), "nobody disturbs it");
    for (new, old) in [(2, 1), (1, 2), (2, 1)] {
        home.wants_to_operate(new, 0, true);
        assert_eq!(home.away(new), OPERATES);
        let replaced = RemoteEnd::Replaced(NAMES[new].into());
        assert_eq!(home.away(old), [ended(replaced)]);
        assert_eq!((home.sees(new), home.sees(old)), (Some(0), None));
    }
    // Each at another computer, at the same time.
    home.operate(0, 1);
    assert_eq!((home.sees(0), home.sees(2)), (Some(1), Some(0)));
}

/// What a person chose there once is on the stick, so nobody has to be there again.
#[test]
fn after_a_restart_it_can_be_operated_with_nobody_there() {
    let mut home = operated_home(2, Choice::Always);
    home.operate(0, 1);
    home.pass(5);
    home.start_again(1);
    home.pass(5);
    assert_eq!(home.away(0), [ended(RemoteEnd::Line)]);
    home.pass(20);
    home.away(0);
    home.operate(0, 1);
    let ends = home.how_visits_ended(1);
    assert_eq!(ends, [None, None], "nobody could write down the first end");
}

#[test]
fn a_line_that_breaks_while_somebody_operates_can_come_back_at_once() {
    let mut home = operated_home(3, Choice::Always);
    for _ in 0..3 {
        home.operate(1, 2);
        home.break_session(1);
        home.pass(3);
        assert_eq!(home.away(1), [ended(RemoteEnd::Line)]);
        home.assert_no_sessions();
    }
}
