//! One switch for all outputs of a group.

use super::*;
use crate::groups::MOST_AT_ONCE;

fn lamps(states: &[Option<bool>]) -> Vec<Thing> {
    let states = (1..).zip(states);
    states
        .map(|(at, on)| output(at, "lamp", &format!("Room {at}"), *on))
        .collect()
}

fn lit(count: usize) -> (Automation, Vec<Thing>) {
    let all = lamps(&vec![Some(false); count]);
    (home(&all, None, Watched::Well), all)
}

/// The wishes that have left since the last time.
fn left(view: &mut Automation) -> Vec<(u32, ThingId, bool)> {
    let effects = view.take_effects().into_iter();
    let wishes = effects.map(|effect| match effect {
        AutomationRequest::Switch { id, thing, on } => (id, thing, on),
        other => panic!("{other:?}"),
    });
    wishes.collect()
}

fn answer(view: &mut Automation, (id, thing, on): &(u32, ThingId, bool)) {
    let name = thing.owner[0];
    view.event(AutomationEvent::Thing(output(
        name,
        &thing.name,
        &format!("Room {name}"),
        Some(*on),
    )));
    view.event(AutomationEvent::Switched { id: *id, on: *on });
}

fn harmless(things: Vec<ThingId>) -> Vec<(ThingId, bool)> {
    things.into_iter().map(|one| (one, false)).collect()
}

fn group_switches(view: &mut Automation) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    let all = view.stops.iter().map(|stop| stop.action);
    all.filter(|one| matches!(one, Action::SwitchGroup(..)))
        .collect()
}

#[test]
fn the_switch_shows_what_is_true() {
    let (on, off) = (Some(true), Some(false));
    for (states, wanted) in [
        (&[on, on][..], &[false][..]),
        (&[off, off], &[true]),
        (&[on, off], &[false, true]),
        (&[on, None], &[false, true]),
    ] {
        let mut view = home(&lamps(states), None, Watched::Well);
        let wanted: Vec<_> = wanted
            .iter()
            .map(|on| Action::SwitchGroup(7, *on))
            .collect();
        assert_eq!(group_switches(&mut view), wanted, "{states:?}");
    }
    let mut away = lamps(&[on]);
    away[0].is_reached = false;
    assert!(group_switches(&mut home(&away, None, Watched::Well)).is_empty());
    let contact = [window(1, "Bath", on)];
    assert!(group_switches(&mut home(&contact, None, Watched::Well)).is_empty());
}

#[test]
fn only_what_can_and_must_be_switched_is_asked_for() {
    let mut all = lamps(&[Some(true), Some(false), None, Some(false), Some(false)]);
    all[3].is_reached = false;
    all[4].may_switch = false;
    all.push(window(9, "Bath", Some(false)));
    let mut view = home(&all, None, Watched::Well);
    let ids = |places: &[usize]| -> Vec<ThingId> {
        places.iter().map(|&at| all[at].id.clone()).collect()
    };
    assert_eq!(view.outputs_to_switch(7, true), ids(&[1, 2]));
    assert_eq!(view.outputs_to_switch(7, false), ids(&[0, 2]));
    assert!(view.outputs_to_switch(8, true).is_empty());
    view.act(Action::SwitchGroup(7, true));
    assert_eq!(view.take_effects(), [], "the program decides");
    // What is on its way already is not asked for again.
    let second = number(&view, &all[1].id);
    assert_eq!(view.thing_of(second), Some(&all[1].id));
    view.act(Action::Switch(second, true));
    assert_eq!(view.outputs_to_switch(7, true), ids(&[2]));
    assert_eq!(view.outputs_to_switch(7, false), ids(&[0, 1, 2]));
    // A device brings all that it has, and nothing twice.
    let whole = [Member::Device([1; 16]), Member::Thing(all[0].id.clone())];
    tell(&mut view, 8, &group("Board", whole, None), Watched::Well);
    assert_eq!(view.outputs_to_switch(8, false), ids(&[0]));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(view.outputs_to_switch(7, true).is_empty());
}

/// Device management knows only one question at a time.
#[test]
fn two_that_need_a_yes_never_go_together() {
    let (mut view, all) = lit(8);
    let needs_yes = |id: &ThingId| [2, 5].contains(&id.owner[0]);
    let things = all.iter().map(|one| (one.id.clone(), needs_yes(&one.id)));
    view.switch_group(7, true, things.collect());
    let mut open: Vec<(u32, ThingId, bool)> = Vec::new();
    let mut done = BTreeSet::new();
    while view.switches_group().is_some() {
        assert_eq!(view.switches_group(), Some(7));
        open.extend(left(&mut view));
        assert!(!open.is_empty() && open.len() <= MOST_AT_ONCE, "{open:?}");
        let asking = open.iter().filter(|(_, id, _)| needs_yes(id)).count();
        assert!(asking <= 1, "{open:?}");
        // The newest one is answered first, so the one with the question takes longest.
        let next = open.pop().unwrap();
        if needs_yes(&next.1) {
            assert!(view.may_ask(&next.1, true));
            view.event(AutomationEvent::Waiting { id: next.0 });
            view.end_question(&next.1, true);
            assert!(left(&mut view).iter().all(|(_, id, _)| !needs_yes(id)));
        }
        answer(&mut view, &next);
        assert!(done.insert(next.1), "each once");
    }
    assert_eq!(done.len(), 8);
    assert!(!view.is_waiting() && says(&mut view, "All 8 are on."));
}

#[test]
fn a_question_that_fails_lets_the_next_one_go() {
    let (mut view, all) = lit(3);
    let things = all.iter().map(|one| (one.id.clone(), true)).collect();
    view.switch_group(7, true, things);
    for problem in [
        ControlProblem::Busy,
        ControlProblem::Declined,
        ControlProblem::Unreachable,
    ] {
        let sent = left(&mut view);
        assert_eq!(sent.len(), 1, "{sent:?}");
        let id = sent[0].0;
        view.event(AutomationEvent::Failed { id, problem });
    }
    assert!(left(&mut view).is_empty(), "nothing is tried again");
    assert_eq!(view.switches_group(), None);
    assert!(says(&mut view, "It did not work for 3 of them:"));
}

/// The time for the question begins when the wish leaves.
#[test]
fn a_wish_that_waited_may_still_be_asked_about() {
    let (mut view, all) = lit(2);
    let things = all.iter().map(|one| (one.id.clone(), true)).collect();
    view.switch_group(7, true, things);
    let first = left(&mut view).remove(0);
    assert!(!view.may_ask(&all[1].id, true), "it has not left yet");
    assert!(view.may_ask(&first.1, true));
    view.tick(NOW + Duration::from_secs(60));
    view.end_question(&first.1, true);
    answer(&mut view, &first);
    let second = left(&mut view).remove(0);
    view.tick(NOW + Duration::from_secs(89));
    assert!(!view.may_ask(&second.1, false) && view.may_ask(&second.1, true));
    assert!(!view.may_ask(&second.1, true), "one question for each");
}

#[test]
fn a_single_switch_counts_more_than_the_group() {
    let (mut view, all) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let mut open = left(&mut view);
    assert_eq!(open.len(), 4);
    let waiting = all.iter().rfind(|one| {
        let mut sent = open.iter();
        !sent.any(|(_, id, _)| *id == one.id)
    });
    let waiting = waiting.unwrap().id.clone();
    assert!(says(&mut view, "Waits for its turn"));
    let number = number(&view, &waiting);
    view.act(Action::Switch(number, false));
    let single = left(&mut view);
    assert_eq!(single.len(), 1, "it does not wait");
    assert_eq!((&single[0].1, single[0].2), (&waiting, false));
    while let Some(next) = open.pop() {
        answer(&mut view, &next);
        open.extend(left(&mut view));
        assert!(open.iter().all(|(_, id, _)| *id != waiting), "only once");
    }
    assert_eq!(view.switches_group(), None);
    assert!(view.is_waiting(), "the single one");
}

#[test]
fn a_group_can_be_stopped() {
    let (mut view, _) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let open = left(&mut view);
    view.stop_group();
    assert_eq!(view.switches_group(), Some(7), "four are on their way");
    for one in &open {
        answer(&mut view, one);
    }
    assert!(left(&mut view).is_empty());
    assert_eq!(view.switches_group(), None);
    assert!(says(&mut view, "4 of 6 are on."));
    view.stop_group();
}

/// Who changes their mind does not wait for the first wish to end everywhere.
#[test]
fn the_other_way_round_replaces_what_waits() {
    let (mut view, _) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let first = left(&mut view);
    let back = view.outputs_to_switch(7, false);
    assert_eq!(back.len(), 4, "the others are off, and stay off");
    view.switch_group(7, false, harmless(back));
    assert!(left(&mut view).is_empty(), "one wish after the other");
    let mut open = first;
    while !open.is_empty() {
        let next = open.remove(0);
        answer(&mut view, &next);
        open.extend(left(&mut view));
        assert!(open.len() <= MOST_AT_ONCE);
    }
    assert_eq!(view.switches_group(), None);
    assert!(says(&mut view, "All 6 are off."));
}

#[test]
fn what_cannot_be_switched_any_more_is_skipped() {
    let (mut view, all) = lit(7);
    let mut things = harmless(view.outputs_to_switch(7, true));
    things.push((id("nobody knows this"), false));
    things.push(things[0].clone());
    view.event(AutomationEvent::Gone(all[0].id.clone()));
    view.switch_group(7, true, things);
    let open = left(&mut view);
    let ids: Vec<u8> = open.iter().map(|(_, id, _)| id.owner[0]).collect();
    assert_eq!(ids, [2, 3, 4, 5]);
    let away = Thing {
        is_reached: false,
        ..all[5].clone()
    };
    view.event(AutomationEvent::Thing(away));
    view.event(AutomationEvent::Gone(all[6].id.clone()));
    for one in &open {
        answer(&mut view, one);
    }
    assert!(left(&mut view).is_empty() && view.switches_group().is_none());
    assert!(!says(&mut view, "It did not work"));
}

#[test]
fn a_lost_cell_ends_it_and_says_so() {
    let (mut view, all) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    left(&mut view);
    view.lost();
    assert_eq!(view.switches_group(), None);
    assert!(!view.is_waiting());
    assert!(says(
        &mut view,
        "before it could switch these: lamp of Board 5, lamp of Board 6."
    ));
    assert!(says(
        &mut view,
        "Nobody knows whether this was switched: lamp of Board 1"
    ));
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for one in all {
        view.event(AutomationEvent::Thing(one));
    }
    assert!(left(&mut view).is_empty(), "nothing is repeated");
}

#[test]
fn a_failure_is_one_sentence_at_the_group() {
    let (mut view, all) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let mut open = left(&mut view);
    while let Some((id, ..)) = open.pop() {
        let problem = ControlProblem::Unreachable;
        view.event(AutomationEvent::Failed { id, problem });
        open.extend(left(&mut view));
    }
    let text = "6 were not reached, so they were not switched: Room 1, Room 2, Room 3 and 3 more.";
    let whole = texts(&mut view, (1366, 6000)).join(" ");
    assert_eq!(whole.matches(text).count(), 1);
    assert_eq!(whole.matches("The device was not reached").count(), 6);
    // It ends with its reason.
    for one in &all {
        let on = Thing {
            reported: Some(true),
            ..one.clone()
        };
        view.event(AutomationEvent::Thing(on));
    }
    assert!(!says(&mut view, "not reached"));
}

#[test]
fn nothing_is_switched_long_after_somebody_wanted_it() {
    let (mut view, _) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let first = left(&mut view);
    view.tick(NOW + Duration::from_secs(80));
    answer(&mut view, &first[0]);
    assert_eq!(left(&mut view).len(), 1);
    // The others never answer, and then it is too late.
    let mut sent = 5;
    for minute in 2..30 {
        view.tick(NOW + Duration::from_secs(minute * 60));
        sent += left(&mut view).len();
        if minute >= 5 {
            assert!(left(&mut view).is_empty());
        }
    }
    assert_eq!((sent, view.switches_group()), (6, None));
    assert!(!view.is_waiting());
    assert!(says(&mut view, "did not answer") || says(&mut view, "It did not work for"));
}

#[test]
fn the_keyboard_goes_the_way_back_once_all_have_turned() {
    let (mut view, _) = lit(2);
    view.view(&mut Fonts::new(), SIZE);
    let on = Action::SwitchGroup(7, true);
    while view.focus != Some(on) {
        press(&mut view, keys::TAB);
    }
    assert_eq!(press(&mut view, keys::ENTER), Some(on));
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    for one in left(&mut view) {
        answer(&mut view, &one);
        view.view(&mut Fonts::new(), SIZE);
    }
    let off = Action::SwitchGroup(7, false);
    assert_eq!(view.focus, Some(off));
    assert_eq!(press(&mut view, keys::ENTER), Some(off));
}
