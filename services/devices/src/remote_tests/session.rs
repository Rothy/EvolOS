//! Sessions on both sides, with small cells, a manager of the cells and other computers
//! that only the tests play.

use evolos_protocol::{
    MAX_LAYOUT, MOST_VISITS, RemoteAway, RemoteEnd, RemoteSecret, RemoteSession, RemoteSide,
    SessionEvent, SessionRequest, SessionStart, VISITS_PER_MESSAGE, Visit, What,
};

use super::*;
use crate::ForRemote;

mod operate;

use RemoteSide::{Looker, Shown};
use SessionEvent::{Ended, Works};

const SECRET: RemoteSecret = RemoteSecret([0xAB; 32]);
/// On the clock on the wall, in seconds since 1970, when the clock of the cells began.
const STARTED: u64 = 1_800_000_000;

fn open(instead: bool) -> Call {
    Call::Open {
        what: What::See,
        layout: "german".into(),
        secret: SECRET,
        instead,
    }
}

fn session(with: &str, end: Option<RemoteEnd>) -> DevicesEvent {
    DevicesEvent::Session(RemoteSession {
        with: with.into(),
        what: What::See,
        layout: "german".into(),
        end,
    })
}

fn away(id: u32, state: RemoteAway) -> DevicesEvent {
    DevicesEvent::Away { id, state }
}

fn say_end(side: RemoteSide, why: RemoteEnd) -> ForRemote {
    ForRemote::Say(side, SessionRequest::End(why))
}

fn over_now(side: RemoteSide) -> Vec<ForRemote> {
    match side {
        Shown => vec![ForRemote::Close, ForRemote::Drop(Shown)],
        Looker => vec![ForRemote::Drop(Looker)],
    }
}

impl Pc {
    /// Managers may see this one.
    fn seen(see: Choice) -> Pc {
        let mut pc = Pc::new(Choice::Never);
        pc.center.set_time(STARTED * 1000);
        pc.allow_to_see(see);
        pc.chat.clear();
        pc
    }

    fn allow_to_see(&mut self, see: Choice) {
        let choice = RemoteChoice::new(see, Choice::Never);
        self.ask(DevicesRequest::AllowRemote(choice));
    }

    fn cells(&mut self) -> Vec<ForRemote> {
        core::iter::from_fn(|| self.center.next_remote()).collect()
    }

    /// What the small cell has to know at its start.
    fn start(&mut self, side: RemoteSide) -> SessionStart {
        match &self.cells()[..] {
            [ForRemote::Say(to, SessionRequest::Start(start))] if *to == side => start.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn channel(&mut self, side: RemoteSide) {
        let effects = self.center.session_connected(side, self.now);
        self.follow(effects);
    }

    fn small(&mut self, side: RemoteSide, event: SessionEvent) {
        let effects = self.center.session(side, event, self.now);
        self.follow(effects);
    }

    fn lose_small(&mut self, side: RemoteSide) {
        let effects = self.center.session_lost(side, self.now);
        self.follow(effects);
    }

    fn stopped(&mut self) {
        let effects = self.center.remote_stopped(self.now);
        self.follow(effects);
    }

    fn line_over(&mut self, id: u32, why: RemoteEnd) {
        self.act(Act::Over { id, why });
    }

    /// This manager sees the screen here from now on.
    fn show_to(&mut self, id: u32, from: PublicKey) {
        self.asked(id, from, open(false));
        self.works(id);
        self.chat();
        self.log();
    }

    /// Everything from the start of the small cell to the yes.
    fn works(&mut self, id: u32) {
        assert_eq!(self.cells(), [ForRemote::Open(What::See)]);
        assert_eq!(self.answers(), [], "not before it works");
        self.channel(Shown);
        assert_eq!(self.start(Shown).secret, SECRET);
        assert_eq!(self.answers(), [], "not before it works");
        self.small(Shown, Works);
        assert_eq!(self.answers(), [(id, Answer::Yes)]);
    }

    fn see(&mut self, id: u32, to: PublicKey) {
        self.ask(DevicesRequest::OpenRemote {
            id,
            to,
            what: What::See,
            layout: "us".into(),
            instead: false,
        });
    }

    /// Somebody here sees the kitchen, with this call.
    fn sees_kitchen(&mut self, wish: u32) -> u32 {
        self.channel(Looker);
        self.see(wish, KITCHEN);
        let call = self.calls().count;
        self.answered(call, Ok(Answer::Yes));
        self.start(Looker);
        self.small(Looker, Works);
        self.chat();
        self.called();
        self.log();
        call
    }

    fn ended(&mut self) -> Vec<(u32, bool)> {
        core::mem::take(&mut self.calls().ended)
    }

    fn visits(&mut self) -> Vec<Visit> {
        self.ask(DevicesRequest::ReadVisits);
        let events = self.chat().into_iter();
        let visits = events.flat_map(|event| match event {
            DevicesEvent::Visits { visits, .. } => visits,
            other => panic!("{other:?}"),
        });
        visits.collect()
    }

    fn why(&mut self, from: PublicKey) -> Option<RemoteEnd> {
        self.asked(99, from, Call::Why);
        match &self.answers()[..] {
            [(99, Answer::Ended(end))] => end.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Nobody is here any more, and nothing is left to do.
    fn is_free(&mut self) {
        self.wait(60_000);
        assert_eq!((self.cells(), self.answers()), (vec![], vec![]));
        assert_eq!((self.chat(), self.called()), (vec![], vec![]));
    }
}

#[test]
fn a_manager_sees_the_screen_until_it_closes_the_view() {
    let mut pc = Pc::seen(Choice::Always);
    pc.asked(1, KITCHEN, open(false));
    pc.works(1);
    assert_eq!(pc.chat(), [session("Kitchen", None)]);
    let mut visit = Visit {
        began: Some(STARTED + 1000),
        seconds: None,
        who: KITCHEN,
        name: "Kitchen".into(),
        what: What::See,
        end: None,
    };
    assert_eq!(pc.visits(), [visit.clone()]);
    pc.wait(90_500);
    assert_eq!(pc.why(KITCHEN), None, "it goes on");
    pc.small(Shown, Ended(RemoteEnd::Closed));
    assert_eq!(pc.cells(), over_now(Shown));
    assert_eq!(pc.ended(), [(1, true)], "its goodbye still arrives");
    let end = Some(RemoteEnd::Closed);
    assert_eq!(pc.chat(), [session("Kitchen", end.clone())]);
    visit.seconds = Some(90);
    visit.end.clone_from(&end);
    assert_eq!(pc.visits(), [visit]);
    assert_eq!(pc.why(KITCHEN), end);
    assert_eq!(pc.why(ATTIC), None);
    let lines = [
        "remote: a manager wants See",
        "remote: agreed to See",
        "remote: begins: See",
        "remote: over: Closed",
    ];
    assert_eq!(pc.log(), lines);
    pc.line_over(1, RemoteEnd::Line);
    pc.is_free();
}

#[test]
fn who_may_not_see_the_screen_hears_why() {
    let mut pc = Pc::seen(Choice::Never);
    pc.asked(1, KITCHEN, open(true));
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::Never))]);
    pc.allow_to_see(Choice::Always);
    pc.asked(2, STRANGER, open(true));
    assert_eq!(pc.answers(), [(2, refused(RemoteRefusal::Never))]);
    pc.asked(
        3,
        KITCHEN,
        Call::Open {
            what: What::Operate,
            layout: String::new(),
            secret: SECRET,
            instead: false,
        },
    );
    assert_eq!(pc.answers(), [(3, refused(RemoteRefusal::Never))]);
    assert_eq!(pc.cells(), []);
    let mut pc = Pc::without_choice();
    pc.asked(1, KITCHEN, open(false));
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::NotNow))]);
}

#[test]
fn a_person_decides_about_the_screen_with_ask() {
    for answer in [RemoteAnswer::Yes, RemoteAnswer::No] {
        let mut pc = Pc::seen(Choice::Ask);
        pc.asked(1, KITCHEN, open(false));
        assert_eq!(pc.answers(), [(1, Answer::Asks)]);
        let events = pc.chat();
        let [DevicesEvent::RemoteQuestion(Some(question))] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(question.wish, RemoteWish::Session(What::See));
        assert_eq!((&*question.from, question.seconds), ("Kitchen", Some(60)));
        assert_eq!(pc.cells(), [], "nobody has agreed");
        pc.asked(2, ATTIC, open(true));
        assert_eq!(pc.answers(), [(2, refused(RemoteRefusal::NotNow))]);
        pc.say(question.number, answer);
        if answer == RemoteAnswer::Yes {
            pc.works(1);
            assert_eq!(pc.chat(), [over(), session("Kitchen", None)]);
        } else {
            assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::No))]);
            assert_eq!(pc.chat(), [over()]);
            pc.is_free();
        }
    }
}

#[test]
fn whoever_asks_again_gets_a_new_card() {
    let mut pc = Pc::seen(Choice::Ask);
    pc.asked(1, KITCHEN, open(false));
    let first = pc.number();
    pc.answers();
    // Its line has broken, and nobody has noticed it here.
    pc.asked(2, KITCHEN, open(false));
    let not_now = (1, refused(RemoteRefusal::NotNow));
    assert_eq!(pc.answers(), [not_now, (2, Answer::Asks)]);
    let events = pc.chat();
    let [gone, DevicesEvent::RemoteQuestion(Some(second))] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(gone, &over());
    pc.say(first, RemoteAnswer::Yes);
    assert_eq!((pc.cells(), pc.answers()), (vec![], vec![]));
    pc.say(second.number, RemoteAnswer::Yes);
    pc.works(2);
}

#[test]
fn a_card_for_the_screen_ends_like_every_other_one() {
    let mut pc = Pc::seen(Choice::Ask);
    pc.asked(1, KITCHEN, open(false));
    pc.wait(60_000);
    let ends = [(1, Answer::Asks), (1, refused(RemoteRefusal::NoAnswer))];
    assert_eq!(pc.answers(), ends);
    pc.asked(2, KITCHEN, open(false));
    pc.allow_to_see(Choice::Never);
    let ends = [(2, Answer::Asks), (2, refused(RemoteRefusal::Never))];
    assert_eq!(pc.answers(), ends);
    pc.allow_to_see(Choice::Ask);
    pc.asked(3, KITCHEN, open(false));
    pc.act(Act::Gone { id: 3 });
    pc.answers();
    pc.chat();
    pc.is_free();
}

/// Each of these ends it at once, with a goodbye.
#[test]
fn whoever_ends_it_here_says_goodbye_first() {
    type Do = fn(&mut Pc);
    let all: [(Do, RemoteEnd); 4] = [
        (
            |pc| pc.ask(DevicesRequest::CloseRemote(Shown)),
            RemoteEnd::StoppedThere,
        ),
        (|pc| pc.allow_to_see(Choice::Never), RemoteEnd::Choice),
        (|pc| pc.allow_to_see(Choice::Ask), RemoteEnd::Choice),
        (|pc| pc.line_over(1, RemoteEnd::Unit), RemoteEnd::Unit),
    ];
    for (act, why) in all {
        for answers in [true, false] {
            let mut pc = Pc::seen(Choice::Always);
            pc.show_to(1, KITCHEN);
            act(&mut pc);
            assert_eq!(pc.cells(), [say_end(Shown, why.clone())]);
            assert_eq!(pc.why(KITCHEN), Some(why.clone()));
            if answers {
                // Its connection can be gone before it says so.
                pc.line_over(1, RemoteEnd::Line);
                pc.small(Shown, Ended(RemoteEnd::Line));
            } else {
                pc.wait(999);
                assert_eq!(pc.cells(), []);
                pc.wait(1);
            }
            assert_eq!(pc.cells(), over_now(Shown));
            assert_eq!(pc.ended(), [(1, answers)]);
            let end = session("Kitchen", Some(why.clone()));
            assert_eq!(pc.chat().last(), Some(&end));
            assert_eq!(pc.why(KITCHEN), Some(why.clone()));
            assert_eq!(pc.visits()[0].end, Some(why.clone()));
            pc.is_free();
        }
    }
}

/// "Always" means always, also right after a stop.
#[test]
fn after_a_stop_a_manager_may_come_back_at_once() {
    let mut pc = Pc::seen(Choice::Always);
    pc.show_to(1, KITCHEN);
    pc.stopped();
    assert_eq!(pc.cells(), over_now(Shown));
    let end = Some(RemoteEnd::StoppedThere);
    assert_eq!(pc.chat(), [session("Kitchen", end.clone())]);
    // The end of the small cell and of its connection say nothing new.
    pc.lose_small(Shown);
    pc.line_over(1, RemoteEnd::Line);
    assert_eq!((pc.chat(), pc.cells()), (vec![], vec![]));
    assert_eq!(pc.why(KITCHEN), end);
    pc.ended();
    pc.show_to(2, KITCHEN);
    assert_eq!(pc.why(KITCHEN), None);
}

#[test]
fn more_than_was_agreed_ends_nothing() {
    let mut pc = Pc::seen(Choice::Ask);
    pc.asked(1, KITCHEN, open(false));
    let number = pc.number();
    pc.answers();
    pc.say(number, RemoteAnswer::Yes);
    pc.works(1);
    pc.allow_to_see(Choice::Always);
    // This one was allowed only now, and everybody can change it back.
    pc.allow_to_see(Choice::Ask);
    pc.wait(100_000);
    assert_eq!(pc.cells(), []);
}

#[test]
fn what_ends_first_has_a_second_to_say_why() {
    let line = |pc: &mut Pc| pc.line_over(1, RemoteEnd::Line);
    let begin = || {
        let mut pc = Pc::seen(Choice::Always);
        pc.show_to(1, KITCHEN);
        line(&mut pc);
        assert_eq!((pc.cells(), pc.chat()), (vec![], vec![]));
        pc.wait(900);
        pc
    };
    let end = |pc: &mut Pc| match &pc.chat()[..] {
        [DevicesEvent::Session(session)] => session.end.clone().unwrap(),
        other => panic!("{other:?}"),
    };
    let mut pc = begin();
    pc.small(Shown, Ended(RemoteEnd::Closed));
    assert_eq!(end(&mut pc), RemoteEnd::Closed);
    let mut pc = begin();
    pc.stopped();
    assert_eq!(end(&mut pc), RemoteEnd::StoppedThere);
    let mut pc = begin();
    pc.lose_small(Shown);
    assert_eq!(end(&mut pc), RemoteEnd::Fault);
    let mut pc = begin();
    pc.wait(100);
    assert_eq!(end(&mut pc), RemoteEnd::Line);
    assert_eq!(pc.cells(), over_now(Shown));
}

#[test]
fn a_small_cell_that_does_not_work_shows_nothing() {
    type Do = fn(&mut Pc);
    let all: [(Do, RemoteRefusal); 5] = [
        (|pc| pc.lose_small(Shown), RemoteRefusal::NotNow),
        (
            |pc| pc.small(Shown, Ended(RemoteEnd::Fault)),
            RemoteRefusal::NotNow,
        ),
        (
            |pc| pc.small(Shown, SessionEvent::TooLarge),
            RemoteRefusal::TooLarge,
        ),
        (|pc| pc.stopped(), RemoteRefusal::No),
        (|pc| pc.wait(5000), RemoteRefusal::NotNow),
    ];
    for (act, why) in all {
        let mut pc = Pc::seen(Choice::Always);
        pc.asked(1, KITCHEN, open(false));
        pc.cells();
        pc.channel(Shown);
        pc.start(Shown);
        act(&mut pc);
        assert_eq!(pc.answers(), [(1, refused(why))]);
        assert_eq!(pc.cells(), over_now(Shown));
        assert_eq!(pc.visits(), [], "nobody has seen anything");
        assert_eq!(pc.why(KITCHEN), None);
        pc.is_free();
        pc.show_to(2, KITCHEN);
    }
}

#[test]
fn the_channel_has_two_seconds_and_one_of_before_does_not_count() {
    let mut pc = Pc::seen(Choice::Always);
    pc.asked(1, KITCHEN, open(false));
    pc.wait(1999);
    assert_eq!(pc.answers(), []);
    pc.wait(1);
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::NotNow))]);
    pc.cells();
    // Whoever asked is gone before the channel came.
    pc.asked(2, KITCHEN, open(false));
    pc.act(Act::Gone { id: 2 });
    assert_eq!(pc.answers(), [], "nobody waits for it");
    pc.asked(3, KITCHEN, open(false));
    let open = ForRemote::Open(What::See);
    let drop = ForRemote::Drop(Shown);
    assert_eq!(pc.cells(), [open.clone(), ForRemote::Close, drop, open]);
    pc.channel(Shown);
    assert_eq!(pc.cells(), [], "that was for the one before");
    pc.channel(Shown);
    assert_eq!(pc.start(Shown).secret, SECRET);
    // One that nobody has asked for changes nothing.
    pc.channel(Shown);
    assert_eq!(pc.cells(), []);
}

#[test]
fn somebody_else_reads_who_is_here_and_can_take_over() {
    let mut pc = Pc::seen(Choice::Always);
    pc.show_to(1, KITCHEN);
    pc.asked(2, ATTIC, open(false));
    let busy = |name: &str| refused(RemoteRefusal::Busy(name.into()));
    assert_eq!(pc.answers(), [(2, busy("Kitchen"))]);
    assert_eq!(
        pc.log(),
        ["remote: a manager wants See", "remote: refused: Busy"],
        "no name is in the log"
    );
    pc.asked(3, ATTIC, open(true));
    let replaced = RemoteEnd::Replaced("Attic".into());
    assert_eq!(pc.cells(), [say_end(Shown, replaced.clone())]);
    // Nobody else comes in between.
    pc.asked(4, KITCHEN, open(false));
    assert_eq!(pc.answers(), [(4, busy("Attic"))]);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    let mut cells = over_now(Shown);
    cells.push(ForRemote::Open(What::See));
    assert_eq!(pc.cells(), cells);
    assert_eq!(pc.chat(), [session("Kitchen", Some(replaced.clone()))]);
    assert_eq!(pc.why(KITCHEN), Some(replaced.clone()));
    pc.channel(Shown);
    pc.start(Shown);
    // The old connection has nothing to do with the new session.
    pc.line_over(1, RemoteEnd::Line);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(3, Answer::Yes)]);
    assert_eq!(pc.chat(), [session("Attic", None)]);
    let ends: Vec<_> = pc.visits().into_iter().map(|visit| visit.end).collect();
    assert_eq!(ends, [None, Some(replaced)]);
    assert!(pc.log().iter().all(|line| !line.contains("Attic")));
}

#[test]
fn whoever_replaces_somebody_that_waits_is_the_only_one() {
    let mut pc = Pc::seen(Choice::Always);
    pc.show_to(1, KITCHEN);
    pc.asked(2, ATTIC, open(true));
    pc.asked(3, ATTIC, open(false));
    assert_eq!(pc.answers(), [(2, refused(RemoteRefusal::NotNow))]);
    pc.asked(4, KITCHEN, open(true));
    let busy = RemoteRefusal::Busy("Kitchen".into());
    assert_eq!(pc.answers(), [(3, refused(busy.clone()))]);
    // The small cell hangs.
    pc.wait(1000);
    let cells = pc.cells();
    assert_eq!(cells.last(), Some(&ForRemote::Open(What::See)));
    assert_eq!(pc.ended(), [(1, false)]);
    // Now it has not begun yet.
    pc.asked(5, ATTIC, open(true));
    let busy = RemoteRefusal::Busy("Attic".into());
    assert_eq!(pc.answers(), [(4, refused(busy))]);
    pc.channel(Shown);
    assert_eq!(pc.cells().len(), 3);
    pc.channel(Shown);
    pc.start(Shown);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(5, Answer::Yes)]);
}

#[test]
fn a_manager_always_replaces_its_own_session() {
    let mut pc = Pc::seen(Choice::Always);
    pc.show_to(1, KITCHEN);
    pc.asked(2, KITCHEN, open(false));
    assert_eq!(pc.cells(), [say_end(Shown, RemoteEnd::Line)]);
    pc.small(Shown, Ended(RemoteEnd::Line));
    assert_eq!(pc.answers(), []);
    assert_eq!(pc.cells().last(), Some(&ForRemote::Open(What::See)));
    pc.channel(Shown);
    pc.start(Shown);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(2, Answer::Yes)]);
    let ends = [
        session("Kitchen", Some(RemoteEnd::Line)),
        session("Kitchen", None),
    ];
    assert_eq!(pc.chat(), ends);
}

#[test]
fn a_computer_that_looks_lets_nobody_in_without_instead() {
    let mut pc = Pc::seen(Choice::Always);
    pc.sees_kitchen(7);
    let elsewhere = RemoteRefusal::Elsewhere("Kitchen".into());
    for (id, from) in [(1, ATTIC), (2, KITCHEN)] {
        pc.asked(id, from, open(false));
        assert_eq!(pc.answers(), [(id, refused(elsewhere.clone()))]);
    }
    pc.asked(3, ATTIC, open(true));
    let cells = [
        say_end(Looker, RemoteEnd::Closed),
        ForRemote::Open(What::See),
    ];
    assert_eq!(pc.cells(), cells);
    pc.small(Looker, Ended(RemoteEnd::Closed));
    let closed = RemoteAway::Ended(RemoteEnd::Closed);
    assert_eq!(pc.chat(), [away(7, closed)]);
    assert_eq!(pc.cells(), over_now(Looker));
    pc.channel(Shown);
    pc.start(Shown);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(3, Answer::Yes)]);
    assert_eq!(pc.chat(), [session("Attic", None)]);
}

#[test]
fn whoever_is_here_can_look_at_a_third_one() {
    let mut pc = Pc::seen(Choice::Always);
    pc.show_to(1, ATTIC);
    pc.sees_kitchen(7);
    // The busy one comes first.
    pc.asked(2, KITCHEN, open(false));
    let busy = RemoteRefusal::Busy("Attic".into());
    assert_eq!(pc.answers(), [(2, refused(busy))]);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    assert_eq!(pc.cells(), over_now(Shown), "the other one goes on");
    pc.small(Looker, Ended(RemoteEnd::Closed));
    assert_eq!(pc.cells(), over_now(Looker));
}

#[test]
fn a_new_chat_hears_of_a_session_that_goes_on() {
    let mut pc = Pc::seen(Choice::Always);
    pc.connect_chat();
    let is_session = |event: &DevicesEvent| matches!(event, DevicesEvent::Session(_));
    assert!(!pc.chat().iter().any(is_session));
    pc.show_to(1, KITCHEN);
    pc.lose_chat();
    pc.connect_chat();
    let told: Vec<_> = pc.chat().into_iter().filter(is_session).collect();
    assert_eq!(told, [session("Kitchen", None)]);
    assert_eq!(pc.cells(), []);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    pc.connect_chat();
    let told: Vec<_> = pc.chat().into_iter().filter(is_session).collect();
    assert_eq!(told, [session("Kitchen", Some(RemoteEnd::Closed))]);
}

#[test]
fn without_a_clock_a_visit_has_no_time() {
    let mut pc = Pc::new(Choice::Never);
    pc.allow_to_see(Choice::Always);
    pc.show_to(1, KITCHEN);
    assert_eq!(pc.visits()[0].began, None);
}

#[test]
fn all_visits_come_in_short_messages() {
    let mut pc = Pc::seen(Choice::Always);
    let messages = |pc: &mut Pc| -> Vec<(usize, bool)> {
        pc.chat();
        pc.ask(DevicesRequest::ReadVisits);
        let events = pc.chat().into_iter();
        let sizes = events.map(|event| match event {
            DevicesEvent::Visits { visits, last } => (visits.len(), last),
            other => panic!("{other:?}"),
        });
        sizes.collect()
    };
    assert_eq!(messages(&mut pc), [(0, true)]);
    for id in 0..MOST_VISITS as u32 + 5 {
        pc.show_to(id, KITCHEN);
        pc.wait(1000);
        pc.small(Shown, Ended(RemoteEnd::Closed));
        pc.cells();
        if id + 1 == VISITS_PER_MESSAGE as u32 {
            assert_eq!(messages(&mut pc), [(6, true)]);
        }
    }
    let mut expected = vec![(6, false); 8];
    expected.push((2, true));
    assert_eq!(messages(&mut pc), expected);
    let began: Vec<_> = pc.visits().iter().map(|visit| visit.began).collect();
    assert!(began.is_sorted_by(|one, next| one > next), "newest first");
}

#[test]
fn a_layout_from_elsewhere_is_short() {
    let long: String = "é".repeat(400);
    let mut pc = Pc::seen(Choice::Always);
    let call = Call::Open {
        what: What::See,
        layout: long.clone(),
        secret: SECRET,
        instead: false,
    };
    pc.asked(1, KITCHEN, call);
    pc.works(1);
    let events = pc.chat();
    let [DevicesEvent::Session(session)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(session.layout, "é".repeat(MAX_LAYOUT / 2));
    pc.ask(DevicesRequest::OpenRemote {
        id: 1,
        to: ATTIC,
        what: What::See,
        layout: "a".to_owned() + &long,
        instead: true,
    });
    let calls = pc.called();
    let [(ATTIC, Call::Open { layout, .. })] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(*layout, "a".to_owned() + &"é".repeat(7));
}

#[test]
fn a_person_here_sees_another_computer() {
    let mut pc = Pc::seen(Choice::Never);
    pc.channel(Looker);
    pc.ask(DevicesRequest::OpenRemote {
        id: 7,
        to: KITCHEN,
        what: What::See,
        layout: "us".into(),
        instead: true,
    });
    assert_eq!(pc.chat(), [away(7, RemoteAway::Calls)]);
    let calls = pc.called();
    let [
        (
            KITCHEN,
            Call::Open {
                what: What::See,
                layout,
                secret,
                instead: true,
            },
        ),
    ] = &calls[..]
    else {
        panic!("{calls:?}");
    };
    assert_eq!(layout, "us");
    pc.answered(1, Ok(Answer::Asks));
    assert_eq!(pc.chat(), [away(7, RemoteAway::Asks)]);
    pc.wait(60_000);
    assert_eq!(pc.cells(), [], "the view would not wait so long");
    pc.answered(1, Ok(Answer::Yes));
    assert_eq!(pc.chat(), [away(7, RemoteAway::Open(What::See))]);
    let start = pc.start(Looker);
    assert_eq!((&start.secret, start.what), (secret, What::See));
    assert_ne!(start.seed.0, start.secret.0);
    pc.small(Looker, Works);
    pc.wait(60_000);
    // Another view does not touch it.
    pc.channel(Looker);
    assert_eq!((pc.cells(), pc.chat()), (vec![], vec![]));
    pc.ask(DevicesRequest::CloseRemote(Looker));
    assert_eq!(pc.cells(), [say_end(Looker, RemoteEnd::Closed)]);
    assert_eq!(pc.chat(), []);
    pc.small(Looker, Ended(RemoteEnd::Closed));
    let closed = RemoteAway::Ended(RemoteEnd::Closed);
    assert_eq!(pc.chat(), [away(7, closed)]);
    assert_eq!(
        (pc.cells(), pc.ended()),
        (over_now(Looker), vec![(1, true)])
    );
    let lines = ["remote: See was accepted", "remote: over: Closed"];
    assert_eq!(pc.log(), lines);
    pc.is_free();
}

#[test]
fn both_sides_get_new_random_numbers_each_time() {
    let mut pc = Pc::seen(Choice::Always);
    let mut all = std::collections::BTreeSet::new();
    for id in 0..5 {
        pc.channel(Looker);
        pc.see(id, KITCHEN);
        let call = pc.calls().count;
        pc.answered(call, Ok(Answer::Yes));
        let start = pc.start(Looker);
        assert!(all.insert(start.secret.0) && all.insert(start.seed.0));
        pc.lose_small(Looker);
        pc.cells();
        pc.asked(id, ATTIC, open(false));
        pc.cells();
        pc.channel(Shown);
        assert!(all.insert(pc.start(Shown).seed.0));
        pc.lose_small(Shown);
        pc.cells();
    }
}

#[test]
fn a_refusal_reaches_the_person_and_can_do_no_harm() {
    let long = "x".repeat(5000);
    let all = [
        (Err(RemoteRefusal::TooOld), RemoteRefusal::TooOld),
        (Err(RemoteRefusal::Unreachable), RemoteRefusal::Unreachable),
        (
            Ok(refused(RemoteRefusal::Busy("Attic".into()))),
            RemoteRefusal::Busy("Attic".into()),
        ),
        (
            Ok(refused(RemoteRefusal::Elsewhere(long.clone()))),
            RemoteRefusal::Elsewhere(long.clone()).heard(),
        ),
        (
            Ok(refused(RemoteRefusal::TooLarge)),
            RemoteRefusal::TooLarge,
        ),
        // It cannot know this one.
        (
            Ok(refused(RemoteRefusal::Unreachable)),
            RemoteRefusal::NotNow,
        ),
        (Ok(Answer::Done), RemoteRefusal::Unreachable),
        (Ok(Answer::Ended(None)), RemoteRefusal::Unreachable),
    ];
    for (answer, why) in all {
        let mut pc = Pc::seen(Choice::Never);
        pc.channel(Looker);
        pc.see(7, KITCHEN);
        pc.answered(1, answer);
        let expected = [
            away(7, RemoteAway::Calls),
            away(7, RemoteAway::Refused(why)),
        ];
        assert_eq!(pc.chat(), expected);
        assert!(pc.log().iter().all(|line| line.len() < 40));
        pc.called();
        pc.is_free();
    }
}

#[test]
fn without_a_place_or_a_view_it_ends_at_once() {
    let mut pc = Pc::seen(Choice::Never);
    for (to, is_lost) in [(KITCHEN, true), (STRANGER, false)] {
        pc.calls().is_lost = is_lost;
        pc.see(7, to);
        let unreachable = RemoteAway::Refused(RemoteRefusal::Unreachable);
        let expected = [away(7, RemoteAway::Calls), away(7, unreachable)];
        assert_eq!(pc.chat(), expected);
    }
    // The view does not come.
    pc.see(8, KITCHEN);
    pc.answered(1, Ok(Answer::Yes));
    pc.chat();
    pc.wait(1999);
    assert_eq!(pc.chat(), []);
    pc.wait(1);
    let fault = RemoteAway::Ended(RemoteEnd::Fault);
    assert_eq!(pc.chat(), [away(8, fault)]);
    assert_eq!(pc.ended(), [(1, true)]);
    // One that waited is gone.
    pc.channel(Looker);
    pc.center.session_left(Looker);
    pc.cells();
    pc.see(9, KITCHEN);
    pc.answered(2, Ok(Answer::Yes));
    assert_eq!(pc.cells(), []);
    pc.channel(Looker);
    pc.start(Looker);
}

/// Nothing in the way of the stop there has to work for it.
#[test]
fn after_a_broken_line_the_other_computer_says_why() {
    let stopped = RemoteEnd::StoppedThere;
    let long = RemoteEnd::Replaced("x".repeat(5000));
    let all = [
        (Ok(Answer::Ended(Some(stopped.clone()))), stopped),
        (Ok(Answer::Ended(Some(long.clone()))), long.heard()),
        (Ok(Answer::Ended(None)), RemoteEnd::Line),
        (Ok(Answer::Done), RemoteEnd::Line),
        (Err(RemoteRefusal::Unreachable), RemoteEnd::Line),
    ];
    for says_so in [true, false] {
        for (answer, expected) in all.clone() {
            let mut pc = Pc::seen(Choice::Never);
            let first = pc.sees_kitchen(7);
            if says_so {
                pc.small(Looker, Ended(RemoteEnd::Line));
                assert_eq!(pc.ended(), [(first, true)]);
            } else {
                pc.line_over(first, RemoteEnd::Line);
                pc.wait(1000);
            }
            assert_eq!(pc.called(), [(KITCHEN, Call::Why)]);
            assert_eq!(pc.chat(), [], "not twice");
            let call = pc.calls().count;
            pc.answered(call, answer);
            assert_eq!(pc.chat(), [away(7, RemoteAway::Ended(expected))]);
            assert_eq!(pc.cells(), over_now(Looker));
            pc.is_free();
        }
    }
}

#[test]
fn nobody_waits_long_for_the_reason() {
    let line = away(7, RemoteAway::Ended(RemoteEnd::Line));
    let mut pc = Pc::seen(Choice::Never);
    pc.sees_kitchen(7);
    pc.small(Looker, Ended(RemoteEnd::Line));
    pc.wait(1999);
    assert_eq!(pc.chat(), []);
    pc.wait(1);
    assert_eq!(pc.chat(), core::slice::from_ref(&line));
    // An answer that comes later is for nobody.
    let call = pc.calls().count;
    assert!(pc.ended().contains(&(call, true)));
    pc.called();
    pc.cells();
    pc.is_free();
    // Nobody knows where it is any more.
    pc.sees_kitchen(7);
    pc.calls().is_lost = true;
    pc.small(Looker, Ended(RemoteEnd::Line));
    assert_eq!(pc.chat(), [line]);
}

#[test]
fn what_ends_at_the_view_is_told_as_it_is() {
    let replaced = RemoteEnd::Replaced("Attic".into());
    type Do = fn(&mut Pc, u32);
    let all: [(Do, RemoteEnd); 4] = [
        (
            |pc, _| {
                let end = RemoteEnd::Replaced("Attic".into());
                pc.small(Looker, Ended(end));
            },
            replaced,
        ),
        (|pc, _| pc.lose_small(Looker), RemoteEnd::Fault),
        // The connection was gone first.
        (
            |pc, call| {
                pc.line_over(call, RemoteEnd::Line);
                pc.small(Looker, Ended(RemoteEnd::Choice));
            },
            RemoteEnd::Choice,
        ),
        (
            |pc, call| {
                pc.line_over(call, RemoteEnd::Unit);
                assert_eq!(pc.cells(), [say_end(Looker, RemoteEnd::Unit)]);
                pc.wait(1000);
                assert_eq!(pc.ended(), [(call, false)], "it hangs");
            },
            RemoteEnd::Unit,
        ),
    ];
    for (act, end) in all {
        let mut pc = Pc::seen(Choice::Never);
        let call = pc.sees_kitchen(7);
        act(&mut pc, call);
        assert_eq!(pc.chat(), [away(7, RemoteAway::Ended(end))]);
        assert_eq!((pc.called(), pc.cells()), (vec![], over_now(Looker)));
        pc.is_free();
    }
}

#[test]
fn whoever_does_not_want_to_wait_ends_the_call() {
    type Do = fn(&mut Pc);
    let all: [Do; 3] = [
        |_| {},
        |pc| pc.answered(1, Ok(Answer::Asks)),
        |pc| pc.answered(1, Ok(Answer::Yes)),
    ];
    for act in all {
        let mut pc = Pc::seen(Choice::Never);
        pc.see(7, KITCHEN);
        act(&mut pc);
        pc.chat();
        pc.ask(DevicesRequest::CloseRemote(Looker));
        let closed = RemoteAway::Ended(RemoteEnd::Closed);
        assert_eq!(pc.chat(), [away(7, closed)]);
        assert_eq!(pc.ended(), [(1, true)]);
        // It is too late now.
        pc.answered(1, Ok(Answer::Yes));
        pc.channel(Looker);
        pc.called();
        pc.cells();
        pc.is_free();
    }
}

#[test]
fn each_wish_has_exactly_one_end() {
    let mut pc = Pc::seen(Choice::Never);
    pc.sees_kitchen(1);
    pc.see(2, ATTIC);
    assert_eq!(pc.cells(), [say_end(Looker, RemoteEnd::Closed)]);
    let closed = |id| away(id, RemoteAway::Ended(RemoteEnd::Closed));
    pc.see(3, KITCHEN);
    assert_eq!(pc.chat(), [closed(2)]);
    assert_eq!(pc.called(), []);
    pc.channel(Looker);
    pc.small(Looker, Ended(RemoteEnd::Closed));
    assert_eq!(pc.chat(), [closed(1), away(3, RemoteAway::Calls)]);
    pc.cells();
    let call = pc.calls().count;
    pc.answered(call, Ok(Answer::Yes));
    pc.start(Looker);
    pc.lose_small(Looker);
    let events = pc.chat();
    let fault = RemoteAway::Ended(RemoteEnd::Fault);
    assert_eq!(
        events,
        [away(3, RemoteAway::Open(What::See)), away(3, fault)]
    );
    pc.called();
    pc.cells();
    pc.is_free();
}

#[test]
fn without_the_chat_nobody_looks_at_another_computer() {
    for connects in [false, true] {
        let mut pc = Pc::seen(Choice::Never);
        pc.sees_kitchen(7);
        if connects {
            pc.connect_chat();
        } else {
            pc.lose_chat();
            pc.wait(0);
        }
        assert_eq!(pc.cells(), [say_end(Looker, RemoteEnd::Closed)]);
        pc.small(Looker, Ended(RemoteEnd::Closed));
        let is_away = |event: &DevicesEvent| matches!(event, DevicesEvent::Away { .. });
        assert!(!pc.chat().iter().any(is_away), "it knows of no view");
        assert_eq!(pc.cells(), over_now(Looker));
    }
}

#[test]
fn no_secret_is_in_the_log() {
    let mut pc = Pc::seen(Choice::Always);
    pc.asked(1, KITCHEN, open(false));
    pc.channel(Shown);
    pc.small(Shown, Works);
    pc.see(2, ATTIC);
    pc.answered(1, Ok(Answer::Yes));
    pc.channel(Looker);
    let all = format!("{:?} {:?} {:?}", pc.cells(), pc.log(), pc.called());
    assert!(all.contains("RemoteSecret"));
    assert!(!all.contains("171, 171") && !all.contains("abab"));
}
