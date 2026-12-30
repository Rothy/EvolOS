//! Mouse and keyboard from another computer: who may use them, and what ends it.

use super::*;

const BOTH: [What; 2] = [What::See, What::Operate];

/// Each choice that a person can make.
fn choices() -> impl Iterator<Item = RemoteChoice> {
    let pairs = CHOICES
        .into_iter()
        .flat_map(|see| CHOICES.map(|operate| (see, operate)));
    pairs
        .map(|(see, operate)| RemoteChoice::new(see, operate))
        .filter(|choice| choice.of(What::See) >= choice.of(What::Operate))
}

fn wants(what: What, instead: bool) -> Call {
    Call::Open {
        what,
        layout: "german".into(),
        secret: SECRET,
        instead,
    }
}

fn told(with: &str, what: What, end: Option<RemoteEnd>) -> DevicesEvent {
    DevicesEvent::Session(RemoteSession {
        with: with.into(),
        what,
        layout: "german".into(),
        end,
    })
}

fn never() -> Answer {
    refused(RemoteRefusal::Never)
}

impl Pc {
    fn with(choice: RemoteChoice) -> Pc {
        let mut pc = Pc::seen(Choice::Never);
        pc.allow(choice);
        pc.chat.clear();
        pc
    }

    /// Managers may do everything here, also with nobody there.
    fn operated() -> Pc {
        Pc::with(RemoteChoice::new(Choice::Always, Choice::Always))
    }

    fn allow(&mut self, choice: RemoteChoice) {
        self.ask(DevicesRequest::AllowRemote(choice));
    }

    /// Everything from the start of the small cell to the yes.
    fn works_for(&mut self, id: u32, what: What) {
        assert_eq!(self.cells(), [ForRemote::Open(what)]);
        self.channel(Shown);
        assert_eq!(self.start(Shown).what, what);
        assert_eq!(self.answers(), [], "not before it works");
        self.small(Shown, Works);
        assert_eq!(self.answers(), [(id, Answer::Yes)]);
    }

    /// This manager uses the computer from now on, whatever has to be agreed to.
    fn begin(&mut self, id: u32, from: PublicKey, what: What) {
        self.asked(id, from, wants(what, false));
        if self.calls().answers == [(id, Answer::Asks)] {
            self.answers();
            let number = self.number();
            self.say(number, RemoteAnswer::Yes);
        }
        self.works_for(id, what);
        self.chat();
        self.log();
    }

    fn close_from_afar(&mut self) {
        self.ask(DevicesRequest::CloseFromAfar);
    }

    /// The unit has one manager less.
    fn remove(&mut self, key: PublicKey) {
        let seat = self.center.devices.seat_mut();
        seat.own_unit().unwrap().remove(key);
        self.wait(0);
    }

    /// The end of the session that runs, with a goodbye of the small cell.
    fn ends_as(&mut self, why: &RemoteEnd) {
        assert_eq!(self.cells(), [say_end(Shown, why.clone())]);
        self.small(Shown, Ended(why.clone()));
        assert_eq!(self.cells(), over_now(Shown));
    }

    /// And the next one that waits begins.
    fn ends_as_with_next(&mut self, why: &RemoteEnd, next: What) {
        assert_eq!(self.cells(), [say_end(Shown, why.clone())]);
        self.small(Shown, Ended(why.clone()));
        let mut cells = over_now(Shown);
        cells.push(ForRemote::Open(next));
        assert_eq!(self.cells(), cells);
    }

    fn operate(&mut self, id: u32, to: PublicKey) {
        self.ask(DevicesRequest::OpenRemote {
            id,
            to,
            what: What::Operate,
            layout: "us".into(),
            instead: false,
        });
    }
}

#[test]
fn a_manager_operates_the_computer_until_it_closes_the_view() {
    let mut pc = Pc::operated();
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    pc.works_for(1, What::Operate);
    assert_eq!(pc.chat(), [told("Kitchen", What::Operate, None)]);
    pc.wait(90_500);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    let end = Some(RemoteEnd::Closed);
    assert_eq!(pc.chat(), [told("Kitchen", What::Operate, end.clone())]);
    let visit = Visit {
        began: Some(STARTED + 1000),
        seconds: Some(90),
        who: KITCHEN,
        name: "Kitchen".into(),
        what: What::Operate,
        end,
    };
    assert_eq!(pc.visits(), [visit]);
    let lines = [
        "remote: a manager wants Operate",
        "remote: agreed to Operate",
        "remote: begins: Operate",
        "remote: over: Closed",
    ];
    assert_eq!(pc.log(), lines);
    assert_eq!(pc.cells(), over_now(Shown));
    pc.is_free();
}

/// "Always" needs nobody, "ask" needs a yes, and whoever may only see may not click.
#[test]
fn each_choice_counts_for_seeing_and_for_operating() {
    for choice in choices() {
        for what in BOTH {
            for instead in [false, true] {
                let mut pc = Pc::with(choice);
                pc.asked(1, KITCHEN, wants(what, instead));
                match choice.of(what) {
                    Choice::Never => {
                        assert_eq!(pc.answers(), [(1, never())], "{choice:?} {what:?}");
                        assert_eq!(pc.chat(), []);
                        pc.is_free();
                    }
                    Choice::Ask => {
                        assert_eq!(pc.answers(), [(1, Answer::Asks)], "{choice:?} {what:?}");
                        assert_eq!(pc.cells(), [], "nobody has agreed");
                        let number = pc.number();
                        pc.say(number, RemoteAnswer::Yes);
                        pc.works_for(1, what);
                    }
                    Choice::Always => {
                        pc.works_for(1, what);
                        assert_eq!(pc.chat(), [told("Kitchen", what, None)], "no card");
                    }
                }
                // Somebody who is no manager gets nothing, whatever was chosen.
                let mut pc = Pc::with(choice);
                pc.asked(1, STRANGER, wants(what, instead));
                assert_eq!(pc.answers(), [(1, never())]);
                assert_eq!((pc.chat(), pc.cells()), (vec![], vec![]));
            }
        }
    }
    // The stick has not said yet what a person chose.
    let mut pc = Pc::without_choice();
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    assert_eq!(pc.answers(), [(1, refused(RemoteRefusal::NotNow))]);
}

#[test]
fn the_card_says_that_somebody_wants_to_operate() {
    let ask = RemoteChoice::new(Choice::Always, Choice::Ask);
    let mut pc = Pc::with(ask);
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    let events = pc.chat();
    let [DevicesEvent::RemoteQuestion(Some(question))] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(question.wish, RemoteWish::Session(What::Operate));
    assert_eq!((&*question.from, question.seconds), ("Kitchen", Some(60)));
    pc.say(question.number, RemoteAnswer::No);
    let ends = [(1, Answer::Asks), (1, refused(RemoteRefusal::No))];
    assert_eq!(pc.answers(), ends);
    pc.chat();
    pc.is_free();
    // Nobody is there.
    pc.asked(2, KITCHEN, wants(What::Operate, false));
    let number = pc.number();
    pc.wait(60_000);
    let ends = [(2, Answer::Asks), (2, refused(RemoteRefusal::NoAnswer))];
    assert_eq!(pc.answers(), ends);
    pc.say(number, RemoteAnswer::Yes);
    pc.chat();
    pc.is_free();
    // Each time anew: one yes is none for the next time.
    pc.begin(3, KITCHEN, What::Operate);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    pc.cells();
    pc.asked(4, KITCHEN, wants(What::Operate, false));
    assert_eq!(pc.answers(), [(4, Answer::Asks)]);
}

/// The card is for what it says. A yes to seeing is none to operating.
#[test]
fn whoever_wants_more_after_a_card_gets_a_new_card() {
    let ask = RemoteChoice::new(Choice::Ask, Choice::Ask);
    let mut pc = Pc::with(ask);
    pc.asked(1, KITCHEN, wants(What::See, false));
    let first = pc.number();
    pc.asked(2, KITCHEN, wants(What::Operate, false));
    let not_now = (1, refused(RemoteRefusal::NotNow));
    assert_eq!(
        pc.answers(),
        [(1, Answer::Asks), not_now, (2, Answer::Asks)]
    );
    let events = pc.chat();
    let [_, DevicesEvent::RemoteQuestion(Some(second))] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(second.wish, RemoteWish::Session(What::Operate));
    pc.say(first, RemoteAnswer::Yes);
    assert_eq!(pc.cells(), []);
    pc.say(second.number, RemoteAnswer::Yes);
    pc.works_for(2, What::Operate);
}

#[test]
fn a_choice_that_changes_below_the_card_counts() {
    for (start, what) in choices().flat_map(|choice| BOTH.map(|what| (choice, what))) {
        if start.of(what) != Choice::Ask {
            continue;
        }
        for new in choices() {
            let mut pc = Pc::with(start);
            pc.asked(1, KITCHEN, wants(what, false));
            let number = pc.number();
            pc.answers();
            pc.allow(new);
            pc.say(number, RemoteAnswer::Yes);
            if new.of(what) == Choice::Never {
                assert_eq!(pc.answers(), [(1, never())], "{new:?} {what:?}");
                assert_eq!(pc.cells(), []);
            } else {
                pc.works_for(1, what);
            }
        }
    }
}

/// Less than at the start ends it at once. Everything else changes nothing.
#[test]
fn each_change_of_the_choice_during_a_session() {
    let mut ended = 0;
    for (start, what) in choices().flat_map(|choice| BOTH.map(|what| (choice, what))) {
        if start.of(what) == Choice::Never {
            continue;
        }
        for new in choices() {
            let case = format!("{what:?} from {start:?} to {new:?}");
            let mut pc = Pc::with(start);
            pc.begin(1, KITCHEN, what);
            pc.allow(new);
            if new.of(what) >= start.of(what) {
                pc.wait(100_000);
                assert_eq!(pc.cells(), [], "{case}");
                assert_eq!(pc.why(KITCHEN), None, "{case}");
                continue;
            }
            ended += 1;
            pc.ends_as(&RemoteEnd::Choice);
            let end = told("Kitchen", what, Some(RemoteEnd::Choice));
            assert_eq!(pc.chat().last(), Some(&end), "{case}");
            assert_eq!(pc.visits()[0].end, Some(RemoteEnd::Choice), "{case}");
            // The new choice counts for the next one.
            pc.asked(2, KITCHEN, wants(what, true));
            let expected = match new.of(what) {
                Choice::Never => never(),
                _ => Answer::Asks,
            };
            assert_eq!(pc.answers(), [(2, expected)], "{case}");
        }
    }
    assert!(ended > 10, "{ended}");
}

/// Whoever sees this screen goes on, and still cannot click.
#[test]
fn a_change_for_the_mouse_alone_does_not_touch_who_only_sees() {
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::See);
    for operate in [Choice::Ask, Choice::Never, Choice::Always] {
        pc.allow(RemoteChoice::new(Choice::Always, operate));
        assert_eq!(pc.cells(), [], "{operate:?}");
    }
    pc.wait(100_000);
    assert_eq!(pc.why(KITCHEN), None);
}

/// Somebody changes it while the small cell starts, so nobody has seen anything yet.
#[test]
fn a_choice_that_changes_before_the_first_picture_counts_too() {
    for has_channel in [false, true] {
        for (new, why) in [
            (Choice::Never, RemoteRefusal::Never),
            (Choice::Ask, RemoteRefusal::NotNow),
        ] {
            let mut pc = Pc::operated();
            pc.asked(1, KITCHEN, wants(What::Operate, false));
            pc.cells();
            if has_channel {
                pc.channel(Shown);
                pc.start(Shown);
            }
            pc.allow(RemoteChoice::new(Choice::Always, new));
            // With "ask", the next try gets a card.
            assert_eq!(pc.answers(), [(1, refused(why))], "{has_channel}");
            assert_eq!(pc.cells(), over_now(Shown));
            pc.chat();
            assert_eq!(pc.visits(), []);
        }
    }
    // Also for the one that waits until somebody else has gone.
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::See);
    pc.asked(2, ATTIC, wants(What::Operate, true));
    pc.cells();
    pc.allow(RemoteChoice::new(Choice::Always, Choice::Ask));
    assert_eq!(pc.answers(), [(2, refused(RemoteRefusal::NotNow))]);
    pc.small(Shown, Ended(RemoteEnd::Closed));
    assert_eq!(pc.cells(), over_now(Shown), "nobody follows");
}

#[test]
fn a_manager_that_was_removed_is_out_at_every_moment() {
    // Its card is open.
    let ask = RemoteChoice::new(Choice::Ask, Choice::Ask);
    let mut pc = Pc::with(ask);
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    let number = pc.number();
    pc.remove(KITCHEN);
    assert_eq!(pc.answers(), [(1, Answer::Asks), (1, never())]);
    pc.say(number, RemoteAnswer::Yes);
    assert_eq!(pc.cells(), []);
    // The small cell starts.
    let mut pc = Pc::operated();
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    pc.cells();
    pc.remove(KITCHEN);
    assert_eq!(pc.answers(), [(1, never())]);
    assert_eq!(pc.cells(), over_now(Shown));
    // It waits until somebody else has gone.
    let mut pc = Pc::operated();
    pc.begin(1, ATTIC, What::Operate);
    pc.asked(2, KITCHEN, wants(What::Operate, true));
    pc.cells();
    pc.remove(KITCHEN);
    assert_eq!(pc.answers(), [(2, never())]);
    // It operates this computer.
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::Operate);
    pc.remove(ATTIC);
    assert_eq!(pc.cells(), [], "that was somebody else");
    pc.remove(KITCHEN);
    pc.ends_as(&RemoteEnd::Unit);
    pc.chat();
    assert_eq!(pc.visits()[0].end, Some(RemoteEnd::Unit));
    pc.asked(2, KITCHEN, wants(What::Operate, true));
    assert_eq!(pc.answers(), [(2, never())]);
}

/// One at a time, whatever each of them wants.
#[test]
fn two_managers_never_use_it_at_the_same_time() {
    for (first, second) in BOTH.iter().flat_map(|one| BOTH.map(|other| (*one, other))) {
        let mut pc = Pc::operated();
        pc.begin(1, KITCHEN, first);
        pc.asked(2, ATTIC, wants(second, false));
        let busy = RemoteRefusal::Busy("Kitchen".into());
        assert_eq!(pc.answers(), [(2, refused(busy))]);
        assert_eq!((pc.cells(), pc.chat()), (vec![], vec![]), "it goes on");
        pc.asked(3, ATTIC, wants(second, true));
        let replaced = RemoteEnd::Replaced("Attic".into());
        assert_eq!(pc.cells(), [say_end(Shown, replaced.clone())]);
        assert_eq!(pc.answers(), [], "the first one goes first");
        pc.small(Shown, Ended(replaced.clone()));
        let mut cells = over_now(Shown);
        cells.push(ForRemote::Open(second));
        assert_eq!(pc.cells(), cells);
        pc.channel(Shown);
        assert_eq!(pc.start(Shown).what, second);
        pc.small(Shown, Works);
        assert_eq!(pc.answers(), [(3, Answer::Yes)]);
        let bars = [
            told("Kitchen", first, Some(replaced)),
            told("Attic", second, None),
        ];
        assert_eq!(pc.chat(), bars);
    }
}

/// Somebody has to agree first, and until then the other one goes on.
#[test]
fn with_ask_nobody_is_replaced_without_a_yes() {
    for answer in [RemoteAnswer::No, RemoteAnswer::Yes] {
        let mut pc = Pc::with(RemoteChoice::new(Choice::Ask, Choice::Ask));
        pc.begin(1, KITCHEN, What::Operate);
        pc.asked(2, ATTIC, wants(What::Operate, false));
        let busy = RemoteRefusal::Busy("Kitchen".into());
        assert_eq!(pc.answers(), [(2, refused(busy))], "and no card");
        assert_eq!(pc.chat(), []);
        pc.asked(3, ATTIC, wants(What::Operate, true));
        assert_eq!(pc.answers(), [(3, Answer::Asks)]);
        assert_eq!(pc.cells(), [], "it goes on");
        let number = pc.number();
        pc.say(number, answer);
        if answer == RemoteAnswer::Yes {
            pc.ends_as_with_next(&RemoteEnd::Replaced("Attic".into()), What::Operate);
        } else {
            assert_eq!(pc.answers(), [(3, refused(RemoteRefusal::No))]);
            assert_eq!(pc.cells(), []);
        }
    }
}

/// Without "take over": it is its own session.
#[test]
fn whoever_sees_it_can_go_on_with_mouse_and_keyboard() {
    for [first, second] in [
        [What::See, What::Operate],
        [What::Operate, What::See],
        [What::Operate, What::Operate],
    ] {
        let mut pc = Pc::operated();
        pc.begin(1, KITCHEN, first);
        pc.asked(2, KITCHEN, wants(second, false));
        pc.ends_as_with_next(&RemoteEnd::Line, second);
        pc.channel(Shown);
        assert_eq!(pc.start(Shown).what, second);
        pc.small(Shown, Works);
        assert_eq!(pc.answers(), [(2, Answer::Yes)]);
    }
    // Not if it may only see. Then it goes on as before.
    let mut pc = Pc::with(RemoteChoice::new(Choice::Always, Choice::Never));
    pc.begin(1, KITCHEN, What::See);
    pc.asked(2, KITCHEN, wants(What::Operate, true));
    assert_eq!(pc.answers(), [(2, never())]);
    assert_eq!((pc.cells(), pc.why(KITCHEN)), (vec![], None));
}

/// "Always" means always, also right after a stop.
#[test]
fn after_a_stop_whoever_operates_may_come_back_at_once() {
    let mut pc = Pc::operated();
    for id in 0..5 {
        pc.begin(id, KITCHEN, What::Operate);
        if id % 2 == 0 {
            pc.stopped();
            assert_eq!(pc.cells(), over_now(Shown));
        } else {
            pc.ask(DevicesRequest::CloseRemote(Shown));
            pc.ends_as(&RemoteEnd::StoppedThere);
        }
        let end = Some(RemoteEnd::StoppedThere);
        let events = pc.chat();
        assert_eq!(events, [told("Kitchen", What::Operate, end.clone())]);
        assert_eq!(pc.why(KITCHEN), end);
    }
}

/// The X in the bar, but the hand was far away. Nobody there stopped anything.
#[test]
fn whoever_operates_it_can_close_it_from_here() {
    for hangs in [false, true] {
        let mut pc = Pc::operated();
        pc.begin(1, KITCHEN, What::Operate);
        pc.wait(5000);
        pc.close_from_afar();
        let closed = RemoteEnd::Closed;
        assert_eq!(pc.cells(), [say_end(Shown, closed.clone())]);
        assert_eq!(pc.why(KITCHEN), Some(closed.clone()));
        // A second click changes nothing, and neither does a hand here.
        pc.close_from_afar();
        pc.ask(DevicesRequest::CloseRemote(Shown));
        assert_eq!((pc.cells(), pc.chat()), (vec![], vec![]));
        if hangs {
            pc.wait(1000);
        } else {
            pc.small(Shown, Ended(closed.clone()));
        }
        assert_eq!(pc.cells(), over_now(Shown));
        assert_eq!(pc.ended(), [(1, !hangs)]);
        let end = Some(closed);
        assert_eq!(pc.chat(), [told("Kitchen", What::Operate, end.clone())]);
        let visits = pc.visits();
        assert_eq!((&visits[0].end, visits.len()), (&end, 1));
        assert_eq!(pc.why(KITCHEN), end);
        assert_eq!(pc.log(), ["remote: over: Closed"]);
        // Nothing was lowered, so it can come back at once.
        pc.begin(2, KITCHEN, What::Operate);
    }
}

#[test]
fn closing_from_afar_does_nothing_without_a_session() {
    let mut pc = Pc::operated();
    pc.close_from_afar();
    pc.is_free();
    // A card is open.
    let mut pc = Pc::with(RemoteChoice::new(Choice::Ask, Choice::Ask));
    pc.asked(1, KITCHEN, wants(What::Operate, false));
    pc.close_from_afar();
    assert_eq!(pc.answers(), [(1, Answer::Asks)]);
    let number = pc.number();
    pc.say(number, RemoteAnswer::Yes);
    // It is agreed to, and the small cell starts.
    pc.close_from_afar();
    pc.works_for(1, What::Operate);
    // One that ended before.
    pc.small(Shown, Ended(RemoteEnd::Line));
    pc.cells();
    pc.chat();
    pc.close_from_afar();
    assert_eq!(pc.why(KITCHEN), Some(RemoteEnd::Line));
    pc.is_free();
}

/// The click of the old one is still on its way.
#[test]
fn a_late_click_on_the_x_does_not_end_the_next_session() {
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::Operate);
    pc.asked(2, ATTIC, wants(What::Operate, true));
    let replaced = RemoteEnd::Replaced("Attic".into());
    pc.close_from_afar();
    pc.ends_as_with_next(&replaced, What::Operate);
    assert_eq!(pc.why(KITCHEN), Some(replaced));
    pc.close_from_afar();
    pc.channel(Shown);
    pc.close_from_afar();
    pc.start(Shown);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(2, Answer::Yes)]);
}

/// A PC with nobody there, from which a manager looked at a third one.
#[test]
fn a_computer_that_looks_at_another_one_can_be_taken_over_with_the_mouse() {
    let mut pc = Pc::operated();
    pc.begin(1, ATTIC, What::Operate);
    pc.sees_kitchen(7);
    pc.close_from_afar();
    pc.ends_as(&RemoteEnd::Closed);
    // The view of the third one goes on.
    pc.chat();
    pc.asked(2, ATTIC, wants(What::Operate, false));
    let elsewhere = RemoteRefusal::Elsewhere("Kitchen".into());
    assert_eq!(pc.answers(), [(2, refused(elsewhere))]);
    pc.asked(3, ATTIC, wants(What::Operate, true));
    let cells = [
        say_end(Looker, RemoteEnd::Closed),
        ForRemote::Open(What::Operate),
    ];
    assert_eq!(pc.cells(), cells);
    pc.small(Looker, Ended(RemoteEnd::Closed));
    pc.cells();
    pc.channel(Shown);
    pc.start(Shown);
    pc.small(Shown, Works);
    assert_eq!(pc.answers(), [(3, Answer::Yes)]);
}

/// Both need the same choice, and one does not hinder the other.
#[test]
fn an_order_works_while_somebody_operates() {
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::Operate);
    pc.asked(2, ATTIC, Call::Order(PcOrder::Install));
    pc.asked(3, KITCHEN, Call::Order(PcOrder::Restart));
    assert_eq!(pc.answers(), [(2, Answer::Done), (3, Answer::Done)]);
    assert_eq!((pc.cells(), pc.why(KITCHEN)), (vec![], None));
}

#[test]
fn a_new_chat_hears_that_somebody_operates() {
    let mut pc = Pc::operated();
    pc.begin(1, KITCHEN, What::Operate);
    pc.lose_chat();
    // Without it, nobody could close it there, but everything else goes on.
    pc.wait(10_000);
    assert_eq!(pc.cells(), []);
    pc.connect_chat();
    let events = pc.chat();
    let session = told("Kitchen", What::Operate, None);
    assert!(events.contains(&session), "{events:?}");
}

#[test]
fn a_person_here_operates_another_computer() {
    let mut pc = Pc::seen(Choice::Never);
    pc.channel(Looker);
    pc.operate(7, KITCHEN);
    let calls = pc.called();
    let [(KITCHEN, Call::Open { what, layout, .. })] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!((*what, &**layout), (What::Operate, "us"));
    pc.answered(1, Ok(Answer::Yes));
    let states = [RemoteAway::Calls, RemoteAway::Open(What::Operate)];
    assert_eq!(pc.chat(), states.map(|state| away(7, state)));
    assert_eq!(pc.start(Looker).what, What::Operate);
    pc.small(Looker, Works);
    // The person there closed it from here, with the X in the bar of that computer.
    pc.small(Looker, Ended(RemoteEnd::Closed));
    let closed = RemoteAway::Ended(RemoteEnd::Closed);
    assert_eq!(pc.chat(), [away(7, closed)]);
    let lines = ["remote: Operate was accepted", "remote: over: Closed"];
    assert_eq!(pc.log(), lines);
    assert_eq!(pc.called(), [], "it needs no reason");
}

/// One from before mouse and keyboard says so itself. One from before direct calls says
/// nothing, and the library knows it.
#[test]
fn an_older_computer_is_too_old_and_can_still_be_seen() {
    for answer in [
        Ok(refused(RemoteRefusal::TooOld)),
        Err(RemoteRefusal::TooOld),
    ] {
        let mut pc = Pc::seen(Choice::Never);
        pc.channel(Looker);
        pc.operate(7, KITCHEN);
        pc.answered(1, answer);
        let states = [
            RemoteAway::Calls,
            RemoteAway::Refused(RemoteRefusal::TooOld),
        ];
        assert_eq!(pc.chat(), states.map(|state| away(7, state)));
        assert_eq!(pc.cells(), [], "the view still waits");
        pc.see(8, KITCHEN);
        pc.answered(2, Ok(Answer::Yes));
        assert_eq!(pc.start(Looker).what, What::See);
    }
}
