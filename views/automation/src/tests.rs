mod alerts;
pub(crate) mod cards;
pub(crate) mod groups;

use std::{collections::BTreeSet, time::Duration};

use evolos_actions::Layout;
use evolos_elements::{
    font::Fonts,
    names::in_order,
    paint::{Rect, Shape},
};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, Contact, ControlProblem, DevicesState, Harm, Key,
    MAX_THINGS, Thing, ThingId, ThingKind, keys,
};

use crate::{
    Action, Automation, Paired, Return, Runs,
    net::Step,
    things::MAX_TEXTS,
    words::{FORGET, UNREADABLE},
};

pub(crate) const SIZE: (i32, i32) = (1366, 768);
const NARROW: (i32, i32) = (480, 640);

fn id(name: &str) -> ThingId {
    ThingId {
        owner: [1; 16],
        name: name.into(),
    }
}

fn thing(name: &str, room: Option<&str>, reported: Option<bool>) -> Thing {
    Thing {
        measured: None,
        id: id(name),
        kind: ThingKind::Output,
        about: String::new(),
        harm: Harm::Harmless,
        from: "Workshop".into(),
        room: room.map(String::from),
        desired: None,
        reported,
        changed_elsewhere: None,
        is_reached: true,
        may_switch: true,
    }
}

fn with(things: impl IntoIterator<Item = Thing>) -> Automation {
    let mut view = Automation::default();
    // The view begins with the net.
    view.act(Action::Net(Step::Things));
    view.tick(Duration::from_secs(1000));
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for one in things {
        view.event(AutomationEvent::Thing(one));
    }
    view
}

/// Everything that is written on the screen.
pub(crate) fn texts(view: &mut Automation, size: (i32, i32)) -> Vec<String> {
    let items = view.view(&mut Fonts::new(), size).into_iter();
    let texts = items.filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

pub(crate) fn says(view: &mut Automation, text: &str) -> bool {
    // A paragraph has many pieces.
    let all: String = texts(view, (1366, 3000)).join(" ");
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    words(&all).contains(text)
}

fn switches(view: &mut Automation) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    let actions = view.stops.iter().map(|stop| stop.action);
    actions
        .filter(|one| matches!(one, Action::Switch(..)))
        .collect()
}

pub(crate) fn press(view: &mut Automation, usage: u8) -> Option<Action> {
    let key = Key {
        usage,
        ..Key::default()
    };
    let action = view.key(&mut Fonts::new(), key, Layout::Us);
    if let Some(action) = action {
        view.act(action);
    }
    view.view(&mut Fonts::new(), SIZE);
    action
}

fn write(view: &mut Automation, text: &str) {
    for letter in text.chars() {
        view.write(&mut Fonts::new(), letter);
    }
}

/// What the list shows, from the top.
fn names(view: &Automation) -> Vec<String> {
    let numbers = view.sorted().numbers.into_iter();
    let names = numbers.map(|one| view.things.get(one).unwrap().name().into());
    names.collect()
}

/// Presses the first switch and returns the number of the wish.
fn wish(view: &mut Automation) -> u32 {
    let action = switches(view)[0];
    view.act(action);
    match view.take_effects()[..] {
        [AutomationRequest::Switch { id, .. }] => id,
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn things_are_sorted_by_room_and_then_by_name() {
    let mut view = with([
        thing("lamp 10", Some("Kitchen"), Some(true)),
        thing("spare", None, Some(true)),
        thing("lamp 2", Some("kitchen"), Some(true)),
        thing("pump", Some("Cellar"), Some(true)),
    ]);
    let names = ["Cellar", "pump", "Kitchen", "lamp 2", "lamp 10"];
    let names = names.iter().chain(&["Without a room", "spare"]);
    let shown = texts(&mut view, SIZE);
    let places: Vec<_> = names
        .map(|name| shown.iter().position(|text| text == name).expect(name))
        .collect();
    assert!(places.is_sorted(), "{shown:?}");
    assert!(in_order("Lamp 2", "lamp 010").is_lt());
    // A room can change.
    view.event(AutomationEvent::Thing(thing("pump", None, Some(true))));
    assert!(!says(&mut view, "Cellar"));
}

#[test]
fn a_switch_asks_for_what_is_not_measured() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let [action @ Action::Switch(number, true)] = switches(&mut view)[..] else {
        panic!("one switch");
    };
    view.act(action);
    let asked = view.take_effects();
    let [AutomationRequest::Switch { id, thing: of, on }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!((of, *on), (&self::id("lamp"), true));
    assert!(says(&mut view, "Switching on"));
    assert_eq!(
        switches(&mut view),
        [Action::Switch(number, true)],
        "a wish is no state"
    );
    view.act(action);
    assert_eq!(view.take_effects(), [], "one wish after the other");

    view.event(AutomationEvent::Thing(thing("lamp", None, Some(true))));
    view.event(AutomationEvent::Switched { id: *id, on: true });
    assert!(!view.is_waiting() && !says(&mut view, "Switching on"));
    assert_eq!(switches(&mut view), [Action::Switch(number, false)]);
}

#[test]
fn what_is_not_known_is_never_shown_as_off() {
    let mut view = with([thing("lamp", None, None)]);
    let both = switches(&mut view);
    assert!(matches!(
        both[..],
        [Action::Switch(_, false), Action::Switch(_, true)]
    ));
    assert!(says(&mut view, "There is no measurement now"));
    let away = Thing {
        is_reached: false,
        ..thing("lamp", None, None)
    };
    view.event(AutomationEvent::Thing(away));
    assert!(switches(&mut view).is_empty());
    assert!(says(&mut view, "Not known") && says(&mut view, "The device is not reached"));
}

#[test]
fn only_an_output_with_the_right_can_be_switched() {
    let contact = Thing {
        kind: ThingKind::Contact,
        ..thing("window", None, Some(true))
    };
    let forbidden = Thing {
        may_switch: false,
        ..thing("lamp", None, Some(true))
    };
    let mut view = with([contact, forbidden]);
    assert!(switches(&mut view).is_empty());
    assert!(says(&mut view, "The page of the device says why"));
    for number in 0..5 {
        view.act(Action::Switch(number, true));
    }
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_difference_is_said_calmly() {
    let now = Duration::from_secs(1000);
    let changed = |ago| Thing {
        changed_elsewhere: Some(now - Duration::from_secs(ago)),
        ..thing("lamp", None, Some(true))
    };
    for (one, text) in [
        (changed(5), "Noticed just now"),
        (changed(60), "Noticed 1 minute ago"),
        (changed(300), "Noticed 5 minutes ago"),
        (
            Thing {
                desired: Some(false),
                ..thing("lamp", None, Some(true))
            },
            "It should be off, but it is measured on",
        ),
        (
            Thing {
                desired: Some(true),
                ..thing("lamp", None, Some(false))
            },
            "It should be on, but it is measured off",
        ),
    ] {
        assert!(says(&mut with([one]), text), "{text}");
    }
    let future = Thing {
        changed_elsewhere: Some(Duration::MAX),
        ..changed(0)
    };
    assert!(says(&mut with([future]), "Noticed just now"));
}

#[test]
fn a_problem_stays_until_something_is_measured_or_wanted_again() {
    use ControlProblem::*;
    let all = [
        (Unknown, "does not exist"),
        (NotAnOutput, "only be read"),
        (NotAllowed, "may not switch"),
        (Declined, "Nobody agreed"),
        (Unreachable, "was not reached"),
        (Unconfirmed, "nobody knows whether"),
        (Busy, "Try again"),
        (
            Passive,
            "another computer of your unit, so nothing happened",
        ),
        (Refused, "refused"),
    ];
    for (problem, text) in all {
        let mut view = with([thing("lamp", None, Some(false))]);
        let id = wish(&mut view);
        view.event(AutomationEvent::Failed { id, problem });
        assert!(says(&mut view, text), "{text}");
        view.event(AutomationEvent::Thing(thing("lamp", None, Some(false))));
        assert!(says(&mut view, text), "nothing new was measured");
        view.event(AutomationEvent::Thing(thing("lamp", None, Some(true))));
        assert!(!says(&mut view, text));
    }
    let mut view = with([thing("lamp", None, Some(false))]);
    let id = wish(&mut view);
    let problem = ControlProblem::Declined;
    view.event(AutomationEvent::Failed { id, problem });
    wish(&mut view);
    assert!(!says(&mut view, "Nobody agreed"));
}

#[test]
fn nobody_claims_to_know_what_became_of_a_lost_wish() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let id = wish(&mut view);
    view.lost();
    assert!(
        !view.is_waiting()
            && says(
                &mut view,
                "Nobody knows whether this was switched: lamp of Workshop."
            )
    );
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    view.event(AutomationEvent::Thing(thing("lamp", None, Some(false))));
    assert!(says(&mut view, "Nobody knows"));
    assert!(!view.may_ask(&self::id("lamp"), true));
    view.event(AutomationEvent::Switched { id, on: true });
    assert_eq!(view.take_effects(), [], "nothing is repeated");
    assert_ne!(wish(&mut view), id, "an old answer cannot fit a new wish");
    assert!(!says(&mut view, "Nobody knows"));
}

#[test]
fn a_question_belongs_to_one_wish_that_is_new() {
    let mut view = with([
        thing("heater", None, Some(false)),
        thing("lamp", None, Some(false)),
    ]);
    let (heater, lamp) = (id("heater"), id("lamp"));
    assert!(!view.may_ask(&heater, true), "nobody wanted anything");
    let number = wish(&mut view);
    assert!(!view.may_ask(&lamp, true) && !view.may_ask(&heater, false));
    let other = ThingId {
        owner: [2; 16],
        ..heater.clone()
    };
    assert!(!view.may_ask(&other, true), "the same name elsewhere");
    assert!(view.may_ask(&heater, true));
    assert!(!view.may_ask(&heater, true), "one question for each wish");

    view.event(AutomationEvent::Waiting { id: number });
    assert!(says(&mut view, "Waits for your answer"));
    view.end_question(&heater, true);
    assert!(says(&mut view, "Switching on"));
    view.event(AutomationEvent::Waiting { id: number });
    assert!(says(&mut view, "Switching on"), "it was late");

    view.event(AutomationEvent::Switched {
        id: number,
        on: true,
    });
    wish(&mut view);
    view.tick(Duration::from_secs(1031));
    assert!(!view.may_ask(&heater, true), "that was long ago");
}

#[test]
fn whatever_arrives_is_shown_or_ignored() {
    let long = "x".repeat(900);
    let mut view = with([
        Thing {
            about: format!("{long}\n\u{7}"),
            from: long.clone(),
            ..thing("lamp\u{1b}\n", Some(&long), None)
        },
        thing(&long, None, None),
        Thing {
            kind: ThingKind::Contact,
            ..thing("", Some(""), Some(true))
        },
    ]);
    assert_eq!(view.things.len(), 2, "no name is so long");
    for id in [0, 1, u32::MAX] {
        view.event(AutomationEvent::Waiting { id });
        view.event(AutomationEvent::Switched { id, on: true });
        let problem = ControlProblem::Busy;
        view.event(AutomationEvent::Failed { id, problem });
    }
    view.event(AutomationEvent::Gone(id("nobody")));
    for size in [SIZE, NARROW, (320, 200), (30, 20), (0, 0)] {
        for text in texts(&mut view, size) {
            assert!(!text.contains(char::is_control), "{text:?}");
        }
    }
}

#[test]
fn a_home_has_only_so_many_things() {
    let mut view = with((0..MAX_THINGS + 3).map(|at| thing(&format!("{at}"), None, None)));
    assert_eq!(view.things.len(), MAX_THINGS);
    view.event(AutomationEvent::Gone(id("7")));
    view.event(AutomationEvent::Thing(thing("new", None, None)));
    assert_eq!(view.things.len(), MAX_THINGS);
    view.event(AutomationEvent::Thing(thing("8", None, Some(true))));
    assert_eq!(view.things.len(), MAX_THINGS, "a known one can change");
}

#[test]
fn a_thing_that_is_gone_is_not_switched_by_a_late_click() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let old = switches(&mut view)[0];
    view.event(AutomationEvent::Gone(id("lamp")));
    view.event(AutomationEvent::Thing(thing("heater", None, Some(false))));
    view.act(old);
    assert_eq!(view.take_effects(), []);
}

#[test]
fn the_search_finds_every_word() {
    let mut view = with([
        Thing {
            about: "above the sink".into(),
            ..thing("lamp", Some("Kitchen"), Some(true))
        },
        Thing {
            from: "Heating".into(),
            ..thing("pump", Some("Cellar"), Some(true))
        },
        Thing {
            kind: ThingKind::Contact,
            ..thing("window", Some("Kitchen"), Some(true))
        },
    ]);
    for (text, found) in [
        ("lamp", 1),
        ("SINK lamp", 1),
        ("kitchen", 2),
        ("contact", 1),
        ("heating", 1),
        ("output workshop", 1),
        ("lamp nowhere", 0),
        ("  ", 3),
    ] {
        view.search.clear();
        write(&mut view, text);
        assert_eq!(names(&view).len(), found, "{text}");
    }
    write(&mut view, "nothing like that");
    assert!(says(&mut view, "Nothing fits"));
}

#[test]
fn an_empty_view_says_what_to_do() {
    let mut view = Automation::default();
    assert!(says(&mut view, "Automation is starting"));
    let shows = |view: &mut Automation, action| {
        view.view(&mut Fonts::new(), SIZE);
        view.stops.iter().any(|stop| stop.action == action)
    };
    assert!(shows(&mut view, Action::ShowCells));
    view.connected();
    assert!(says(&mut view, "Waiting for your devices"));
    assert!(shows(&mut view, Action::ShowCells));
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for (paired, text) in [
        (Paired::Nothing, "pair it"),
        (Paired::NothingConnected, "Add a connection"),
        (Paired::NothingAccepted, "Use these functions"),
        (Paired::Accepted, "no outputs"),
    ] {
        view.set_paired(paired);
        assert!(says(&mut view, text));
        assert!(shows(&mut view, Action::ShowDevices));
    }
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(says(&mut view, "Automation runs on another computer"));
    assert!(says(&mut view, "See and switch your things there"));
    write(&mut view, "x");
    assert!(
        !shows(&mut view, Action::Search),
        "there is nothing to find"
    );
}

#[test]
fn only_the_active_manager_switches() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let action = switches(&mut view)[0];
    for state in [DevicesState::Passive, DevicesState::Missing] {
        view.event(AutomationEvent::Devices(state));
        assert!(switches(&mut view).is_empty());
        view.act(action);
        assert_eq!(view.take_effects(), []);
        assert!(!says(&mut view, "The device is not reached"));
    }
}

#[test]
fn everything_works_with_the_keyboard() {
    let names: Vec<String> = (0..40).map(|at| format!("lamp {at}")).collect();
    let mut view = with(names.iter().map(|name| thing(name, None, Some(false))));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(press(&mut view, keys::TAB), None);
    assert_eq!(view.focus, Some(Action::Search));
    let mut seen = BTreeSet::new();
    for _ in 0..40 {
        press(&mut view, keys::DOWN);
        let Some(focus @ Action::Switch(number, true)) = view.focus else {
            panic!("{:?}", view.focus);
        };
        let hit = view.hits.iter().find(|(_, action)| *action == focus);
        assert!(hit.is_some_and(|(area, _)| area.height > 30), "in sight");
        seen.insert(number);
    }
    assert_eq!(seen.len(), 40);
    let focus = view.focus;
    assert_eq!(press(&mut view, keys::SPACE), focus);
    assert_eq!(view.take_effects().len(), 1);
    assert_eq!(view.focus, focus, "it waits there");
    view.event(AutomationEvent::Thing(thing("lamp 39", None, Some(true))));
    view.view(&mut Fonts::new(), SIZE);
    assert!(matches!(view.focus, Some(Action::Switch(_, false))));
    press(&mut view, keys::A);
    assert_eq!(view.focus, Some(Action::Search), "who writes means it");
    press(&mut view, keys::ENTER);
    assert!(matches!(view.focus, Some(Action::Switch(..))));
    // One step back leads to the net.
    let back = Some(Action::Net(Step::ToNet));
    assert_eq!(press(&mut view, keys::ESCAPE), back);
}

#[test]
fn a_click_needs_both_ends_at_the_same_place() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let action = switches(&mut view)[0];
    let hit = view.hits.iter().find(|(_, one)| *one == action);
    let Rect { x, y, .. } = hit.unwrap().0;
    let mut fonts = Fonts::new();
    let place = (x + 3, y + 3);
    assert_eq!(view.point(&mut fonts, place, true), None);
    assert_eq!(view.point(&mut fonts, place, false), Some(action));
    view.point(&mut fonts, place, true);
    // A card came between. Its click must not count here later.
    view.let_go();
    assert_eq!(view.point(&mut fonts, place, false), None);
}

#[test]
fn the_view_says_what_a_switch_does_to_a_rule() {
    let mut view = with([thing("lamp", None, Some(false))]);
    assert!(says(
        &mut view,
        "If another tool gave a device a rule for an output, switching it here stops that rule \
         until the device starts again."
    ));
    assert!(says(
        &mut view,
        "What EvolOS switches by itself is in the net."
    ));
}

/// How far down this text is.
fn place_of(view: &mut Automation, wanted: &str, size: (i32, i32)) -> i32 {
    let items = view.view(&mut Fonts::new(), size).into_iter();
    let mut places = items.filter_map(|item| match item.shape {
        Shape::Text { text, baseline, .. } if text == wanted => Some(baseline),
        _ => None,
    });
    places.next().expect("the text")
}

/// In a home with more devices than lines, states come and go every few seconds.
#[test]
fn a_row_does_not_move_when_another_one_is_measured() {
    for size in [(1366, 768), (400, 768)] {
        let mut view = with([
            thing("lamp", None, Some(true)),
            thing("pump", None, Some(true)),
        ]);
        let before = place_of(&mut view, "pump", size);
        view.event(AutomationEvent::Thing(thing("lamp", None, None)));
        let after = place_of(&mut view, "pump", size);
        assert_eq!(before, after, "the row below jumped at {size:?}");
    }
}

/// Somebody went to "On" with the keyboard. Before they press Enter, the visit
/// of the device says that it is on already.
#[test]
fn enter_never_does_the_opposite_of_what_had_the_focus() {
    let mut view = with([thing("lamp", None, None)]);
    let [_, on @ Action::Switch(_, true)] = switches(&mut view)[..] else {
        panic!("a choice of both");
    };
    while view.focus != Some(on) {
        press(&mut view, keys::TAB);
    }
    view.event(AutomationEvent::Thing(thing("lamp", None, Some(true))));
    view.view(&mut Fonts::new(), SIZE);
    press(&mut view, keys::ENTER);
    let asked = view.take_effects();
    let is_off =
        |one: &AutomationRequest| matches!(one, AutomationRequest::Switch { on: false, .. });
    assert!(!asked.iter().any(is_off), "\"On\" switched it off");
}

#[test]
fn the_keyboard_keeps_its_place_when_a_device_is_not_reached() {
    let all = (0..300).map(|at| thing(&format!("lamp {at}"), None, Some(false)));
    let mut view = with(all);
    view.view(&mut Fonts::new(), SIZE);
    for _ in 0..200 {
        press(&mut view, keys::DOWN);
    }
    let Some(Action::Switch(number, true)) = view.focus else {
        panic!("{:?}", view.focus);
    };
    press(&mut view, keys::ENTER);
    let Some(AutomationRequest::Switch {
        id, thing: wanted, ..
    }) = view.take_effects().pop()
    else {
        panic!("no wish");
    };
    let away = Thing {
        is_reached: false,
        ..thing(&wanted.name, None, None)
    };
    view.event(AutomationEvent::Thing(away));
    let problem = ControlProblem::Unreachable;
    view.event(AutomationEvent::Failed { id, problem });
    view.view(&mut Fonts::new(), SIZE);
    press(&mut view, keys::DOWN);
    let Some(Action::Switch(next, _)) = view.focus else {
        panic!("the focus went back to {:?}", view.focus);
    };
    assert_eq!(next, number + 1, "the next lamp");
}

/// With the right "Control" but without "Observe", only the answer to the wish
/// says what happened.
#[test]
fn a_person_hears_what_became_of_a_switch_without_a_state() {
    let blind = || thing("lamp", None, None);
    let mut view = with([blind()]);
    let before = texts(&mut view, SIZE);
    let id = wish(&mut view);
    view.event(AutomationEvent::Thing(Thing {
        desired: Some(false),
        ..blind()
    }));
    view.event(AutomationEvent::Switched { id, on: true });
    let after = texts(&mut view, SIZE);
    assert_ne!(before, after, "it was measured on, and nothing says so");
}

#[test]
fn a_declined_wish_does_not_look_as_if_it_goes_on() {
    let mut view = with([thing("heater", None, Some(false))]);
    let id = wish(&mut view);
    assert!(view.may_ask(&self::id("heater"), true));
    view.event(AutomationEvent::Waiting { id });
    // The person selects Cancel. Device management has not answered yet.
    view.end_question(&self::id("heater"), false);
    assert!(!says(&mut view, "Switching on"), "after a no");
}

#[test]
fn the_name_of_the_device_can_be_read_whole() {
    let of = |number: u8| {
        let mut one = thing("light", None, Some(true));
        one.id.owner = [number; 16];
        one.from = format!("Office lamp north side {number}");
        assert_eq!(one.from.len(), 24, "a name can be so long");
        one
    };
    for size in [(400, 768), (960, 768), (1366, 768), (1920, 1080)] {
        let shown = texts(&mut with([of(1), of(2)]), size);
        for number in [1, 2] {
            let end = format!("side {number}");
            let is_whole = shown.iter().any(|text| text.ends_with(&end));
            assert!(is_whole, "{size:?}: {shown:?}");
        }
    }
}

#[test]
fn a_lost_wish_names_the_device_too() {
    let of = |number: u8, from: &str| {
        let mut one = thing("light", None, Some(false));
        one.id.owner = [number; 16];
        one.from = from.into();
        one
    };
    let mut view = with([of(1, "Hall"), of(2, "Cellar")]);
    wish(&mut view);
    view.lost();
    assert!(
        says(&mut view, "Cellar") || says(&mut view, "Hall"),
        "there are many things with this name"
    );
}

#[test]
fn every_note_fits_beside_the_other_columns() {
    let old = Some(Duration::ZERO);
    let lamp = |desired, reported| Thing {
        desired,
        ..thing("lamp", None, reported)
    };
    let all = [
        lamp(None, None),
        lamp(Some(true), Some(false)),
        lamp(Some(false), Some(true)),
        Thing {
            measured: old,
            ..lamp(Some(true), Some(false))
        },
        Thing {
            measured: old,
            ..lamp(Some(false), Some(true))
        },
        Thing {
            changed_elsewhere: old,
            ..lamp(None, Some(true))
        },
        Thing {
            changed_elsewhere: old,
            measured: old,
            ..lamp(None, Some(true))
        },
        Thing {
            may_switch: false,
            ..lamp(None, Some(true))
        },
    ];
    // The narrowest list with columns, the usual one, and one without columns.
    for size in [(960, 768), (1366, 768), (400, 768)] {
        for one in &all {
            let mut view = with([one.clone()]);
            view.tick(Duration::from_secs(59 * 60));
            let shown = texts(&mut view, size);
            assert!(
                !shown.iter().any(|text| text.ends_with("...")),
                "{size:?}: {shown:?}"
            );
        }
    }
}

/// As the list was sorted before, with texts for each comparison.
fn key(name: &str) -> String {
    let name = name.to_lowercase();
    let mut key = String::new();
    let mut rest = name.as_str();
    while let Some(start) = rest.find(|letter: char| letter.is_ascii_digit()) {
        key.push_str(&rest[..start]);
        rest = rest[start..].trim_start_matches('0');
        let end = rest.find(|letter: char| !letter.is_ascii_digit());
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        key.push(char::from(b'0' + number.len() as u8));
        key.push_str(number);
        rest = after;
    }
    key + rest
}

#[test]
fn a_change_leaves_the_list_as_sorted_as_before() {
    const NAMES: [&str; 6] = ["Lamp 2", "lamp 10", "lamp 010", "Lamp", "Ärmel 1", "7"];
    const ROOMS: [&str; 6] = ["Kitchen", "kitchen", "Room 10", "room 9", "Übung", ""];
    let mut seed = 7u32;
    let mut pick = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as usize % most
    };
    let mut view = with([]);
    let mut all: Vec<Thing> = Vec::new();
    for _ in 0..3000 {
        let mut one = thing(NAMES[pick(6)], Some(ROOMS[pick(6)]), Some(pick(2) == 0));
        one.id.owner = [pick(12) as u8; 16];
        one.from = format!("Device {}", pick(12));
        all.retain(|old| old.id != one.id);
        if pick(4) == 0 {
            view.event(AutomationEvent::Gone(one.id));
        } else {
            all.push(one.clone());
            view.event(AutomationEvent::Thing(one));
        }
        let place = |one: &Thing| {
            let room = one.room.clone().unwrap_or_default();
            let room = (room.is_empty(), key(&room), room.to_lowercase());
            (room, key(&one.id.name), key(&one.from))
        };
        let mut wanted: Vec<_> = all.iter().map(place).collect();
        wanted.sort();
        let sorted = view.things.sorted().map(|(_, one)| {
            let room = one.room().unwrap_or_default();
            let room = (room.is_empty(), key(room), room.to_lowercase());
            (room, key(one.name()), key(one.from()))
        });
        assert_eq!(sorted.collect::<Vec<_>>(), wanted);
        assert_eq!(view.things.len(), all.len());
    }
}

/// A cell that was taken over can send the longest texts for all things.
#[test]
fn all_texts_together_have_a_limit() {
    let big = |at: usize| {
        let text = "\u{1F4A1}".repeat(120);
        Thing {
            about: text.clone(),
            from: text.clone(),
            ..thing(&format!("{at}"), Some(&text), None)
        }
    };
    let bytes = |view: &Automation| -> usize {
        let all = view.things.sorted();
        all.flat_map(|(_, one)| one.texts()).map(str::len).sum()
    };
    let mut view = with((0..MAX_THINGS).map(big));
    let count = view.things.len();
    assert!(count > 1000 && count < MAX_THINGS, "{count}");
    assert!(bytes(&view) <= MAX_TEXTS);
    assert!(says(&mut view, "Some things are missing here"));
    // A known one can always tell its state.
    let on = Thing {
        reported: Some(true),
        ..big(7)
    };
    view.event(AutomationEvent::Thing(on));
    let number = view.things.number_of(&id("7")).unwrap();
    assert_eq!(view.things.get(number).unwrap().reported, Some(true));
    for at in 0..10 {
        view.event(AutomationEvent::Gone(id(&format!("{at}"))));
    }
    view.event(AutomationEvent::Thing(big(MAX_THINGS)));
    assert_eq!(view.things.len(), count - 9, "there is room again");
    view.connected();
    assert_eq!(bytes(&view), 0);
    // The longest texts that real things can have.
    let real = |at: usize| Thing {
        about: "ä".repeat(40),
        from: format!("{at:0>24}"),
        ..thing(&format!("{at:0>24}"), Some(&"x".repeat(32)), None)
    };
    let mut view = with((0..MAX_THINGS).map(real));
    assert_eq!(view.things.len(), MAX_THINGS);
    assert!(!says(&mut view, "Some things are missing here"));
}

#[test]
fn a_wish_without_an_answer_ends() {
    let second = Duration::from_secs(1);
    let begin = || {
        let mut view = with([thing("lamp", None, Some(false))]);
        let id = wish(&mut view);
        (view, id)
    };
    let (mut view, id) = begin();
    view.tick(1089 * second);
    assert!(view.is_waiting());
    view.tick(1090 * second);
    assert!(!view.is_waiting() && says(&mut view, "nobody knows whether this was switched"));
    view.event(AutomationEvent::Switched { id, on: true });
    assert!(says(&mut view, "nobody knows"), "the answer came too late");
    wish(&mut view);

    // A person can think about the question first, and then the device needs time.
    let (mut view, _) = begin();
    view.tick(1020 * second);
    assert!(view.may_ask(&self::id("lamp"), true));
    view.tick(1080 * second);
    view.end_question(&self::id("lamp"), true);
    view.tick(1169 * second);
    assert!(view.is_waiting() && says(&mut view, "Switching on"));
    view.tick(1170 * second);
    assert!(!view.is_waiting());

    let (mut view, _) = begin();
    assert!(view.may_ask(&self::id("lamp"), true));
    view.end_question(&self::id("lamp"), false);
    assert!(says(&mut view, "Nobody agreed"));
    view.tick(1090 * second);
    assert!(says(&mut view, "Nobody agreed, so nothing happened."));
}

#[test]
fn an_old_state_says_when_it_was_measured() {
    let now = Duration::from_secs(1000);
    let measured = |ago| Thing {
        measured: Some(now - Duration::from_secs(ago)),
        ..thing("lamp", None, Some(true))
    };
    let mut view = with([measured(59)]);
    assert!(!says(&mut view, "easured"), "it is new");
    view.tick(now + Duration::from_secs(1));
    assert!(says(&mut view, "Measured 1 minute ago"));
    assert!(matches!(
        switches(&mut view)[..],
        [Action::Switch(_, false)]
    ));
    for (one, text) in [
        (measured(180), "Measured 3 minutes ago"),
        (
            Thing {
                desired: Some(false),
                ..measured(180)
            },
            "It should be off. Measured on 3 minutes ago",
        ),
        (
            Thing {
                changed_elsewhere: Some(now - Duration::from_secs(600)),
                ..measured(180)
            },
            "Changed elsewhere. Measured 3 minutes ago",
        ),
    ] {
        assert!(says(&mut with([one]), text), "{text}");
    }
    let unknown = Thing {
        reported: None,
        ..measured(180)
    };
    assert!(says(&mut with([unknown]), "There is no measurement now"));
}

#[test]
fn an_answer_without_a_state_says_if_it_is_not_what_was_wanted() {
    let answered = |on| {
        let mut view = with([thing("lamp", None, None)]);
        // The first choice is "Off".
        let id = wish(&mut view);
        view.event(AutomationEvent::Switched { id, on });
        view
    };
    let mut view = answered(false);
    assert!(says(&mut view, "Measured off just now. \"Observe\" is off"));
    assert_eq!(switches(&mut view).len(), 2, "it is no state");
    view.tick(Duration::from_secs(1120));
    assert!(says(&mut view, "Measured off 2 minutes ago."));
    assert!(says(
        &mut answered(true),
        "It should be off. Measured on just now"
    ));
    wish(&mut view);
    assert!(says(&mut view, "Switching off"));
    view.event(AutomationEvent::Thing(thing("lamp", None, Some(false))));
    view.event(AutomationEvent::Switched { id: 2, on: false });
    assert!(!says(&mut view, "Observe"), "the state says it");
}

#[test]
fn after_a_switch_turned_by_itself_the_first_enter_does_nothing() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let on = switches(&mut view)[0];
    while view.focus != Some(on) {
        press(&mut view, keys::TAB);
    }
    view.event(AutomationEvent::Thing(thing("lamp", None, Some(true))));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(press(&mut view, keys::ENTER), None);
    assert!(matches!(
        press(&mut view, keys::ENTER),
        Some(Action::Switch(_, false))
    ));
    // This time it turned because the person wanted it.
    view.event(AutomationEvent::Thing(thing("lamp", None, Some(false))));
    view.event(AutomationEvent::Switched { id: 1, on: false });
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(press(&mut view, keys::ENTER), Some(on));
}

/// Its row stays a stop for the keyboard, but nothing can be done there.
#[test]
fn a_switch_that_comes_back_has_the_focus_again() {
    let away = Thing {
        is_reached: false,
        ..thing("lamp", None, None)
    };
    let mut view = with([thing("lamp", None, Some(false)), thing("pump", None, None)]);
    let on = switches(&mut view)[0];
    while view.focus != Some(on) {
        press(&mut view, keys::TAB);
    }
    for (state, is_off) in [(Some(false), false), (Some(true), true)] {
        view.event(AutomationEvent::Thing(away.clone()));
        view.view(&mut Fonts::new(), SIZE);
        press(&mut view, keys::ENTER);
        assert_eq!(view.take_effects(), []);
        assert_eq!(view.focus, Some(on));
        assert!(!view.hits.iter().any(|(_, action)| *action == on));
        view.event(AutomationEvent::Thing(thing("lamp", None, state)));
        view.view(&mut Fonts::new(), SIZE);
        assert_eq!(view.focus != Some(on), is_off);
    }
    assert_eq!(
        press(&mut view, keys::ENTER),
        None,
        "it would switch it off"
    );
    press(&mut view, keys::TAB);
    assert!(
        view.focus
            .is_some_and(|focus| focus != on && focus != Action::Search)
    );
}

/// Nothing is sent to a device before a person said yes, so this is known.
#[test]
fn a_question_without_a_yes_is_not_called_unknown() {
    let heater = id("heater");
    let asked = |answer: Option<bool>| {
        let mut view = with([thing("heater", None, Some(false))]);
        let number = wish(&mut view);
        assert!(view.may_ask(&heater, true));
        view.event(AutomationEvent::Waiting { id: number });
        if let Some(agreed) = answer {
            view.end_question(&heater, agreed);
        }
        (view, number)
    };
    let mut wrong = Vec::new();
    for answer in [None, Some(false)] {
        // The cell with the things ends.
        let (mut view, _) = asked(answer);
        view.lost();
        if says(&mut view, "Nobody knows whether this was switched") {
            wrong.push(format!("Automation ended, answer {answer:?}"));
        }
        // Device management ends. Automation says so for all that it has sent.
        let (mut view, id) = asked(answer);
        view.end_question(&heater, false);
        let problem = ControlProblem::Unconfirmed;
        view.event(AutomationEvent::Failed { id, problem });
        if says(&mut view, "nobody knows whether this was switched") {
            wrong.push(format!("device management ended, answer {answer:?}"));
        }
    }
    assert_eq!(wrong, [""; 0]);
    // After a yes, it is true.
    let (mut view, _) = asked(Some(true));
    view.lost();
    assert!(says(&mut view, "Nobody knows whether this was switched"));
}

/// It does not only avoid the wrong words. It says what is known.
#[test]
fn a_question_without_a_yes_says_that_nothing_happened() {
    let heater = id("heater");
    let asked = || {
        let mut view = with([
            thing("heater", None, Some(false)),
            thing("lamp", None, Some(false)),
        ]);
        let number = wish(&mut view);
        view.event(AutomationEvent::Waiting { id: number });
        (view, number)
    };
    let nothing = "Nobody agreed, so nothing happened.";
    let lost = "Nobody agreed to switch this, so nothing happened: heater of Workshop.";
    let unknown = "Nobody knows whether this was switched";

    // The cell with the things ends, also before the card is there.
    for has_card in [false, true] {
        let (mut view, _) = asked();
        if has_card {
            assert!(view.may_ask(&heater, true));
        }
        let lamp = switches(&mut view)[1];
        view.act(lamp);
        view.lost();
        assert!(says(&mut view, lost));
        let of_lamp = format!("{unknown}: lamp of Workshop.");
        assert!(says(&mut view, &of_lamp), "nobody was asked");
        view.act(Action::Close);
        assert!(!says(&mut view, lost) && !says(&mut view, unknown));
    }
    // Device management ends.
    let (mut view, id) = asked();
    let problem = ControlProblem::Unconfirmed;
    view.event(AutomationEvent::Failed { id, problem });
    assert!(says(&mut view, nothing));
    // No answer comes at all.
    for (answer, is_known) in [(None, true), (Some(false), true), (Some(true), false)] {
        let (mut view, _) = asked();
        assert!(view.may_ask(&heater, true));
        if let Some(agreed) = answer {
            view.end_question(&heater, agreed);
        }
        view.tick(Duration::from_secs(1090));
        assert_eq!(says(&mut view, nothing), is_known, "{answer:?}");
        let says_unknown = says(&mut view, "nobody knows whether this was switched");
        assert_eq!(says_unknown, !is_known, "{answer:?}");
    }
}

/// However the list came to be, it looks like one that was made at once.
#[test]
fn a_list_after_many_changes_looks_like_a_new_one() {
    const NAMES: [&str; 5] = ["lamp 2", "Lamp 10", "heater", "valve", "lamp"];
    const ROOMS: [&str; 5] = ["Kitchen", "kitchen", "Room 1", "Room 01", ""];
    const WORDS: [&str; 5] = ["", "lamp", "kit out", "2", "contact"];
    let mut seed = 11u32;
    let mut pick = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as usize % most
    };
    for round in 0..60 {
        let mut view = with([]);
        let mut all: Vec<Thing> = Vec::new();
        for _ in 0..60 {
            let owner = pick(8);
            let name = NAMES[pick(5)];
            let mut one = thing(name, None, [None, Some(true), Some(false)][pick(3)]);
            one.id.owner = [owner as u8; 16];
            one.from = format!("Device {owner}");
            one.room = Some(ROOMS[pick(5)])
                .filter(|room| !room.is_empty())
                .map(Into::into);
            if pick(4) == 0 {
                one.kind = ThingKind::Contact;
            }
            all.retain(|old| old.id != one.id);
            if pick(4) == 0 {
                view.event(AutomationEvent::Gone(one.id));
            } else {
                all.push(one.clone());
                view.event(AutomationEvent::Thing(one));
            }
            if pick(3) == 0 {
                view.view(&mut Fonts::new(), NARROW);
            }
        }
        let mut new = with(all.into_iter().rev());
        let word = WORDS[round % 5];
        write(&mut view, word);
        write(&mut new, word);
        view.leave_focus();
        new.leave_focus();
        for size in [(1366, 9000), (400, 9000)] {
            assert_eq!(texts(&mut view, size), texts(&mut new, size));
        }
    }
}

fn elsewhere(back: Return) -> Runs {
    let on = "Kitchen".into();
    Runs::Elsewhere { on, back }
}

fn has(view: &mut Automation, action: Action, size: (i32, i32)) -> bool {
    view.view(&mut Fonts::new(), size);
    view.stops.iter().any(|stop| stop.action == action)
}

/// Automation runs here, with the devices of the cellar.
fn with_cellar(contact: Contact) -> Runs {
    let manager = "Cellar".into();
    Runs::With { manager, contact }
}

const APART: &str = "Automation runs on another EvolOS";

/// With things in the list and without any.
fn two_views(state: DevicesState) -> [Automation; 2] {
    let away = Thing {
        is_reached: false,
        may_switch: false,
        ..thing("lamp", Some("Hall"), None)
    };
    [Vec::new(), Vec::from([away])].map(|things| {
        let mut view = with(things);
        view.set_paired(Paired::Accepted);
        view.event(AutomationEvent::Devices(state));
        view
    })
}

#[test]
fn the_active_manager_says_where_automation_runs_and_takes_it_back() {
    for mut view in two_views(DevicesState::Passive) {
        view.set_runs(elsewhere(Return::Now));
        for text in [
            APART,
            "See and switch your things there. If it is broken or switched off, run Automation \
             here again.",
            "Runs on Kitchen",
            "Run it here",
        ] {
            assert!(says(&mut view, text), "{text}");
        }
        assert!(!says(&mut view, "keeps your list"), "it is this one");
        for size in [SIZE, NARROW] {
            assert!(has(&mut view, Action::RunHere, size), "{size:?}");
        }
        while view.focus != Some(Action::RunHere) {
            press(&mut view, keys::TAB);
        }
        assert_eq!(press(&mut view, keys::ENTER), Some(Action::RunHere));
        assert_eq!(view.take_effects(), [], "the program does it");
        view.set_runs(Runs::Here);
        assert!(!says(&mut view, APART) && !has(&mut view, Action::RunHere, SIZE));
    }
}

#[test]
fn it_does_not_come_back_while_the_stick_would_forget_that() {
    for mut view in two_views(DevicesState::Passive) {
        view.set_runs(elsewhere(Return::NotYet));
        assert!(says(
            &mut view,
            "See and switch your things there. Automation cannot run here again right now. If \
             this stays for more than a minute, this EvolOS cannot save it on its stick."
        ));
        assert!(!has(&mut view, Action::RunHere, SIZE));
    }
}

#[test]
fn another_computer_says_where_automation_runs_and_shows_the_devices() {
    for mut view in two_views(DevicesState::Passive) {
        for (can_change, way) in [
            (
                true,
                "See and switch your things there, or open the page of a device here. To change \
                 where it runs, open the unit on the computer that keeps your list.",
            ),
            // The page says why nothing can be changed.
            (
                false,
                "See and switch your things there. To change where it runs, open the unit on the \
                 computer that keeps your list.",
            ),
        ] {
            view.set_runs(elsewhere(Return::OnActive { can_change }));
            for text in [APART, way, "Runs on Kitchen"] {
                assert!(says(&mut view, text), "{text}");
            }
            assert!(!says(&mut view, "Run it here"));
            for size in [SIZE, NARROW] {
                assert!(!has(&mut view, Action::RunHere, size), "{size:?}");
                assert!(has(&mut view, Action::ShowDevices, size), "{size:?}");
            }
        }
    }
}

/// People read who keeps the list, and not what the code calls it.
#[test]
fn no_text_has_a_word_of_the_code_for_a_role() {
    let all = [
        Runs::Here,
        with_cellar(Contact::None),
        with_cellar(Contact::Connected),
        with_cellar(Contact::Refused),
        elsewhere(Return::Now),
        elsewhere(Return::NotYet),
        elsewhere(Return::OnActive { can_change: true }),
        elsewhere(Return::OnActive { can_change: false }),
    ];
    for state in [
        DevicesState::Active,
        DevicesState::Passive,
        DevicesState::Missing,
    ] {
        for runs in &all {
            for mut view in two_views(state) {
                view.event(AutomationEvent::Unreadable(true));
                view.set_runs(runs.clone());
                for size in [SIZE, NARROW] {
                    let shown = texts(&mut view, size).join(" ").to_lowercase();
                    for word in ["active manager", "passive", "keeper"] {
                        assert!(!shown.contains(word), "{word} with {runs:?} and {state:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn whoever_runs_automation_says_why_the_devices_are_not_reached() {
    let runs = || with_cellar(Contact::None);
    for mut view in two_views(DevicesState::Missing) {
        assert!(!says(&mut view, "Managed by"));
        view.set_runs(runs());
        for text in [
            "Your devices are not reached, so nothing can be switched here now. Is the EvolOS \
             that manages them switched on, in the same network, and as new as this one?",
            "Managed by Cellar",
        ] {
            assert!(says(&mut view, text), "{text}");
        }
        assert!(!says(&mut view, "Device management"));
        assert!(!has(&mut view, Action::ShowDevices, SIZE));
        let before = texts(&mut view, SIZE);
        view.set_runs(with_cellar(Contact::Lost(Duration::ZERO)));
        assert_eq!(texts(&mut view, SIZE), before);
    }
    let mut view = with([thing("lamp", None, Some(false))]);
    let before = texts(&mut view, SIZE);
    view.set_runs(runs());
    assert_eq!(texts(&mut view, SIZE), before, "all is well");
}

/// The other EvolOS is switched on and in the same network, so asking for that would
/// not help.
#[test]
fn whoever_is_connected_or_refused_learns_something_else() {
    for mut view in two_views(DevicesState::Missing) {
        view.set_runs(with_cellar(Contact::Connected));
        assert!(says(
            &mut view,
            "The EvolOS that manages your devices is connected. If your things do not appear \
             here in a moment, it is older than this one, or it cannot save on its stick who \
             runs Automation. Until then, switch your things there."
        ));
        assert!(!has(&mut view, Action::ShowDevices, SIZE));
        view.set_runs(with_cellar(Contact::Refused));
        assert!(says(
            &mut view,
            "The EvolOS that manages your devices does not know this one any more, so nothing \
             can be switched here. Open the unit of your devices, leave it, and join again."
        ));
        assert!(says(&mut view, "Managed by Cellar"));
        for size in [SIZE, NARROW] {
            assert!(has(&mut view, Action::ShowDevices, size), "{size:?}");
        }
    }
}

/// Each computer of the unit can pair a device, also the one that runs Automation.
#[test]
fn whoever_runs_automation_without_things_says_where_to_pair() {
    let mut view = with([]);
    view.set_runs(with_cellar(Contact::Connected));
    for paired in [
        Paired::Nothing,
        Paired::NothingConnected,
        Paired::NothingAccepted,
        Paired::Accepted,
    ] {
        view.set_paired(paired);
        assert!(says(&mut view, "here or on another computer of the unit"));
        assert!(says(&mut view, "Managed by Cellar"));
        for size in [SIZE, NARROW] {
            assert!(has(&mut view, Action::ShowDevices, size), "{size:?}");
        }
    }
}

#[test]
fn without_a_separation_nothing_is_said_about_it() {
    for state in [
        DevicesState::Active,
        DevicesState::Passive,
        DevicesState::Missing,
    ] {
        for mut view in two_views(state) {
            for text in [APART, "Runs on", "Managed by", "Run it here"] {
                assert!(!says(&mut view, text), "{text} with {state:?}");
            }
            assert!(!has(&mut view, Action::RunHere, SIZE));
        }
    }
}

/// Somebody presses a switch in the moment in which Automation moves.
#[test]
fn a_late_wish_is_told_where_to_go() {
    let mut view = with([thing("lamp", None, Some(false))]);
    let id = wish(&mut view);
    let problem = ControlProblem::Passive;
    view.event(AutomationEvent::Failed { id, problem });
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    view.set_runs(elsewhere(Return::Now));
    assert!(says(&mut view, "so nothing happened. Switch this there"));
    assert!(!says(&mut view, "another computer of your unit"));
}

/// The note said where to go. Once this EvolOS can switch again, that is wrong.
#[test]
fn a_late_wish_is_forgotten_once_automation_is_back() {
    let problem = ControlProblem::Passive;
    let note = "Automation runs on another EvolOS now, so nothing happened";
    let old_note = "Automation runs on another computer of your unit, so nothing happened";
    let with = || {
        // Without the right "Observe", no measurement ever takes the note away.
        let mut view = with([thing("lamp", None, None)]);
        let id = wish(&mut view);
        view.event(AutomationEvent::Failed { id, problem });
        view.event(AutomationEvent::Devices(DevicesState::Passive));
        view
    };
    for runs in [Runs::Here, with_cellar(Contact::None)] {
        for state in [DevicesState::Active, DevicesState::Missing] {
            let mut view = with();
            view.set_runs(elsewhere(Return::NotYet));
            assert!(says(&mut view, note));
            view.set_runs(elsewhere(Return::Now));
            assert!(says(&mut view, note), "it is still there");
            view.set_runs(runs.clone());
            view.event(AutomationEvent::Devices(state));
            assert!(!says(&mut view, note) && !says(&mut view, old_note));
        }
    }
    // Nobody separated anything, and this EvolOS takes over the devices.
    let mut view = with();
    assert!(says(&mut view, old_note));
    view.event(AutomationEvent::Devices(DevicesState::Active));
    assert!(!says(&mut view, old_note));
    // Another problem has nothing to do with it.
    let id = wish(&mut view);
    let problem = ControlProblem::Refused;
    view.event(AutomationEvent::Failed { id, problem });
    view.event(AutomationEvent::Devices(DevicesState::Active));
    view.set_runs(elsewhere(Return::Now));
    view.set_runs(Runs::Here);
    assert!(says(&mut view, "The device refused this"));
}

#[test]
fn what_cannot_be_read_is_only_forgotten_after_a_question() {
    for mut view in two_views(DevicesState::Active) {
        assert!(!says(&mut view, UNREADABLE));
        view.event(AutomationEvent::Unreadable(true));
        assert!(says(&mut view, UNREADABLE) && says(&mut view, "Start over"));
        assert!(!has(&mut view, Action::Forget, SIZE), "first the question");
        view.act(Action::AskToForget(true));
        assert!(says(&mut view, FORGET) && has(&mut view, Action::Forget, SIZE));
        view.act(Action::AskToForget(false));
        assert!(says(&mut view, UNREADABLE) && !has(&mut view, Action::Forget, SIZE));
        view.act(Action::AskToForget(true));
        view.act(Action::Forget);
        view.event(AutomationEvent::Unreadable(false));
        assert!(!says(&mut view, UNREADABLE) && !says(&mut view, FORGET));

        // Only the EvolOS with the devices can do it.
        view.event(AutomationEvent::Unreadable(true));
        view.set_runs(with_cellar(Contact::Connected));
        assert!(says(&mut view, UNREADABLE) && !says(&mut view, "Start over"));
        view.lost();
        view.connected();
        view.event(AutomationEvent::Devices(DevicesState::Active));
        assert!(!says(&mut view, UNREADABLE), "a new cell says it again");
    }
}
