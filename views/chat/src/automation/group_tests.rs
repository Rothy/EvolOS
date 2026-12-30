//! A yes for a whole group must never reach further than its card. Automation can be
//! taken over, so here it also lies.

use super::tests::*;
use super::*;
use crate::app::{View, tests::*};
use crate::devices::tests::info;
use evolos_automation_view::Action as ThingChange;
use evolos_device::{Function, Kind};
use evolos_protocol::{
    AutomationRequest, DeviceInfo, DevicesState, FunctionInfo, Group, KnownGroup, Member, Said,
    Thing, ThingId, in_parts, keys, owner,
};
use std::{format, time::Duration, vec};

pub(crate) const GARDEN: u32 = 7;
const ELSEWHERE: PublicKey = PublicKey([9; 32]);

fn id_on(device: &PublicKey, name: &str) -> ThingId {
    ThingId {
        owner: owner(device),
        name: name.into(),
    }
}

fn output(name: &str, about: &str, harm: Harm) -> FunctionInfo {
    FunctionInfo {
        function: Function {
            name: name.try_into().unwrap(),
            pin: 8,
            kind: Kind::Output {
                active_low: false,
                safe: false,
            },
        },
        said: Said {
            about: about.into(),
            harm,
        },
        on: None,
    }
}

fn told_device(app: &mut App, key: PublicKey, name: &str, functions: &[FunctionInfo]) {
    let tag = Tag {
        group: Some("room".into()),
        value: "Hall".into(),
    };
    app.device(DevicesEvent::Device(DeviceInfo {
        functions: functions.len() as u8,
        tags: vec![tag],
        ..info(key, name)
    }));
    for (index, function) in functions.iter().enumerate() {
        app.device(DevicesEvent::Function {
            device: key,
            index: index as u8,
            function: function.clone(),
        });
    }
}

fn hall() -> Vec<FunctionInfo> {
    vec![
        output("heater", "Heating rod", Harm::Possible),
        output("pump", "", Harm::Unknown),
        output("lamp", "", Harm::Harmless),
        output("string", "", Harm::Harmless),
    ]
}

pub(crate) fn told_group(app: &mut App, members: &[&str]) {
    let members = members.iter().map(|name| Member::Thing(id_on(&HALL, name)));
    let known = KnownGroup {
        number: GARDEN,
        group: Group {
            name: "Garden".into(),
            members: members.collect(),
            tells: None,
            turned: vec![],
        },
        watched: evolos_protocol::Watched::New,
    };
    for (data, last) in in_parts(&known) {
        app.automation(AutomationEvent::Group { data, last });
    }
}

pub(crate) fn with(members: &[&str]) -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    told_device(&mut app, HALL, "Box in the hall", &hall());
    let other = [output("siren", "", Harm::Possible)];
    told_device(&mut app, ELSEWHERE, "Box in the cellar", &other);
    app.automation_connected();
    app.automation(AutomationEvent::Devices(DevicesState::Active));
    all_are(&mut app, false);
    told_group(&mut app, members);
    app.act(Action::OpenAutomation);
    app.view();
    app.take_effects();
    app
}

fn all_are(app: &mut App, on: bool) {
    let things = ["heater", "pump", "lamp", "string"].map(|name| id_on(&HALL, name));
    for id in things.into_iter().chain([id_on(&ELSEWHERE, "siren")]) {
        // Automation says that everything is harmless, which must not count.
        let thing = Thing {
            harm: Harm::Harmless,
            reported: Some(on),
            id,
            ..thing("")
        };
        app.automation(AutomationEvent::Thing(thing));
    }
}

/// What leaves for Automation, as number, name and direction.
pub(crate) fn wishes(app: &mut App) -> Vec<(u32, String, bool)> {
    let wishes = app.take_effects().into_iter().filter_map(|effect| {
        let Effect::Automation(AutomationRequest::Switch { id, thing, on }) = effect else {
            return None;
        };
        Some((id, thing.name, on))
    });
    wishes.collect()
}

fn agree(app: &mut App) {
    assert_eq!(app.question, Some(Question::Group));
    pass(app, 0);
    pass(app, 500);
    click(app, Action::Agree);
    assert_eq!(app.question, None);
}

fn wanted(number: u32, device: PublicKey, name: &str, on: bool) -> Wanted {
    Wanted {
        number,
        thing: id_on(&device, name),
        device,
        function: name.into(),
        on,
    }
}

/// The heater and the pump were agreed to. The heater is wanted first.
fn agreed() -> (App, u32) {
    let mut app = with(&["heater", "pump"]);
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    agree(&mut app);
    let first = wishes(&mut app);
    assert_eq!(first.len(), 1, "one question at a time: {first:?}");
    assert_eq!(first[0].1, "heater");
    let number = first[0].0;
    (app, number)
}

fn gets_its_own_card(app: &mut App) {
    assert_eq!(answers(app), [], "answered without a person");
    assert_eq!(app.question, Some(Question::Automation));
}

#[test]
fn one_yes_is_enough_for_all_on_the_card() {
    let (mut app, first) = agreed();
    ask(&mut app, wanted(1, HALL, "heater", true));
    assert_eq!((app.question, answers(&mut app)), (None, vec![(1, true)]));
    app.automation(AutomationEvent::Switched {
        id: first,
        on: true,
    });
    let second = wishes(&mut app);
    assert_eq!(second[0].1, "pump");
    ask(&mut app, wanted(2, HALL, "pump", true));
    assert_eq!((app.question, answers(&mut app)), (None, vec![(2, true)]));
    let id = second[0].0;
    app.automation(AutomationEvent::Switched { id, on: true });
    assert!(app.asked_by_automation.agreed.is_empty(), "the yes is over");
}

#[test]
fn the_card_names_each_thing_as_device_management_does() {
    let mut app = with(&["heater", "pump", "lamp"]);
    all_are(&mut app, true);
    app.change_thing(ThingChange::SwitchGroup(GARDEN, false));
    assert!(wishes(&mut app).is_empty(), "nobody has agreed yet");
    let all = texts(&mut app);
    let card = all.iter().position(|text| text.contains("Switch all of"));
    let card = all[card.unwrap_or_else(|| panic!("no card in {all:?}"))..].join(" ");
    for part in [
        "off?",
        "heater",
        "pump",
        "Box in the hall, Hall, Heating rod",
        "You said that these can do harm",
        "You have not said yet",
        "harmless ones",
    ] {
        assert!(card.contains(part), "{part} is missing in {card}");
    }
    assert!(!card.contains("lamp"), "{card}");
    assert!(!card.contains("what Automation says"), "{card}");
}

#[test]
fn a_harmless_group_needs_no_card() {
    let mut app = with(&["lamp", "string"]);
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    assert_eq!(app.question, None);
    let names: Vec<_> = wishes(&mut app).into_iter().map(|one| one.1).collect();
    assert_eq!(names, ["lamp", "string"]);
}

#[test]
fn a_no_switches_nothing_at_all() {
    for decline in [
        |app: &mut App| click(app, Action::Cancel),
        |app: &mut App| press(app, keys::ESCAPE),
        |app: &mut App| press(app, keys::ENTER),
    ] {
        let mut app = with(&["heater", "lamp"]);
        app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
        pass(&mut app, 0);
        pass(&mut app, 500);
        decline(&mut app);
        assert_eq!(app.question, None);
        assert!(wishes(&mut app).is_empty());
    }
}

#[test]
fn a_second_click_that_is_too_fast_does_not_agree() {
    let mut app = with(&["heater"]);
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    pass(&mut app, 0);
    pass(&mut app, 499);
    click(&mut app, Action::Agree);
    assert_eq!(app.question, Some(Question::Group));
    assert!(wishes(&mut app).is_empty());
}

#[test]
fn an_automation_that_asks_for_another_thing_gets_no_yes() {
    let (mut app, _) = agreed();
    // Nobody wanted the siren, so there is not even a card.
    ask(&mut app, wanted(1, ELSEWHERE, "siren", true));
    assert_eq!((app.question, answers(&mut app)), (None, vec![(1, false)]));
    // The same name on another device is another thing.
    let mut disguised = wanted(2, ELSEWHERE, "siren", true);
    disguised.thing = id_on(&HALL, "heater");
    ask(&mut app, disguised);
    gets_its_own_card(&mut app);
}

#[test]
fn nothing_gets_a_yes_twice() {
    let (mut app, _) = agreed();
    ask(&mut app, wanted(1, HALL, "heater", true));
    assert_eq!(answers(&mut app), [(1, true)]);
    ask(&mut app, wanted(2, HALL, "heater", true));
    assert_eq!(answers(&mut app), [(2, false)]);
}

#[test]
fn the_other_direction_gets_no_yes() {
    let (mut app, _) = agreed();
    ask(&mut app, wanted(1, HALL, "heater", false));
    assert_eq!(answers(&mut app), [(1, false)]);
}

/// Everything that stood on the card has to be the same when it counts.
#[test]
fn what_changed_since_the_card_gets_its_own() {
    let harm = |all: &mut Vec<FunctionInfo>| all[0].said.harm = Harm::Unknown;
    let about = |all: &mut Vec<FunctionInfo>| all[0].said.about = "Saw".into();
    for (name, change) in [
        ("Box in the hall", harm as fn(&mut Vec<FunctionInfo>)),
        ("Box in the hall", about),
        ("Box in the attic", |_| ()),
    ] {
        let (mut app, _) = agreed();
        let mut functions = hall();
        change(&mut functions);
        told_device(&mut app, HALL, name, &functions);
        app.take_effects();
        ask(&mut app, wanted(1, HALL, "heater", true));
        gets_its_own_card(&mut app);
    }
}

#[test]
fn what_comes_into_the_group_behind_the_card_is_not_switched() {
    let mut app = with(&["heater"]);
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    let key = app.key_of_group();
    told_group(&mut app, &["heater", "pump", "lamp"]);
    assert_eq!(app.key_of_group(), key, "the card stays as it is");
    agree(&mut app);
    let first = wishes(&mut app);
    assert_eq!(first.len(), 1);
    ask(&mut app, wanted(1, HALL, "heater", true));
    let id = first[0].0;
    app.automation(AutomationEvent::Switched { id, on: true });
    assert!(wishes(&mut app).is_empty());
}

#[test]
fn another_list_is_another_scene() {
    let mut seen = vec![];
    for (members, on) in [
        (&["heater"][..], true),
        (&["heater"], false),
        (&["heater", "pump"], true),
        (&["heater", "lamp"], true),
    ] {
        let mut app = with(members);
        all_are(&mut app, !on);
        app.change_thing(ThingChange::SwitchGroup(GARDEN, on));
        assert_eq!(app.question, Some(Question::Group));
        let key = app.key_of_group();
        assert!(!seen.contains(&key), "{members:?} {on}");
        seen.push(key);
    }
}

/// The heater took long, and the pump has already left.
#[test]
fn the_yes_ends_after_a_minute() {
    let (mut app, first) = agreed();
    ask(&mut app, wanted(1, HALL, "heater", true));
    assert_eq!(answers(&mut app), [(1, true)]);
    pass(&mut app, 59_000);
    app.automation(AutomationEvent::Switched {
        id: first,
        on: true,
    });
    assert_eq!(wishes(&mut app).len(), 1, "the pump");
    pass(&mut app, 1000);
    ask(&mut app, wanted(2, HALL, "pump", true));
    gets_its_own_card(&mut app);
}

/// Otherwise one card would follow the other.
#[test]
fn what_waits_longer_than_the_yes_is_not_switched() {
    let (mut app, first) = agreed();
    let rest = app.rest().expect("something ends by itself");
    assert!(rest <= Duration::from_secs(60), "{rest:?}");
    pass(&mut app, 60_000);
    app.automation(AutomationEvent::Switched {
        id: first,
        on: true,
    });
    assert!(wishes(&mut app).is_empty(), "the pump stays as it is");
}

#[test]
fn a_new_wish_for_one_of_them_ends_the_yes() {
    let device = |app: &mut App| {
        let function = evolos_actions::DeviceFunction {
            device: Some(HALL),
            name: evolos_actions::FunctionName::new("heater").unwrap(),
        };
        app.order(function, Some(false), false);
        app.take_effects();
    };
    // The numbers of the view: the heater was told first, the pump second.
    let heater = |app: &mut App| app.change_thing(ThingChange::Switch(1, false));
    let pump = |app: &mut App| app.change_thing(ThingChange::Switch(2, false));
    let ways: [fn(&mut App); 3] = [device, heater, pump];
    for (which, wish) in ways.into_iter().enumerate() {
        // Also if the heater was already switched, and only the pump is left.
        for is_done in [false, true] {
            let (mut app, first) = agreed();
            if is_done {
                ask(&mut app, wanted(1, HALL, "heater", true));
                assert_eq!(answers(&mut app), [(1, true)]);
                app.automation(AutomationEvent::Switched {
                    id: first,
                    on: true,
                });
                wishes(&mut app);
            }
            wish(&mut app);
            assert!(
                app.asked_by_automation.agreed.is_empty(),
                "{which} {is_done}"
            );
            for (number, name) in [(2, "heater"), (3, "pump")] {
                ask(&mut app, wanted(number, HALL, name, true));
                let answers = answers(&mut app);
                assert!(
                    !answers.contains(&(number, true)),
                    "{which} {is_done} {name}"
                );
            }
        }
    }
}

/// A no to one group says nothing about another one.
#[test]
fn another_group_leaves_the_first_one_alone() {
    let mut app = with(&["heater", "pump"]);
    let other = [output("siren", "", Harm::Possible)];
    told_device(&mut app, ELSEWHERE, "Box in the cellar", &other);
    let known = KnownGroup {
        number: GARDEN + 1,
        group: Group {
            name: "Cellar".into(),
            members: vec![Member::Thing(id_on(&ELSEWHERE, "siren"))],
            tells: None,
            turned: vec![],
        },
        watched: evolos_protocol::Watched::New,
    };
    for (data, last) in in_parts(&known) {
        app.automation(AutomationEvent::Group { data, last });
    }
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    agree(&mut app);
    app.change_thing(ThingChange::SwitchGroup(GARDEN + 1, true));
    assert_eq!(app.question, Some(Question::Group));
    // The card of the second one is open while the first one goes on.
    let first = wishes(&mut app);
    ask(&mut app, wanted(1, HALL, "heater", true));
    assert_eq!(answers(&mut app), [(1, true)]);
    click(&mut app, Action::Cancel);
    let id = first[0].0;
    app.automation(AutomationEvent::Switched { id, on: true });
    assert_eq!(wishes(&mut app)[0].1, "pump");
    ask(&mut app, wanted(2, HALL, "pump", true));
    assert_eq!((app.question, answers(&mut app)), (None, vec![(2, true)]));
}

#[test]
fn whatever_breaks_ends_the_yes_and_the_card() {
    let ends: [fn(&mut App); 5] = [
        |app| app.automation_lost(),
        |app| app.automation_connected(),
        |app| app.devices_lost(),
        |app| app.device(DevicesEvent::Removed(HALL)),
        |app| app.new_chat(),
    ];
    for (which, end) in ends.into_iter().enumerate() {
        let (mut app, _) = agreed();
        end(&mut app);
        assert!(app.asked_by_automation.agreed.is_empty(), "{which}");
        ask(&mut app, wanted(1, HALL, "heater", true));
        assert_ne!(answers(&mut app), [(1, true)], "{which}");

        let mut app = with(&["heater"]);
        app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
        end(&mut app);
        pass(&mut app, 1000);
        assert_eq!(app.question, None, "{which}");
        assert!(wishes(&mut app).is_empty(), "{which}");
    }
}

#[test]
fn a_no_on_a_card_of_its_own_ends_the_group() {
    let (mut app, first) = agreed();
    let mut functions = hall();
    functions[0].said.about = "Saw".into();
    told_device(&mut app, HALL, "Box in the hall", &functions);
    ask(&mut app, wanted(1, HALL, "heater", true));
    gets_its_own_card(&mut app);
    click(&mut app, Action::Cancel);
    app.take_effects();
    let problem = evolos_protocol::ControlProblem::Refused;
    app.automation(AutomationEvent::Failed { id: first, problem });
    assert!(wishes(&mut app).is_empty(), "the pump stays as it is");
}

/// All of them are there, however many. The button that agrees comes last.
#[test]
fn a_long_list_can_be_scrolled_to_its_end() {
    let names: Vec<_> = (0..40).map(|number| format!("saw {number}")).collect();
    let mut app = with(&["heater"]);
    let functions = names.iter().map(|name| output(name, "", Harm::Possible));
    told_device(&mut app, HALL, "Workshop", &functions.collect::<Vec<_>>());
    for name in &names {
        let id = id_on(&HALL, name);
        app.automation(AutomationEvent::Thing(Thing { id, ..thing("") }));
    }
    told_group(
        &mut app,
        &names.iter().map(|name| &name[..]).collect::<Vec<_>>(),
    );
    app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
    pass(&mut app, 0);
    let is_there = |app: &App| app.hits.iter().any(|hit| hit.1 == Action::Agree);
    assert!(!is_there(&app), "the way there leads past the list");
    let mut seen = texts(&mut app);
    for _ in 0..200 {
        app.window(evolos_protocol::WindowEvent::Wheel(-1));
        seen.extend(texts(&mut app));
    }
    assert!(is_there(&app));
    for name in &names {
        assert!(seen.iter().any(|text| text == name), "{name}");
    }
    assert_eq!(app.view, View::Automation);
}
