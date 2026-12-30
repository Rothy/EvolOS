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
    while view.is_switching(7) {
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
    assert!(!view.is_switching(7));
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
    assert!(!view.is_switching(7));
    assert!(view.is_waiting(), "the single one");
}

#[test]
fn a_group_can_be_stopped() {
    let (mut view, _) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    let open = left(&mut view);
    view.stop_group(7);
    assert!(view.is_switching(7), "four are on their way");
    for one in &open {
        answer(&mut view, one);
    }
    assert!(left(&mut view).is_empty());
    assert!(!view.is_switching(7));
    assert!(says(&mut view, "4 of 6 are on."));
    view.stop_group(7);
    assert!(says(&mut view, "2 were not switched: Room 5, Room 6."));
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
    assert!(!view.is_switching(7));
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
    assert!(left(&mut view).is_empty() && !view.is_switching(7));
    assert!(!says(&mut view, "It did not work"));
    assert!(says(&mut view, "1 was not switched: Room 6."));
}

#[test]
fn a_lost_cell_ends_it_and_says_so() {
    let (mut view, all) = lit(6);
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    left(&mut view);
    view.lost();
    assert!(!view.is_switching(7));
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
    assert_eq!((sent, view.is_switching(7)), (6, false));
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

/// Lamps in the groups 7 and 8, four in each.
fn two_groups() -> (Automation, Vec<Thing>) {
    let all = lamps(&[Some(false); 8]);
    let mut view = home(&all, None, Watched::Well);
    for (number, name, own) in [(7, "First", &all[..4]), (8, "Second", &all[4..])] {
        tell(
            &mut view,
            number,
            &group(name, members(own), None),
            Watched::Well,
        );
    }
    (view, all)
}

fn owners(open: &[(u32, ThingId, bool)]) -> Vec<u8> {
    open.iter().map(|(_, id, _)| id.owner[0]).collect()
}

fn with_yes(things: Vec<ThingId>) -> Vec<(ThingId, bool)> {
    things.into_iter().map(|one| (one, true)).collect()
}

#[test]
fn a_second_group_waits_for_its_turn_and_drops_nothing() {
    let (mut view, _) = two_groups();
    for group in [7, 8] {
        view.switch_group(group, true, with_yes(view.outputs_to_switch(group, true)));
    }
    let mut done = Vec::new();
    while view.is_switching(7) || view.is_switching(8) {
        let open = left(&mut view);
        assert_eq!(open.len(), 1, "one question at a time, in all groups");
        assert_eq!(view.is_switching(7), done.len() < 4);
        assert!(view.is_switching(8));
        answer(&mut view, &open[0]);
        done.extend(owners(&open));
    }
    assert_eq!(done, [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(!says(&mut view, "not switched"));
}

#[test]
fn four_wishes_are_the_most_of_all_groups_together() {
    let (mut view, _) = two_groups();
    // The question of the first group does not hold up what needs none.
    view.switch_group(7, true, with_yes(view.outputs_to_switch(7, true)));
    view.switch_group(8, true, harmless(view.outputs_to_switch(8, true)));
    let mut open = left(&mut view);
    assert_eq!(owners(&open), [1, 5, 6, 7]);
    answer(&mut view, &open.remove(3));
    open.extend(left(&mut view));
    assert_eq!(owners(&open), [1, 5, 6, 8]);
}

#[test]
fn a_no_for_one_group_is_none_for_another() {
    let (mut view, _) = two_groups();
    for group in [7, 8] {
        view.switch_group(group, true, with_yes(view.outputs_to_switch(group, true)));
    }
    let first = left(&mut view).remove(0);
    assert!(view.may_ask(&first.1, true));
    view.end_question(&first.1, false);
    view.stop_group(7);
    let problem = ControlProblem::Declined;
    view.event(AutomationEvent::Failed {
        id: first.0,
        problem,
    });
    assert!(!view.is_switching(7) && view.is_switching(8));
    let text = "Nobody agreed to switch these, so nothing happened to them: Room 1. 3 were not \
                switched: Room 2, Room 3, Room 4.";
    assert!(says(&mut view, text));
    for owner in 5..9 {
        let open = left(&mut view);
        assert_eq!(owners(&open), [owner]);
        answer(&mut view, &open[0]);
    }
    assert!(says(&mut view, "All 4 are on.") && says(&mut view, text));
}

/// Without `stop_group`, a no is about one thing only.
#[test]
fn a_no_to_something_else_ends_nothing() {
    let (mut view, all) = two_groups();
    view.switch_group(7, true, with_yes(view.outputs_to_switch(7, true)));
    let first = left(&mut view).remove(0);
    let single = number(&view, &all[7].id);
    view.act(Action::Switch(single, true));
    let single = left(&mut view).remove(0);
    assert!(view.may_ask(&single.1, true));
    view.end_question(&single.1, false);
    let problem = ControlProblem::Declined;
    view.event(AutomationEvent::Failed {
        id: single.0,
        problem,
    });
    let mut next = first;
    for owner in 1..5 {
        assert_eq!(next.1.owner[0], owner);
        answer(&mut view, &next);
        if owner < 4 {
            next = left(&mut view).remove(0);
        }
    }
    assert!(!view.is_switching(7));
}

/// Whoever removes a group does not take back what somebody else wanted.
#[test]
fn a_run_goes_on_although_its_group_is_gone() {
    let (mut view, _) = two_groups();
    view.switch_group(7, true, with_yes(view.outputs_to_switch(7, true)));
    view.event(AutomationEvent::GroupGone(7));
    for owner in 1..5 {
        let open = left(&mut view);
        assert_eq!(owners(&open), [owner]);
        answer(&mut view, &open[0]);
    }
    assert!(left(&mut view).is_empty() && !view.is_switching(7));
}

#[test]
fn a_thing_in_two_groups_does_what_was_wanted_last() {
    let all = lamps(&[Some(false), Some(true), Some(false)]);
    let mut view = home(&all, None, Watched::Well);
    tell(
        &mut view,
        7,
        &group("First", members(&all), None),
        Watched::Well,
    );
    tell(
        &mut view,
        8,
        &group("Second", members(&all[1..]), None),
        Watched::Well,
    );
    view.switch_group(7, true, with_yes(members_to_ids(&all)));
    let first = left(&mut view).remove(0);
    view.switch_group(8, false, with_yes(members_to_ids(&all[1..])));
    answer(&mut view, &first);
    assert!(!view.is_switching(7), "the second group has all others");
    for owner in [2, 3] {
        let open = left(&mut view);
        assert_eq!((owners(&open), open[0].2), (vec![owner], false));
        answer(&mut view, &open[0]);
    }
    assert!(left(&mut view).is_empty() && !says(&mut view, "not switched"));
}

fn members_to_ids(things: &[Thing]) -> Vec<ThingId> {
    things.iter().map(|one| one.id.clone()).collect()
}

#[test]
fn what_was_dropped_is_named_until_it_is_so_or_wanted_again() {
    let (mut view, all) = two_groups();
    let drop_three = |view: &mut Automation| {
        view.switch_group(7, true, with_yes(view.outputs_to_switch(7, true)));
        view.stop_group(7);
    };
    drop_three(&mut view);
    let first = left(&mut view).remove(0);
    answer(&mut view, &first);
    assert!(says(
        &mut view,
        "3 were not switched: Room 2, Room 3, Room 4."
    ));
    // Somebody switches one of them at the device, and off again.
    for on in [true, false] {
        let one = output(2, "lamp", "Room 2", Some(on));
        view.event(AutomationEvent::Thing(one));
        assert!(says(&mut view, "2 were not switched: Room 3, Room 4."));
    }
    // And one of them alone here.
    let third = number(&view, &all[2].id);
    view.act(Action::Switch(third, true));
    assert!(says(&mut view, "1 was not switched: Room 4."));
    view.switch_group(8, true, harmless(view.outputs_to_switch(8, true)));
    assert!(
        says(&mut view, "1 was not switched: Room 4."),
        "another group"
    );
    view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
    assert!(!says(&mut view, "not switched:"));
}

/// A person clicks where the switch was a moment ago.
#[test]
fn nothing_moves_the_switches_below_a_group() {
    for size in [(1366, 768), (700, 768), (400, 1000)] {
        let (mut view, all) = two_groups();
        let place = |view: &mut Automation| {
            view.view(&mut Fonts::new(), size);
            let mut stops = view.stops.iter();
            let is_it = |action| matches!(action, Action::Group(GroupStep::Change(8)));
            stops.find(|stop| is_it(stop.action)).unwrap().area
        };
        let before = place(&mut view);
        view.switch_group(7, true, harmless(view.outputs_to_switch(7, true)));
        assert_eq!(place(&mut view), before, "{size:?}, while it is switched");
        for one in left(&mut view) {
            answer(&mut view, &one);
            assert_eq!(place(&mut view), before);
        }
        for one in &all[..4] {
            view.event(AutomationEvent::Thing(Thing {
                is_reached: false,
                ..one.clone()
            }));
            assert_eq!(place(&mut view), before, "{size:?}, not reached");
        }
        view.event(AutomationEvent::Thing(Thing {
            reported: None,
            ..all[0].clone()
        }));
        assert_eq!(place(&mut view), before, "{size:?}, not known");
    }
    // What EvolOS promises is longer than one line.
    let all = [window(1, "Bath", Some(true)), window(2, "Hall", Some(true))];
    let mut view = home(&all, Some(Tells::AfterAWhile), Watched::Well);
    let lamp = lamps(&[Some(true)]);
    view.event(AutomationEvent::Thing(lamp[0].clone()));
    tell(
        &mut view,
        8,
        &group("Z", members(&lamp), None),
        Watched::Well,
    );
    let place = |view: &mut Automation| {
        view.view(&mut Fonts::new(), (400, 1000));
        let mut stops = view.stops.iter();
        let wanted = Action::SwitchGroup(8, false);
        stops.find(|stop| stop.action == wanted).unwrap().area
    };
    let before = place(&mut view);
    view.event(AutomationEvent::Thing(Thing {
        is_reached: false,
        ..all[0].clone()
    }));
    assert_eq!(place(&mut view), before);
}
