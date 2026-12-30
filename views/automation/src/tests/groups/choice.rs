//! Selecting what belongs to a group.

use super::*;
use crate::net::Step;

/// Two boards in the kitchen, and one with a window in the bath.
fn things() -> Vec<Thing> {
    vec![
        window(1, "Kitchen", Some(true)),
        output(1, "lamp", "Kitchen", Some(true)),
        window(2, "Kitchen", Some(true)),
        window(3, "Bath", Some(true)),
    ]
}

fn choosing() -> Automation {
    let mut view = with(things());
    view.tick(NOW);
    view.event(AutomationEvent::Sensor(Sensor {
        from: "Board 1".into(),
        room: Some("Kitchen".into()),
        ..sensor(1, "temperature", 21_000)
    }));
    step(&mut view, GroupStep::New);
    view
}

/// Closes the view, and opens the page with the groups later.
fn close(view: &mut Automation) {
    view.act(Action::Close);
    view.act(Action::Net(Step::Things));
}

fn pick(view: &mut Automation, id: &ThingId) {
    let number = number(view, id);
    step(view, GroupStep::Pick(Pick::Thing(number)));
}

fn name(view: &mut Automation) -> String {
    view.view(&mut Fonts::new(), SIZE);
    view.groups.choice.as_ref().unwrap().group().name
}

fn picks(view: &mut Automation) -> Vec<Pick> {
    let picks = steps(view).into_iter().filter_map(|step| match step {
        GroupStep::Pick(pick) => Some(pick),
        _ => None,
    });
    picks.collect()
}

#[test]
fn a_new_group_needs_no_typing() {
    let mut view = choosing();
    assert!(says(&mut view, "Select what belongs to the group."));
    assert!(!steps(&mut view).contains(&GroupStep::Save));
    step(&mut view, GroupStep::Save);
    assert_eq!(view.take_effects(), [], "there is nothing in it");

    let ids: Vec<ThingId> = things().into_iter().map(|one| one.id).collect();
    pick(&mut view, &ids[0]);
    assert_eq!(name(&mut view), "Windows, Kitchen");
    pick(&mut view, &ids[2]);
    assert!(says(
        &mut view,
        "2 selected: window of Board 1, window of Board 2"
    ));
    pick(&mut view, &ids[3]);
    assert!(says(
        &mut view,
        "3 selected: window of Board 1, window of Board 2, window (Bath)"
    ));
    assert_eq!(name(&mut view), "Windows", "no common room any more");
    pick(&mut view, &ids[3]);
    step(&mut view, GroupStep::Save);
    let (id, number, group) = sent(&mut view);
    assert_eq!(number, None);
    assert_eq!(group.name, "Windows, Kitchen");
    assert_eq!(group.members, members([&things()[0], &things()[2]]));
    assert_eq!((group.tells, group.turned.len()), (None, 0));
    assert!(says(&mut view, "Saving") && picks(&mut view).is_empty());
    // Nothing changes below what is being saved.
    pick(&mut view, &ids[3]);
    step(&mut view, GroupStep::Cancel);
    assert_eq!(view.groups.choice.as_ref().unwrap().picked.len(), 2);

    tell(&mut view, 1, &group, Watched::Well);
    assert!(view.is_choosing(), "the answer comes next");
    view.event(AutomationEvent::Chosen { id });
    assert!(!view.is_choosing() && !view.is_waiting());
    assert!(says(&mut view, "All 2 are closed."));
    assert!(says(&mut view, "When should EvolOS tell you?"));
}

#[test]
fn the_name_follows_what_is_selected() {
    let mut lamp = output(1, "lamp", "Hall", Some(true));
    lamp.about = "beside the window".into();
    let mut in1 = window(2, "Hall", Some(true));
    (in1.id.name, in1.about) = ("in1".into(), "Haustür".into());
    let mut in2 = window(3, "hall", Some(true));
    (in2.id.name, in2.about) = ("in2".into(), "indoor pool".into());
    let mut fan = output(4, "fan", "Hall", Some(true));
    fan.room = None;
    let window = window(5, "Hall", Some(true));
    for (selected, wanted) in [
        (vec![&lamp], "Lights, Hall"),
        (vec![&lamp, &fan], "Outputs"),
        (vec![&in1], "Doors, Hall"),
        (vec![&in1, &window], "Windows and doors, Hall"),
        (vec![&in2], "Group, hall"),
        (vec![&lamp, &window], "Group, Hall"),
    ] {
        let mut view = with([&lamp, &in1, &in2, &fan, &window].map(Thing::clone));
        step(&mut view, GroupStep::New);
        for one in &selected {
            pick(&mut view, &one.id);
        }
        assert_eq!(name(&mut view), wanted);
    }
}

#[test]
fn a_name_is_free_and_not_too_long() {
    let room = "Ü".repeat(60);
    let one = window(1, &room, Some(true));
    let mut view = with([one.clone(), window(2, "Bath", Some(true))]);
    for (number, name) in [(1, "windows, bath"), (2, "Windows, Bath 2")] {
        tell(&mut view, number, &group(name, [], None), Watched::Well);
    }
    step(&mut view, GroupStep::New);
    pick(&mut view, &one.id);
    let long = name(&mut view);
    assert!(
        long.len() <= 64 && long.starts_with("Windows, ÜÜÜ"),
        "{long}"
    );
    pick(&mut view, &one.id);
    pick(&mut view, &from(2, "window"));
    assert_eq!(name(&mut view), "Windows, Bath 3");
}

#[test]
fn a_written_name_stays() {
    let mut view = choosing();
    let ids: Vec<ThingId> = things().into_iter().map(|one| one.id).collect();
    pick(&mut view, &ids[0]);
    view.view(&mut Fonts::new(), SIZE);
    step(&mut view, GroupStep::Name);
    write(&mut view, "!");
    pick(&mut view, &ids[3]);
    assert_eq!(name(&mut view), "Windows, Kitchen!");
    write(&mut view, &"ä".repeat(100));
    let long = name(&mut view);
    assert!(long.len() <= 64 && long.starts_with("Windows, Kitchen!ä"));
    // Without a name, the suggestion counts again.
    for _ in 0..70 {
        press(&mut view, keys::BACKSPACE);
    }
    assert_eq!(name(&mut view), "Windows");
    assert!(says(&mut view, "Windows"), "as a hint in the field");
}

#[test]
fn a_whole_device_brings_all_that_it_has() {
    let mut view = choosing();
    let all = picks(&mut view);
    let board = Pick::Device([1; 16]);
    let count = all
        .iter()
        .filter(|one| matches!(one, Pick::Device(_)))
        .count();
    assert_eq!((count, all.len()), (3, 8), "each device once: {all:?}");
    step(&mut view, GroupStep::Pick(board));
    assert_eq!(name(&mut view), "Board 1");
    assert!(says(&mut view, "1 selected: All of Board 1"));
    let choice = view.groups.choice.as_ref().unwrap();
    assert!(choice.is_picked(&from(1, "lamp")) && !choice.is_picked(&from(2, "window")));

    // Without the lamp, the others stay.
    pick(&mut view, &from(1, "lamp"));
    step(&mut view, GroupStep::Save);
    let (_, _, group) = sent(&mut view);
    let left = ["5F:temperature", "window"].map(|name| Member::Thing(from(1, name)));
    assert_eq!(group.members, left);

    let mut view = choosing();
    pick(&mut view, &from(1, "lamp"));
    step(&mut view, GroupStep::Pick(board));
    step(&mut view, GroupStep::Save);
    assert_eq!(sent(&mut view).2.members, [Member::Device([1; 16])]);
}

#[test]
fn the_search_does_not_lose_the_selection() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    write(&mut view, "lamp");
    let lamp = number(&view, &from(1, "lamp"));
    assert_eq!(picks(&mut view), [Pick::Thing(lamp)]);
    assert_eq!(press(&mut view, keys::ENTER), None, "to what it found");
    let action = press(&mut view, keys::SPACE);
    assert_eq!(
        action,
        Some(Action::Group(GroupStep::Pick(Pick::Thing(lamp))))
    );
    assert_eq!(view.focus, action, "the keyboard stays there");
    assert!(says(&mut view, "2 selected"));
    write(&mut view, "xyz");
    assert!(says(&mut view, "Nothing fits"));
    step(&mut view, GroupStep::Save);
    assert_eq!(sent(&mut view).2.members.len(), 2);
}

#[test]
fn everything_can_be_done_with_the_keyboard() {
    let mut view = with(things());
    view.view(&mut Fonts::new(), SIZE);
    let reach = |view: &mut Automation, wanted: Action| {
        for _ in 0..60 {
            if view.focus == Some(wanted) {
                return;
            }
            press(view, keys::TAB);
        }
        panic!("{wanted:?} is not reached");
    };
    reach(&mut view, Action::Group(GroupStep::New));
    press(&mut view, keys::ENTER);
    assert_eq!(view.focus, Some(Action::Search));
    let window = number(&view, &from(3, "window"));
    reach(
        &mut view,
        Action::Group(GroupStep::Pick(Pick::Thing(window))),
    );
    press(&mut view, keys::SPACE);
    reach(&mut view, Action::Group(GroupStep::Name));
    press(&mut view, keys::ENTER);
    assert_eq!(view.focus, Some(Action::Group(GroupStep::Save)));
    press(&mut view, keys::ENTER);
    let (id, ..) = sent(&mut view);
    view.view(&mut Fonts::new(), SIZE);
    view.event(AutomationEvent::NotChosen { id });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(
        view.focus,
        Some(Action::Group(GroupStep::Save)),
        "once more"
    );
    press(&mut view, keys::ENTER);
    let (id, _, group) = sent(&mut view);
    tell(&mut view, 5, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.focus, Some(Action::Group(GroupStep::Change(5))));

    press(&mut view, keys::ENTER);
    assert!(view.is_choosing());
    // Escape leaves only the choice.
    press(&mut view, keys::ESCAPE);
    assert!(!view.is_choosing());
    let back = Some(Action::Net(Step::ToNet));
    assert_eq!(press(&mut view, keys::ESCAPE), back);
    view.act(Action::Net(Step::Things));

    // Somebody else removes it.
    step(&mut view, GroupStep::Change(5));
    view.view(&mut Fonts::new(), SIZE);
    press(&mut view, keys::TAB);
    view.event(AutomationEvent::GroupGone(5));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.focus, Some(Action::Group(GroupStep::New)));
}

#[test]
fn a_group_can_be_changed_and_removed() {
    let all = things();
    let mut view = with(all.clone());
    let mut old = group("Mine", members(&all[..1]), Some(Tells::AtOnce));
    old.turned = vec![all[0].id.clone()];
    tell(&mut view, 4, &old, Watched::Well);
    step(&mut view, GroupStep::Change(4));
    step(&mut view, GroupStep::Save);
    assert_eq!(view.take_effects(), [], "nothing is different");
    assert!(!view.is_choosing());

    step(&mut view, GroupStep::Change(4));
    pick(&mut view, &all[3].id);
    step(&mut view, GroupStep::When(Tells::AfterAWhile));
    step(&mut view, GroupStep::Save);
    let (id, number, new) = sent(&mut view);
    let wanted = Group {
        turned: old.turned.clone(),
        ..group(
            "Mine",
            members([&all[0], &all[3]]),
            Some(Tells::AfterAWhile),
        )
    };
    assert_eq!((number, &new), (Some(4), &wanted));
    tell(&mut view, 4, &new, Watched::Well);
    view.event(AutomationEvent::Chosen { id });

    step(&mut view, GroupStep::Change(4));
    step(&mut view, GroupStep::Remove);
    assert_eq!(view.take_effects(), [], "only after the question");
    step(&mut view, GroupStep::AskToRemove(true));
    assert!(says(&mut view, "Remove \"Mine\"?") && picks(&mut view).is_empty());
    step(&mut view, GroupStep::AskToRemove(false));
    assert!(!says(&mut view, "Remove \"Mine\"?"));
    for is_saved in [false, true] {
        step(&mut view, GroupStep::AskToRemove(true));
        step(&mut view, GroupStep::Remove);
        let effects = view.take_effects();
        let [AutomationRequest::RemoveGroup { id, number: 4 }] = effects[..] else {
            panic!("{effects:?}");
        };
        if is_saved {
            view.event(AutomationEvent::GroupGone(4));
            view.event(AutomationEvent::Chosen { id });
        } else {
            view.event(AutomationEvent::NotChosen { id });
            assert!(says(&mut view, "EvolOS could not remove the group"));
        }
    }
    assert!(!view.is_choosing() && !view.is_waiting() && view.groups.all().next().is_none());
    assert!(!says(&mut view, "Somebody else"));
}

#[test]
fn a_group_without_contacts_forgets_the_answer() {
    let all = things();
    let mut view = with(all.clone());
    let old = group("Mine", members(&all[..1]), Some(Tells::AtOnce));
    tell(&mut view, 4, &old, Watched::Well);
    step(&mut view, GroupStep::Change(4));
    pick(&mut view, &all[0].id);
    pick(&mut view, &all[1].id);
    assert!(!says(&mut view, "When should EvolOS tell you?"));
    step(&mut view, GroupStep::Save);
    assert_eq!(sent(&mut view).2.tells, None);
}

#[test]
fn what_disappears_while_it_is_selected_is_not_saved() {
    let all = things();
    let mut view = choosing();
    pick(&mut view, &all[0].id);
    pick(&mut view, &all[3].id);
    view.event(AutomationEvent::Gone(all[3].id.clone()));
    assert!(says(&mut view, "1 selected: window (Kitchen)"));
    view.event(AutomationEvent::Gone(all[0].id.clone()));
    step(&mut view, GroupStep::Save);
    assert_eq!(view.take_effects(), []);
    assert!(says(&mut view, "Select what belongs to the group."));
    // It was only for a moment.
    view.event(AutomationEvent::Thing(all[0].clone()));
    step(&mut view, GroupStep::Save);
    assert_eq!(sent(&mut view).2.members, members(&all[..1]));
}

#[test]
fn a_member_that_is_gone_stays_until_a_person_takes_it_out() {
    let all = things();
    let mut view = with(all.clone());
    let gone = [
        Member::Thing(from(8, "old window")),
        Member::Device([9; 16]),
    ];
    let whole = members(&all[..1]).into_iter().chain(gone.clone());
    let old = group("Mine", whole, Some(Tells::AtOnce));
    tell(&mut view, 4, &old, Watched::Gone);
    step(&mut view, GroupStep::Change(4));
    for text in [
        "Not there any more",
        "old window",
        "A device that is not there",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    pick(&mut view, &all[1].id);
    step(&mut view, GroupStep::Pick(Pick::Missing(1)));
    step(&mut view, GroupStep::Pick(Pick::Missing(99)));
    step(&mut view, GroupStep::Save);
    let wanted = members(&all[..2]).into_iter().chain([gone[1].clone()]);
    assert_eq!(sent(&mut view).2.members, group("", wanted, None).members);
}

#[test]
fn a_group_that_is_changed_elsewhere_is_never_written_over() {
    let all = things();
    let mut view = with(all.clone());
    let old = group("Mine", members(&all[..1]), None);
    tell(&mut view, 4, &old, Watched::Well);
    step(&mut view, GroupStep::Change(4));
    pick(&mut view, &all[1].id);
    // An answer to the question fits to what is selected here.
    let answered = Group {
        tells: Some(Tells::Never),
        ..old.clone()
    };
    tell(&mut view, 4, &answered, Watched::Well);
    assert!(says(&mut view, "2 selected") && !says(&mut view, "Somebody else"));
    let other = Group {
        members: members(&all[2..]),
        ..answered.clone()
    };
    tell(&mut view, 4, &other, Watched::Well);
    assert!(says(
        &mut view,
        "Somebody else has just changed this group."
    ));
    pick(&mut view, &all[1].id);
    step(&mut view, GroupStep::Save);
    let (id, _, new) = sent(&mut view);
    assert_eq!(new.tells, Some(Tells::Never));
    assert_eq!(new.members.len(), 3);
    view.event(AutomationEvent::NotChosen { id });
    view.event(AutomationEvent::GroupGone(4));
    assert!(!view.is_choosing());
    assert!(says(&mut view, "Somebody else has just removed the group"));
    step(&mut view, GroupStep::New);
    step(&mut view, GroupStep::Cancel);
    assert!(!says(&mut view, "Somebody else"));
}

#[test]
fn a_cell_that_is_lost_does_not_lose_the_selection() {
    let all = things();
    let mut view = choosing();
    pick(&mut view, &all[0].id);
    view.lost();
    assert!(says(&mut view, "Automation is starting") && !view.is_choosing());
    step(&mut view, GroupStep::Save);
    assert_eq!(view.take_effects(), []);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    for one in all.iter().rev() {
        view.event(AutomationEvent::Thing(one.clone()));
    }
    assert!(says(&mut view, "Groups cannot be saved now."));
    view.event(AutomationEvent::Devices(DevicesState::Active));
    assert!(says(&mut view, "1 selected: window (Kitchen)"));

    // Nobody knows whether it was saved, until the groups arrive again.
    step(&mut view, GroupStep::Save);
    let (id, _, group) = sent(&mut view);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    view.event(AutomationEvent::Thing(all[0].clone()));
    assert!(says(&mut view, "EvolOS could not save this") && !view.is_waiting());
    view.event(AutomationEvent::Chosen { id });
    assert!(view.is_choosing(), "this is an old answer");
    tell(&mut view, 6, &group, Watched::Well);
    assert!(!view.is_choosing(), "it was saved after all");
}

#[test]
fn a_late_answer_does_not_make_a_second_group() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (id, _, group) = sent(&mut view);
    view.tick(NOW + Duration::from_secs(90));
    assert!(view.is_choosing() && says(&mut view, "EvolOS could not save this"));
    tell(&mut view, 6, &group, Watched::Well);
    assert!(!view.is_choosing());
    view.event(AutomationEvent::Chosen { id });
    assert_eq!(view.groups.len(), 1);
}

#[test]
fn the_view_says_if_there_is_no_room() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    let devices = (0..298).map(|at: u16| {
        let mut owner = [200; 16];
        owner[..2].copy_from_slice(&at.to_be_bytes());
        Member::Device(owner)
    });
    tell(&mut view, 1, &group("Full", devices, None), Watched::Well);
    pick(&mut view, &from(2, "window"));
    assert!(steps(&mut view).contains(&GroupStep::Save));
    pick(&mut view, &from(1, "lamp"));
    assert!(says(
        &mut view,
        "This is 1 more than all groups together have room for."
    ));
    step(&mut view, GroupStep::Save);
    assert_eq!(view.take_effects(), []);
    pick(&mut view, &from(1, "lamp"));
    for number in 2..=50 {
        tell(&mut view, number, &group("G", [], None), Watched::Well);
    }
    assert!(says(&mut view, "There are 50 groups"));
}

#[test]
fn whoever_closes_the_view_leaves_the_choice() {
    let mut view = choosing();
    close(&mut view);
    assert!(!view.is_choosing() && says(&mut view, "New group"));
    step(&mut view, GroupStep::New);
    view.show_alerts();
    assert!(!view.is_choosing(), "the card of an alert is in the list");
}

/// Sensors that ask something are above the groups.
#[test]
fn the_group_that_a_person_comes_from_is_on_the_screen() {
    let mut view = with(things());
    for owner in 10..20 {
        let new = Sensor {
            is_asked: true,
            ..sensor(owner, "temperature", 21_000)
        };
        view.event(AutomationEvent::Sensor(new));
    }
    let is_seen = |view: &mut Automation| {
        view.view(&mut Fonts::new(), SIZE);
        let mut hits = view.hits.iter();
        hits.any(|(_, action)| *action == Action::Group(GroupStep::Tell(1, Tells::Never)))
    };
    step(&mut view, GroupStep::New);
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (id, _, group) = sent(&mut view);
    tell(&mut view, 1, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    assert!(is_seen(&mut view), "the new group with its question");
    view.wheel(100);
    assert!(!is_seen(&mut view), "the person can go away from it");
    step(&mut view, GroupStep::Change(1));
    step(&mut view, GroupStep::Cancel);
    assert!(is_seen(&mut view));
}

#[test]
fn the_choice_works_on_a_tiny_screen() {
    let mut fonts = Fonts::new();
    for size in [(320, 200), (400, 700), (640, 480), (1366, 768)] {
        let mut view = choosing();
        view.view(&mut fonts, size);
        let count = view.stops.len();
        for _ in 0..count {
            view.move_focus(true);
            view.view(&mut fonts, size);
            let focus = view.focus.unwrap();
            let seen = view.hits.iter().any(|(_, action)| *action == focus);
            assert!(seen, "{size:?}: {focus:?} is out of sight");
        }
    }
}

#[test]
fn whoever_goes_somewhere_else_can_go_on_later() {
    for by_alert in [true, false] {
        let mut view = choosing();
        pick(&mut view, &from(3, "window"));
        let leave = |view: &mut Automation| match by_alert {
            true => view.show_alerts(),
            false => close(view),
        };
        leave(&mut view);
        assert!(!view.is_choosing() && !says(&mut view, "selected"));
        assert!(says(&mut view, "Go on with the group") && !says(&mut view, "New group"));
        // Late clicks change nothing that nobody sees.
        pick(&mut view, &from(1, "lamp"));
        step(&mut view, GroupStep::Save);
        assert_eq!(view.take_effects(), []);
        step(&mut view, GroupStep::GoOn);
        assert!(says(&mut view, "1 selected: window (Bath)"));
        leave(&mut view);
        // Also after the cell was lost.
        view.connected();
        view.event(AutomationEvent::Devices(DevicesState::Active));
        for one in things() {
            view.event(AutomationEvent::Thing(one));
        }
        step(&mut view, GroupStep::GoOn);
        step(&mut view, GroupStep::Save);
        assert_eq!(sent(&mut view).2.members, members(&things()[3..]));
    }
}

#[test]
fn nothing_is_kept_that_nobody_did() {
    let all = things();
    let mut view = with(all.clone());
    let old = group("Mine", members(&all[..1]), Some(Tells::AtOnce));
    tell(&mut view, 4, &old, Watched::Well);
    for begin in [GroupStep::New, GroupStep::Change(4)] {
        step(&mut view, begin);
        close(&mut view);
        assert!(view.groups.choice.is_none() && says(&mut view, "New group"));
    }
    step(&mut view, GroupStep::Change(4));
    step(&mut view, GroupStep::When(Tells::Never));
    step(&mut view, GroupStep::AskToRemove(true));
    close(&mut view);
    step(&mut view, GroupStep::Change(4));
    let choice = view.groups.choice.as_ref().unwrap();
    assert_eq!(choice.tells, Some(Tells::Never), "it goes on with this one");
    assert!(
        !choice.is_asked_to_remove,
        "that question was answered with no"
    );
}

/// The answer comes while the person reads something else.
#[test]
fn a_choice_that_is_saved_later_does_not_disturb() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (id, _, group) = sent(&mut view);
    close(&mut view);
    write(&mut view, "lamp");
    let focus = view.focus;
    tell(&mut view, 1, &group, Watched::Well);
    view.event(AutomationEvent::Chosen { id });
    assert!(view.groups.choice.is_none() && view.focus == focus);
    assert_eq!(view.search.text(), "lamp");
}

#[test]
fn whoever_is_somewhere_else_hears_that_it_was_not_saved() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (id, ..) = sent(&mut view);
    close(&mut view);
    let text = "What you did with the group is not saved. Select \"Go on with the group\".";
    assert!(!says(&mut view, text));
    view.event(AutomationEvent::NotChosen { id });
    view.act(Action::Net(Step::ToNet));
    assert!(says(&mut view, "What you did with a group is not saved."));
    view.act(Action::Net(Step::Notice));
    assert!(says(&mut view, text));
    step(&mut view, GroupStep::GoOn);
    step(&mut view, GroupStep::Save);
    let (id, ..) = sent(&mut view);
    view.event(AutomationEvent::Chosen { id });
    assert!(!says(&mut view, text) && says(&mut view, "New group"));
}

#[test]
fn a_late_answer_does_not_end_what_was_selected_since() {
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (_, _, group) = sent(&mut view);
    view.tick(NOW + Duration::from_secs(90));
    pick(&mut view, &from(2, "window"));
    tell(&mut view, 6, &group, Watched::Well);
    assert!(view.is_choosing() && says(&mut view, "2 selected"));
    assert!(!says(&mut view, "EvolOS could not save this"), "it did");
    step(&mut view, GroupStep::Save);
    let (_, number, group) = sent(&mut view);
    assert_eq!((number, group.members.len()), (Some(6), 2));
    // Selecting it and taking it out again is no difference.
    let mut view = choosing();
    pick(&mut view, &from(3, "window"));
    step(&mut view, GroupStep::Save);
    let (_, _, group) = sent(&mut view);
    view.tick(NOW + Duration::from_secs(90));
    pick(&mut view, &from(2, "window"));
    pick(&mut view, &from(2, "window"));
    tell(&mut view, 6, &group, Watched::Well);
    assert!(!view.is_choosing());
}

/// Automation starts again while a group is changed.
fn changing_after_a_start() -> (Automation, Group) {
    let all = things();
    let mut view = with(all.clone());
    view.tick(NOW);
    let mut old = group("Mine", members([&all[0], &all[2]]), Some(Tells::AtOnce));
    old.turned = vec![all[0].id.clone()];
    tell(&mut view, 4, &old, Watched::Well);
    step(&mut view, GroupStep::Change(4));
    pick(&mut view, &all[3].id);
    view.connected();
    for one in all {
        view.event(AutomationEvent::Thing(one));
    }
    view.event(AutomationEvent::Devices(DevicesState::Active));
    (view, old)
}

#[test]
fn what_is_turned_round_is_not_lost_with_the_cell() {
    let (mut view, old) = changing_after_a_start();
    step(&mut view, GroupStep::Save);
    let (id, number, group) = sent(&mut view);
    assert_eq!((number, &group.turned), (Some(4), &old.turned));
    assert_eq!(group.members.len(), 3);
    // It was too early, and then the group arrives.
    view.event(AutomationEvent::NotChosen { id });
    tell(&mut view, 4, &old, Watched::Well);
    view.tick(NOW + Duration::from_secs(600));
    step(&mut view, GroupStep::Save);
    assert_eq!(sent(&mut view).1, Some(4));
}

#[test]
fn a_group_that_does_not_come_back_can_be_made_again() {
    let (mut view, old) = changing_after_a_start();
    view.tick(NOW + Duration::from_secs(59));
    assert!(!says(&mut view, "is not there any more"));
    view.tick(NOW + Duration::from_secs(60));
    let text = "This group is not there any more. Select \"Save\" to make it again.";
    assert!(says(&mut view, text) && says(&mut view, "3 selected"));
    step(&mut view, GroupStep::Save);
    let (_, number, group) = sent(&mut view);
    assert_eq!((number, group.members.len()), (None, 3));
    assert_eq!((group.turned, group.tells), (old.turned, old.tells));
}
