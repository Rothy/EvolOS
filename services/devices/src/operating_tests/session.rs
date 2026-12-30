//! Two and three computers see each other's screens. The small cells are played too.

use evolos_protocol::{RemoteAway, RemoteEnd, RemoteSession, RemoteSide, Visit, What};

use super::*;

mod hands;

use RemoteSide::{Looker, Shown};

const STARTED: u64 = 1_800_000_000;
/// Seconds since 1970 at each computer, when the clock of the home stands at zero.
fn began(home: &Home) -> Option<u64> {
    Some(STARTED + home.now.as_secs())
}

fn seen_home(count: usize, see: Choice) -> Home {
    let mut home = home(count, Choice::Never);
    for at in 0..count {
        home.pcs[at].center.set_time(STARTED * 1000);
        home.allow_to_see(at, see);
    }
    home.pass(1);
    home.forget();
    home
}

fn busy(name: &str) -> RemoteAway {
    RemoteAway::Refused(RemoteRefusal::Busy(name.into()))
}

fn ended(end: RemoteEnd) -> RemoteAway {
    RemoteAway::Ended(end)
}

const OPENED: [RemoteAway; 2] = [RemoteAway::Calls, RemoteAway::Open(What::See)];

impl Home {
    fn allow_to_see(&mut self, at: usize, see: Choice) {
        let choice = RemoteChoice::new(see, Choice::Never);
        self.ask(at, DevicesRequest::AllowRemote(choice));
    }

    /// A person opens the view and asks for the other computer.
    fn see(&mut self, from: usize, to: usize, instead: bool) {
        self.open_view(from);
        let to = self.key_of(to);
        self.ask(
            from,
            DevicesRequest::OpenRemote {
                id: 5,
                to,
                what: What::See,
                layout: "german".into(),
                instead,
            },
        );
    }

    /// The first one sees the screen of the second one.
    fn look_in(&mut self, from: usize, to: usize) {
        self.see(from, to, false);
        assert_eq!(self.away(from), OPENED, "{from} to {to}");
        assert_eq!(self.sees(from), Some(to));
    }

    fn close(&mut self, at: usize, side: RemoteSide) {
        self.ask(at, DevicesRequest::CloseRemote(side));
    }

    /// What the one that looks has heard.
    fn away(&mut self, at: usize) -> Vec<RemoteAway> {
        let events = &mut self.pcs[at].events;
        let events = events.extract_if(.., |event| matches!(event, DevicesEvent::Away { .. }));
        let states = events.map(|event| match event {
            DevicesEvent::Away { id: 5, state } => state,
            _ => unreachable!(),
        });
        states.collect()
    }

    /// What the bar at the computer that is shown has said.
    fn bar(&mut self, at: usize) -> Vec<(String, Option<RemoteEnd>)> {
        let events = &mut self.pcs[at].events;
        let events = events.extract_if(.., |event| matches!(event, DevicesEvent::Session(_)));
        let bars = events.map(|event| match event {
            DevicesEvent::Session(RemoteSession {
                with, layout, end, ..
            }) => {
                assert_eq!(layout, "german");
                (with, end)
            }
            _ => unreachable!(),
        });
        bars.collect()
    }

    fn visits(&mut self, at: usize) -> Vec<Visit> {
        self.pcs[at].events.clear();
        self.ask(at, DevicesRequest::ReadVisits);
        let events = self.pcs[at].events.drain(..);
        let visits = events.flat_map(|event| match event {
            DevicesEvent::Visits { visits, .. } => visits,
            other => panic!("{other:?}"),
        });
        visits.collect()
    }

    fn how_visits_ended(&mut self, at: usize) -> Vec<Option<RemoteEnd>> {
        let visits = self.visits(at).into_iter();
        visits.map(|visit| visit.end).collect()
    }
}

#[test]
fn every_manager_sees_every_other_one() {
    let mut home = seen_home(3, Choice::Always);
    for (from, to) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        let began = began(&home);
        home.look_in(from, to);
        let name = NAMES[from].to_owned();
        assert_eq!(home.bar(to), [(name.clone(), None)]);
        // Longer than every call.
        home.pass(200);
        assert_eq!(home.sees(from), Some(to));
        home.close(from, Looker);
        assert_eq!(home.away(from), [ended(RemoteEnd::Closed)]);
        let end = Some(RemoteEnd::Closed);
        assert_eq!(home.bar(to), [(name.clone(), end.clone())]);
        home.pass(3);
        home.assert_no_sessions();
        let who = home.key_of(from);
        let visit = Visit {
            began,
            seconds: Some(200),
            who,
            name,
            what: What::See,
            end,
        };
        assert_eq!(home.visits(to)[0], visit, "{from} to {to}");
        assert_eq!(
            home.pcs[3 - from - to].events,
            [],
            "nobody else hears of it"
        );
    }
}

/// "Always": nobody has to be there. "Ask": somebody has to agree each time.
#[test]
fn a_person_there_decides_who_sees_the_screen() {
    let mut home = seen_home(2, Choice::Ask);
    for answer in [RemoteAnswer::No, RemoteAnswer::Yes] {
        home.see(0, 1, false);
        home.pass(50);
        assert_eq!(home.away(0), [RemoteAway::Calls, RemoteAway::Asks]);
        let card = home.card(1);
        home.say(1, card.number, answer);
        let is_yes = answer == RemoteAnswer::Yes;
        let next = match is_yes {
            true => RemoteAway::Open(What::See),
            false => RemoteAway::Refused(RemoteRefusal::No),
        };
        assert_eq!(home.away(0), [next]);
        assert_eq!(home.sees(0), is_yes.then_some(1));
    }
    let mut home = seen_home(2, Choice::Never);
    home.see(0, 1, true);
    let never = RemoteAway::Refused(RemoteRefusal::Never);
    assert_eq!(home.away(0), [RemoteAway::Calls, never]);
}

#[test]
fn whatever_ends_it_there_reaches_the_one_that_looks() {
    type Do = fn(&mut Home);
    let all: [(Do, RemoteEnd); 7] = [
        (|home| home.close(1, Shown), RemoteEnd::StoppedThere),
        // The view hears nothing, and asks.
        (|home| home.stop_showing(1), RemoteEnd::StoppedThere),
        (
            |home| home.allow_to_see(1, Choice::Never),
            RemoteEnd::Choice,
        ),
        (|home| home.allow_to_see(1, Choice::Ask), RemoteEnd::Choice),
        (
            |home| {
                let kitchen = home.key_of(1);
                home.ask(0, DevicesRequest::RemoveManager(kitchen));
            },
            RemoteEnd::Unit,
        ),
        (
            |home| home.ask(1, DevicesRequest::LeaveUnit),
            RemoteEnd::Unit,
        ),
        (|home| home.crash(1, Shown), RemoteEnd::Fault),
    ];
    for (act, why) in all {
        let mut home = seen_home(3, Choice::Always);
        home.look_in(2, 1);
        home.bar(1);
        home.pass(10);
        act(&mut home);
        home.pass(5);
        assert_eq!(home.away(2), [ended(why.clone())]);
        home.assert_no_sessions();
        let bar = [(NAMES[2].to_owned(), Some(why.clone()))];
        assert_eq!(home.bar(1), bar);
        // Whoever was removed does not know it yet.
        let is_member = home.pcs[1].center.devices.unit().is_some();
        let visits = home.visits(1);
        assert_eq!(
            visits.len(),
            usize::from(is_member),
            "they go with the unit"
        );
        for visit in visits {
            assert!(
                visit
                    .seconds
                    .is_some_and(|seconds| (10..12).contains(&seconds))
            );
            assert_eq!(visit.end, Some(why.clone()));
        }
    }
}

#[test]
fn a_stop_with_always_keeps_nobody_away() {
    let mut home = seen_home(2, Choice::Always);
    for _ in 0..3 {
        home.look_in(0, 1);
        home.stop_showing(1);
        assert_eq!(home.away(0), [ended(RemoteEnd::StoppedThere)]);
    }
    assert_eq!(home.visits(1).len(), 3);
}

#[test]
fn a_small_cell_that_hangs_holds_nothing() {
    for (at, side) in [(0, Looker), (1, Shown)] {
        let mut home = seen_home(2, Choice::Always);
        home.look_in(0, 1);
        home.pcs[at].small.hang = true;
        home.close(at, side);
        home.pass(5);
        home.assert_no_sessions();
        let end = match side {
            Looker => RemoteEnd::Closed,
            Shown => RemoteEnd::StoppedThere,
        };
        assert_eq!(home.away(0), [ended(end)]);
        assert_eq!(home.visits(1).len(), 1);
        home.pcs[at].small.hang = false;
        home.look_in(0, 1);
    }
}

#[test]
fn a_view_that_crashes_ends_it_on_both_sides() {
    let mut home = seen_home(2, Choice::Always);
    home.look_in(1, 0);
    home.crash(1, Looker);
    home.pass(5);
    assert_eq!(home.away(1), [ended(RemoteEnd::Fault)]);
    home.assert_no_sessions();
    assert_eq!(home.how_visits_ended(0), [Some(RemoteEnd::Line)]);
}

/// The power goes, or only the cell `devices` ends.
#[test]
fn a_restart_ends_it_and_the_visit_is_not_lost() {
    // The computer that is shown.
    let mut home = seen_home(2, Choice::Always);
    let began = began(&home);
    home.look_in(0, 1);
    home.pass(5);
    home.start_again(1);
    home.pass(5);
    assert_eq!(home.away(0), [ended(RemoteEnd::Line)]);
    home.assert_no_sessions();
    let visits = home.visits(1);
    let [visit] = &visits[..] else {
        panic!("{visits:?}");
    };
    // Nobody could write down when it ended.
    assert_eq!(
        (visit.began, visit.seconds, &visit.end),
        (began, None, &None)
    );
    home.pass(20);
    home.away(0);
    home.look_in(0, 1);
    // The one that looks.
    home.start_again(0);
    home.pass(5);
    home.assert_no_sessions();
    assert_eq!(home.how_visits_ended(1), [Some(RemoteEnd::Line), None]);
}

/// The lines of the unit end then, but not the session.
#[test]
fn it_goes_on_while_the_active_manager_changes() {
    for (from, to) in [(1, 0), (0, 1), (1, 2), (2, 0)] {
        let mut home = seen_home(3, Choice::Always);
        home.look_in(from, to);
        let kitchen = home.key_of(1);
        home.ask(0, DevicesRequest::ChangeActive(kitchen));
        home.pass(10);
        let done = DevicesEvent::Changing(Changing::Done);
        assert!(home.pcs[0].events.contains(&done), "{from} to {to}");
        assert_eq!(home.sees(from), Some(to), "{from} to {to}");
        assert_eq!(home.away(from), []);
        home.close(from, Looker);
        assert_eq!(home.away(from), [ended(RemoteEnd::Closed)]);
    }
    // Also if the active one is gone.
    let mut home = seen_home(3, Choice::Always);
    home.look_in(1, 2);
    home.switch_off(0);
    home.pass(5);
    home.ask(2, DevicesRequest::TakeOver);
    home.pass(60);
    assert_eq!(home.sees(1), Some(2));
}

#[test]
fn a_line_that_breaks_ends_it_and_connecting_again_works_at_once() {
    let mut home = seen_home(3, Choice::Always);
    home.look_in(1, 2);
    home.break_session(1);
    home.pass(3);
    assert_eq!(home.away(1), [ended(RemoteEnd::Line)]);
    home.assert_no_sessions();
    home.look_in(1, 2);
    // Only this side has noticed it, and the other one still shows its screen.
    home.split();
    home.is_split = false;
    home.away(1);
    home.pass(10);
    home.away(1);
    home.look_in(1, 2);
}

/// Each at another computer.
#[test]
fn several_sessions_go_on_at_the_same_time() {
    let mut home = seen_home(3, Choice::Always);
    home.look_in(0, 1);
    // This one is shown and looks at a third one. The other way round, nobody new gets
    // in, so nobody can look in a circle.
    home.look_in(1, 2);
    assert_eq!((home.sees(0), home.sees(1)), (Some(1), Some(2)));
    home.see(2, 0, false);
    let elsewhere = RemoteRefusal::Elsewhere(NAMES[1].into());
    assert_eq!(
        home.away(2),
        [RemoteAway::Calls, RemoteAway::Refused(elsewhere)]
    );
    home.close(0, Looker);
    assert_eq!(home.sees(1), Some(2));
}

#[test]
fn two_managers_want_the_same_computer() {
    let mut home = seen_home(3, Choice::Always);
    home.look_in(1, 0);
    home.bar(0);
    home.see(2, 0, false);
    assert_eq!(home.away(2), [RemoteAway::Calls, busy("Kitchen")]);
    assert_eq!(home.sees(1), Some(0), "nobody disturbs it");
    home.see(2, 0, true);
    assert_eq!(home.away(2), OPENED);
    assert_eq!((home.sees(1), home.sees(2)), (None, Some(0)));
    let replaced = RemoteEnd::Replaced("Office".into());
    assert_eq!(home.away(1), [ended(replaced.clone())]);
    let bars = [
        ("Kitchen".into(), Some(replaced.clone())),
        ("Office".into(), None),
    ];
    assert_eq!(home.bar(0), bars);
    assert_eq!(home.how_visits_ended(0), [None, Some(replaced)]);
    // And back again.
    home.see(1, 0, true);
    let replaced = RemoteEnd::Replaced("Kitchen".into());
    assert_eq!(home.away(2), [ended(replaced)]);
    assert_eq!(home.sees(1), Some(0));
}

/// The goodbye does not arrive, so the one that looked asks.
#[test]
fn whoever_was_replaced_without_a_goodbye_still_hears_by_whom() {
    let mut home = seen_home(3, Choice::Always);
    home.look_in(1, 0);
    home.pcs[0].small.hang = true;
    home.see(2, 0, true);
    home.pass(5);
    let replaced = RemoteEnd::Replaced("Office".into());
    assert_eq!(home.away(1), [ended(replaced)]);
    assert_eq!(home.sees(2), Some(0));
}

#[test]
fn a_computer_from_which_somebody_looks_can_still_be_reached() {
    let mut home = seen_home(3, Choice::Always);
    // The active one sees the kitchen, and from there the office.
    home.look_in(0, 1);
    home.look_in(1, 2);
    home.break_session(0);
    home.pass(3);
    assert_eq!(home.away(0), [ended(RemoteEnd::Line)]);
    assert_eq!(home.sees(1), Some(2), "that one goes on");
    home.see(0, 1, false);
    let elsewhere = RemoteRefusal::Elsewhere("Office".into());
    assert_eq!(
        home.away(0),
        [RemoteAway::Calls, RemoteAway::Refused(elsewhere)]
    );
    home.see(0, 1, true);
    assert_eq!(home.away(0), OPENED);
    assert_eq!((home.sees(0), home.sees(1)), (Some(1), None));
    assert_eq!(home.away(1), [ended(RemoteEnd::Closed)]);
    assert_eq!(home.how_visits_ended(2), [Some(RemoteEnd::Closed)]);
}

/// Wherever the line breaks, both sides agree in the end.
#[test]
fn whatever_gets_lost_nobody_sees_a_screen_without_a_trace() {
    let mut opened = 0;
    for (from, to) in [(0, 1), (1, 0), (1, 2)] {
        for who in [from, to] {
            for count in 0..8 {
                let mut home = seen_home(3, Choice::Always);
                assert!(home.look(from, to).is_ok());
                home.breaks = Some((who, count));
                home.see(from, to, false);
                home.pass(30);
                let what = format!("{from} to {to}, {who} after {count}");
                let away = home.away(from);
                let is_end = |state: &RemoteAway| {
                    matches!(state, RemoteAway::Refused(_) | RemoteAway::Ended(_))
                };
                let ends = away.iter().filter(|state| is_end(state)).count();
                let sees = home.sees(from) == Some(to);
                assert_eq!(ends, usize::from(!sees), "{what}: {away:?}");
                match (&home.how_visits_ended(to)[..], sees) {
                    ([None], true) | ([], false) => {}
                    // Its yes was the last thing that it said, so it counts there.
                    ([Some(RemoteEnd::Line)], false) => {}
                    other => panic!("{what}: {other:?}"),
                }
                opened += usize::from(sees);
                home.close(from, Looker);
                home.pass(5);
                home.assert_no_sessions();
                home.away(from);
                home.breaks = None;
                home.look_in(from, to);
            }
        }
    }
    assert!(opened > 0);
}

#[test]
fn no_name_is_in_the_log() {
    let mut home = seen_home(3, Choice::Always);
    home.look_in(1, 0);
    home.see(2, 0, false);
    home.see(2, 0, true);
    home.see(1, 0, false);
    home.close(2, Looker);
    home.pass(5);
    for pc in &home.pcs {
        for line in &pc.log {
            assert!(line.starts_with("remote: "), "{line}");
            assert!(!NAMES[1..].iter().any(|name| line.contains(name)), "{line}");
        }
    }
    let lines = [
        "remote: a manager wants See",
        "remote: agreed to See",
        "remote: begins: See",
        "remote: a manager wants See",
        "remote: refused: Busy",
    ];
    assert_eq!(home.pcs[0].log[..5], lines);
}
