//! The way from a wish to its yes, and what must never happen on it.

use evolos_actions::Layout;
use evolos_elements::font::Fonts;
use evolos_protocol::{
    DeskState, DeviceProblem, DevicesEvent, DevicesRequest, Key, KeysState, MAX_DEVICES,
    MOVED_PER_MESSAGE, MoveState, MoveStep, WifiName, keys,
};
use std::time::Duration;

use super::{
    Act, KeysWish, Networks,
    flow::Step,
    tests::{add, has, has_not, house, house_at, info, is_in, key, label, moving, rules, tag},
};
use crate::{
    Action, Devices, Field,
    state::Question,
    tests::{actions, write},
    unit_tests::{manager, with_managers},
    wifi_tests::texts,
};

const SIZE: (i32, i32) = (1366, 4000);
const PASSWORD: &str = "sevengreenboats";

fn act(view: &mut Devices, act: Act) {
    view.act(Action::Wifi(act));
}

fn step(view: &Devices) -> Option<Step> {
    match view.question {
        Some(Question::Wifi(step)) => Some(step),
        _ => None,
    }
}

fn press(view: &mut Devices, usage: u8) -> Option<Action> {
    let key = Key {
        usage,
        ..Key::default()
    };
    let action = view.key(&mut Fonts::new(), key, Layout::Us);
    if let Some(action) = action {
        view.act(action);
    }
    action
}

fn with_keys(view: &mut Devices, keys: KeysState, usable: &[&str]) {
    view.set_networks(Networks {
        usable: usable.iter().map(|name| String::from(*name)).collect(),
        mine: Some("Home".into()),
        keys,
        ..Networks::default()
    });
}

fn lets(network: &str, password: Option<&str>) -> Option<KeysWish> {
    Some(KeysWish::Let {
        network: WifiName(network.into()),
        password: password.map(String::from),
    })
}

/// The numbers of the wishes, and the devices that the service is told to move.
fn told(view: &mut Devices) -> (Vec<u32>, Vec<evolos_device::PublicKey>) {
    let (mut ids, mut moved) = (Vec::new(), Vec::new());
    for effect in view.take_effects() {
        match effect {
            DevicesRequest::SetWifi { id, .. } => ids.push(id),
            DevicesRequest::Move { id, devices, .. } => {
                ids.push(id);
                moved.extend(devices);
            }
            other => panic!("{other:?}"),
        }
    }
    ids.dedup();
    (ids, moved)
}

#[test]
fn a_new_wifi_for_all_needs_a_choice_and_a_yes() {
    let mut view = house();
    act(&mut view, Act::Open);
    act(&mut view, Act::Change(None));
    assert_eq!(step(&view), Some(Step::Network));
    let shown = texts(&mut view);
    assert!(shown.contains("Which Wi-Fi for all devices?") && shown.contains("Now"));
    // The one that counts already is no choice.
    let shown = actions(&mut view, SIZE);
    assert!(!shown.contains(&Action::Wifi(Act::Choose(0))));
    act(&mut view, Act::Choose(0));
    assert_eq!(step(&view), Some(Step::Network));
    act(&mut view, Act::Choose(2));
    assert_eq!(step(&view), Some(Step::Agree));
    let shown = texts(&mut view);
    for text in [
        "Move 3 devices to \"Harbour\"?",
        "Desk lamp, Hall light, Porch",
        "One goes first.",
        "you have to plug it in over USB once.",
        "Leave the old Wi-Fi on until all are there.",
        "This computer is in \"Home\".",
        "One device keeps the Wi-Fi of its other group.",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert_eq!(view.focus, Some(Action::Cancel), "Enter alone does nothing");
    assert_eq!((view.take_keys_wish(), view.take_effects()), (None, vec![]));

    view.act(Action::Agree);
    assert_eq!(view.take_effects(), [], "first the keys");
    assert_eq!(view.take_keys_wish(), lets("Harbour", None));
    view.act(Action::Agree);
    assert_eq!(view.take_keys_wish(), None, "only once");
    view.network_is_let(true);
    let effects = view.take_effects();
    let [
        DevicesRequest::SetWifi {
            id: rule,
            place: None,
            network: Some(network),
        },
        DevicesRequest::Move {
            id: moves, devices, ..
        },
    ] = &effects[..]
    else {
        panic!("{effects:?}");
    };
    assert_eq!(
        (&network.0[..], &devices[..]),
        ("Harbour", &[key(1), key(2), key(3)][..])
    );
    assert_ne!(rule, moves);
    assert!(view.event(DevicesEvent::Done { id: *rule }));
    assert!(view.question.is_some());
    assert!(view.event(DevicesEvent::Done { id: *moves }));
    assert_eq!(view.question, None);
    assert!(view.shows_networks(), "back on the page");
}

#[test]
fn cancel_and_escape_send_nothing() {
    for leave in [keys::ESCAPE, keys::ENTER] {
        let mut view = house();
        act(&mut view, Act::Open);
        act(&mut view, Act::Move(None));
        assert_eq!(step(&view), Some(Step::Agree));
        texts(&mut view);
        assert_eq!(press(&mut view, leave), Some(Action::Cancel));
        assert_eq!((view.question, view.take_keys_wish()), (None, None));
        assert_eq!(view.take_effects(), []);
        texts(&mut view);
        assert!(view.shows_networks());
    }
}

#[test]
fn whoever_closes_the_dialog_takes_the_yes_back_until_the_keys_answered() {
    let mut view = house();
    act(&mut view, Act::Move(None));
    view.act(Action::Agree);
    assert!(view.take_keys_wish().is_some());
    view.act(Action::Cancel);
    view.network_is_let(true);
    assert_eq!(view.take_effects(), []);
    // The next question does not take the old answer.
    act(&mut view, Act::Move(None));
    view.network_is_let(true);
    assert_eq!(view.take_effects(), []);
}

#[test]
fn only_the_devices_that_were_shown_move() {
    let mut view = house();
    act(&mut view, Act::Move(None));
    assert!(texts(&mut view).contains("Move Porch to \"Home\"?"));
    add(&mut view, 9, "Intruder", &[], "Old");
    assert!(texts(&mut view).contains("Move Porch to \"Home\"?"));
    view.act(Action::Agree);
    view.network_is_let(true);
    let (_, moved) = told(&mut view);
    assert_eq!(moved, [key(3)]);
}

#[test]
fn all_devices_are_named_and_all_are_told() {
    let mut view = Devices::default();
    for number in 0..MAX_DEVICES {
        add(&mut view, number, "", &[], "Old");
    }
    rules(&mut view, &[]);
    with_keys(&mut view, KeysState::Open, &["Home"]);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(0));
    let shown = texts(&mut view);
    let last = format!("Device {}", MAX_DEVICES - 1);
    assert!(
        shown.contains(&format!("Move {MAX_DEVICES} devices")),
        "{shown}"
    );
    assert!(shown.contains(&last));
    // The buttons are there without scrolling.
    view.view(&mut Fonts::new(), (800, 600));
    assert!(view.hits.iter().any(|(_, action)| *action == Action::Agree));
    view.act(Action::Agree);
    view.network_is_let(true);
    let effects = view.take_effects();
    assert_eq!(effects.len(), 1 + MAX_DEVICES.div_ceil(MOVED_PER_MESSAGE));
}

#[test]
fn a_rule_that_moves_nobody_needs_no_password() {
    let mut view = Devices::default();
    rules(&mut view, &[]);
    with_keys(&mut view, KeysState::Open, &["Home"]);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(0));
    let shown = texts(&mut view);
    assert!(shown.contains("Use \"Home\" for all devices?"), "{shown}");
    view.act(Action::Agree);
    assert_eq!(view.take_keys_wish(), None);
    let effects = view.take_effects();
    let [DevicesRequest::SetWifi { id, .. }] = &effects[..] else {
        panic!("{effects:?}");
    };
    view.event(DevicesEvent::Done { id: *id });
    assert_eq!(view.question, None);
}

#[test]
fn a_group_gets_a_wifi_of_its_own_and_loses_it_again() {
    let mut view = house();
    act(&mut view, Act::Open);
    act(&mut view, Act::AskGroup);
    let shown = texts(&mut view);
    assert!(
        shown.contains("Which group?") && shown.contains("1 device"),
        "{shown}"
    );
    let study = label(&mut view, "Room: Study");
    act(&mut view, Act::Group(study));
    assert!(texts(&mut view).contains("Which Wi-Fi for Room: Study?"));
    act(&mut view, Act::Choose(2));
    assert!(texts(&mut view).contains("Move Desk lamp to \"Harbour\"?"));
    view.act(Action::Agree);
    view.network_is_let(true);
    let effects = view.take_effects();
    assert!(matches!(
        &effects[0],
        DevicesRequest::SetWifi { place: Some(place), .. } if place.is_like(&tag("Room: Study"))
    ));
    view.act(Action::Cancel);

    let garage = label(&mut view, "Room: Garage");
    act(&mut view, Act::Remove(Some(garage)));
    let shown = texts(&mut view);
    assert!(
        shown.contains("Remove the Wi-Fi of Room: Garage?"),
        "{shown}"
    );
    assert!(
        shown.contains("These devices then belong to \"Home\""),
        "{shown}"
    );
    view.act(Action::Agree);
    let effects = view.take_effects();
    let [DevicesRequest::SetWifi { network: None, .. }] = &effects[..] else {
        panic!("nobody moves: {effects:?}");
    };
    assert_eq!(view.take_keys_wish(), None);
}

/// Without any rule, an older EvolOS can read the list of devices again.
#[test]
fn the_wifi_for_all_devices_can_go_as_well() {
    let mut view = house();
    act(&mut view, Act::Open);
    let remove = Action::Wifi(Act::Remove(None));
    assert!(actions(&mut view, SIZE).contains(&remove));
    view.act(remove);
    let shown = texts(&mut view);
    for text in [
        "Remove the Wi-Fi of all devices?",
        "These devices stay in the Wi-Fi in which they are.",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    view.act(Action::Agree);
    let effects = view.take_effects();
    let [
        DevicesRequest::SetWifi {
            place: None,
            network: None,
            ..
        },
    ] = &effects[..]
    else {
        panic!("nobody moves: {effects:?}");
    };
}

#[test]
fn without_a_group_the_dialog_says_how_to_make_one() {
    let mut view = Devices::default();
    add(&mut view, 1, "Porch", &[], "Home");
    rules(&mut view, &[("", "Home")]);
    act(&mut view, Act::AskGroup);
    let shown = texts(&mut view);
    assert!(
        shown.contains("A group is a tag, such as \"Room: Garage\"."),
        "{shown}"
    );
    assert!(shown.contains("Cancel"));
}

#[test]
fn closed_keys_open_on_the_way() {
    let mut view = house();
    with_keys(&mut view, KeysState::Locked, &[]);
    act(&mut view, Act::Move(None));
    assert_eq!(step(&view), Some(Step::Unlock));
    assert_eq!(view.focus, Some(Action::Write(Field::Passphrase)));
    texts(&mut view);
    assert!(!view.writes_secret());
    write(&mut view, Field::Passphrase, "correct horse");
    assert!(view.writes_secret());
    assert!(!texts(&mut view).contains("correct"));
    press(&mut view, keys::ENTER);
    let wish = view.take_keys_wish();
    assert!(!format!("{wish:?}").contains("correct"));
    assert_eq!(wish, Some(KeysWish::Open("correct horse".into())));
    assert!(!view.writes_secret(), "it stays nowhere");
    let networks = |keys, is_opening, is_wrong| Networks {
        keys,
        is_opening,
        is_wrong,
        ..Networks::default()
    };
    view.set_networks(networks(KeysState::Locked, true, false));
    assert!(texts(&mut view).contains("Opening your keys."));
    write(&mut view, Field::Passphrase, "x");
    view.act(Action::Save);
    assert_eq!(view.take_keys_wish(), None, "one after the other");
    view.set_networks(networks(KeysState::Locked, false, true));
    assert!(texts(&mut view).contains("That passphrase does not open your keys."));
    with_keys(&mut view, KeysState::Open, &["Home"]);
    assert_eq!(step(&view), Some(Step::Agree));
    assert_eq!(view.draft.passphrase.text(), "");
    assert_eq!(view.take_keys_wish(), None, "nobody agreed yet");
}

#[test]
fn a_wifi_that_nobody_knows_is_typed() {
    let mut view = house();
    with_keys(&mut view, KeysState::NoFile, &[]);
    act(&mut view, Act::Change(None));
    assert_eq!(step(&view), Some(Step::Type), "there is nothing to choose");
    assert_eq!(view.focus, Some(Action::Write(Field::Network)));
    assert!(texts(&mut view).contains("until you switch this PC off"));
    write(&mut view, Field::Network, "Barn");
    let enter = keys::ENTER;
    press(&mut view, enter);
    assert_eq!(view.focus, Some(Action::Write(Field::Password)));
    press(&mut view, enter);
    assert!(texts(&mut view).contains("Type the password, too."));
    write(&mut view, Field::Password, "short");
    press(&mut view, enter);
    assert!(texts(&mut view).contains("8 to 63"));
    view.draft.password.set(PASSWORD);
    press(&mut view, enter);
    assert_eq!(step(&view), Some(Step::Agree));
    assert!(!texts(&mut view).contains(PASSWORD));
    view.act(Action::Agree);
    let wish = view.take_keys_wish();
    assert!(!format!("{wish:?}").contains(PASSWORD) && !format!("{wish:?}").contains("Barn"));
    assert_eq!(wish, lets("Barn", Some(PASSWORD)));
    view.network_is_let(true);
    assert!(view.draft.password.is_blank());
    let effects = format!("{:?}", view.take_effects());
    assert!(
        !effects.contains(PASSWORD) && !effects.contains("Barn"),
        "{effects}"
    );
}

#[test]
fn a_new_password_for_the_same_name_is_not_sent() {
    let mut view = house();
    with_keys(&mut view, KeysState::NoFile, &[]);
    act(&mut view, Act::Change(None));
    write(&mut view, Field::Network, "Home");
    view.draft.password.set(PASSWORD);
    view.act(Action::Save);
    assert_eq!(step(&view), Some(Step::Type));
    let shown = texts(&mut view);
    assert!(shown.contains("plug each device in once"), "{shown}");
    assert_eq!((view.take_keys_wish(), view.take_effects()), (None, vec![]));
}

#[test]
fn a_network_that_devices_cannot_join_is_refused() {
    let mut view = house();
    view.set_networks(Networks {
        only_wpa3: vec!["Modern".into()],
        joining: Some("Guest".into()),
        ..Networks::default()
    });
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Type);
    for (name, text) in [
        ("Modern", "allows only WPA3"),
        ("Guest", "is joining \"Guest\""),
    ] {
        view.draft.network.set(name);
        view.draft.password.set(PASSWORD);
        view.act(Action::Save);
        assert_eq!(step(&view), Some(Step::Type));
        let shown = texts(&mut view);
        assert!(shown.contains(text), "{shown}");
    }
}

/// It could be the name that another manager sees in place of the real one.
#[test]
fn a_name_that_cannot_be_seen_is_refused() {
    let mut view = house();
    let hidden = "Harbour\u{200b}";
    with_keys(&mut view, KeysState::Open, &["Home", hidden]);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(1));
    let shown = texts(&mut view);
    assert!(shown.contains("which nobody can see."), "{shown}");
    assert!(!actions(&mut view, SIZE).contains(&Action::Agree));
}

/// As long as no firmware can do it, that is what everybody sees.
#[test]
fn devices_that_would_have_to_move_and_cannot_are_not_forgotten() {
    let mut view = Devices::default();
    for (number, name) in [(1, "Pump"), (2, "Fan")] {
        let mut old = info(number, name, &[]);
        old.firmware = "0.9.0".into();
        view.event(DevicesEvent::Device(old));
        is_in(&mut view, number, "Meadow", MoveState::Still);
    }
    rules(&mut view, &[]);
    with_keys(&mut view, KeysState::Open, &["Home"]);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(0));
    let shown = texts(&mut view);
    for text in [
        "Use \"Home\" for all devices?",
        "No device can move there yet.",
        "These stay where they are until they have newer firmware, see their pages: Fan, Pump.",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert!(!shown.contains("has to move"), "{shown}");
}

#[test]
fn keys_that_do_not_know_it_ask_for_the_password() {
    for (state, next) in [
        (KeysState::Open, Step::Type),
        (KeysState::Locked, Step::Unlock),
    ] {
        let mut view = house();
        with_keys(&mut view, state, &["Home"]);
        act(&mut view, Act::Move(None));
        view.act(Action::Agree);
        view.network_is_let(false);
        assert_eq!(step(&view), Some(next));
        assert_eq!(view.take_effects(), [], "neither a rule nor a move");
    }
}

#[test]
fn silent_keys_end_the_waiting_and_not_the_wish() {
    let mut view = house();
    act(&mut view, Act::Move(None));
    view.act(Action::Agree);
    view.take_keys_wish();
    view.tick(Duration::from_secs(59));
    assert!(texts(&mut view).contains("Starting"));
    view.tick(Duration::from_secs(60));
    assert!(texts(&mut view).contains("EvolOS got no answer about the password."));
    view.act(Action::Agree);
    assert!(view.take_keys_wish().is_some());
    view.keys_lost();
    assert!(texts(&mut view).contains("EvolOS got no answer about the password."));
    view.network_is_let(true);
    assert_eq!(view.take_effects(), [], "too late");
}

#[test]
fn a_refused_rule_says_why_and_keeps_the_dialog() {
    let mut view = house();
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(2));
    view.act(Action::Agree);
    view.network_is_let(true);
    let (ids, _) = told(&mut view);
    let failed = |id, problem| DevicesEvent::Failed { id, problem };
    assert!(view.event(failed(ids[0], DeviceProblem::TooManyRules)));
    // The move has nothing better to say.
    view.event(failed(ids[1], DeviceProblem::NothingToMove));
    let shown = texts(&mut view);
    assert!(
        shown.contains("There is no room for another Wi-Fi."),
        "{shown}"
    );
    assert!(
        !shown.contains("The groups or their Wi-Fi changed"),
        "{shown}"
    );
    assert_eq!(step(&view), Some(Step::Agree));
}

#[test]
fn another_move_has_to_end_first() {
    let mut view = house();
    moving(&mut view, "Garage", 0, 5, MoveStep::Waits);
    act(&mut view, Act::Move(None));
    assert!(texts(&mut view).contains("Wait for them, or stop it first."));
    assert!(!actions(&mut view, SIZE).contains(&Action::Agree));
    view.act(Action::Agree);
    assert_eq!(view.take_keys_wish(), None);
}

#[test]
fn a_tag_moves_nobody_but_asks_once() {
    let mut view = house();
    view.act(Action::Open(key(3)));
    view.act(Action::EditTags);
    view.tags.set("Room: Garage");
    view.act(Action::SaveTags);
    let effects = view.take_effects();
    let is_tag = |one: &DevicesRequest| matches!(one, DevicesRequest::Tag { .. });
    assert_eq!(effects.iter().filter(|one| is_tag(one)).count(), 1);
    assert!(
        !effects
            .iter()
            .any(|one| matches!(one, DevicesRequest::Move { .. }))
    );
    assert_eq!(view.take_keys_wish(), None);
    let shown = texts(&mut view);
    assert!(shown.contains("Move Porch to \"Garage\"?"), "{shown}");
    assert!(shown.contains("It is in \"Room: Garage\" now"), "{shown}");
    view.act(Action::Agree);
    assert_eq!(view.take_keys_wish(), lets("Garage", None));
    view.network_is_let(true);
    let effects = view.take_effects();
    let [DevicesRequest::Move { devices, .. }] = &effects[..] else {
        panic!("no rule changes: {effects:?}");
    };
    assert_eq!(devices, &[key(3)]);
}

#[test]
fn a_tag_without_a_wifi_of_its_own_asks_nothing() {
    for (number, tags) in [
        (3, "Room: Study"),
        (4, "Room: Garage, important"),
        (3, "important"),
    ] {
        let mut view = house();
        view.act(Action::Open(key(number)));
        view.act(Action::EditTags);
        view.tags.set(tags);
        view.act(Action::SaveTags);
        assert_eq!(view.question, None, "{tags}");
    }
    // It is in that Wi-Fi already.
    let mut view = house();
    is_in(&mut view, 3, "Garage", MoveState::Still);
    view.act(Action::Open(key(3)));
    view.act(Action::EditTags);
    view.tags.set("Room: Garage");
    view.act(Action::SaveTags);
    assert_eq!(view.question, None);
}

#[test]
fn a_tag_for_many_asks_about_those_that_are_new_in_the_group() {
    let mut view = house();
    view.act(Action::AskMore);
    view.tags.set("Room: Garage");
    view.act(Action::Agree);
    assert_eq!(view.take_effects().len(), 3);
    let shown = texts(&mut view);
    assert!(shown.contains("Move 3 devices to \"Garage\"?"), "{shown}");
    assert!(
        shown.contains("Desk lamp, Hall light, Porch Each"),
        "{shown}"
    );
}

#[test]
fn the_dialog_is_another_question_once_it_says_something_else() {
    let mut view = house();
    assert_eq!(view.wifi_question(), None);
    act(&mut view, Act::Change(None));
    let mut known = vec![view.wifi_question().unwrap()];
    let mut is_new = |view: &Devices, why: &str| {
        let key = view.wifi_question().expect("an open dialog");
        assert!(!known.contains(&key), "{why}");
        known.push(key);
    };
    act(&mut view, Act::Choose(2));
    is_new(&view, "the last question");
    let before = view.wifi_question();
    view.tick(Duration::from_secs(5));
    is_in(&mut view, 3, "Home", MoveState::Still);
    assert_eq!(view.wifi_question(), before, "it still says the same");
    view.act(Action::Agree);
    is_new(&view, "it waits");
    view.network_is_let(false);
    is_new(&view, "a password is missing");
    let before = view.wifi_question();
    write(&mut view, Field::Password, "x");
    assert_eq!(view.wifi_question(), before, "writing is no new question");
    view.act(Action::Save);
    is_new(&view, "it is too short");
}

#[test]
fn the_first_rule_of_a_unit_warns_about_old_computers() {
    let mut view = Devices::default();
    let managers = [manager(1, ""), manager(2, "Kitchen")];
    view.event(with_managers("Home", managers.into()));
    rules(&mut view, &[]);
    with_keys(&mut view, KeysState::Open, &["Home"]);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(0));
    let text = "Install the newest EvolOS on every computer of your unit first.";
    assert!(texts(&mut view).contains(text));
    let mut managers = [manager(1, ""), manager(2, "Kitchen")];
    (managers[0].is_active, managers[1].is_active) = (false, true);
    view.event(with_managers("Home", managers.into()));
    assert_eq!(view.question, None, "it asked for the password of this one");
    // The rule can be made here again as soon as the other one listens.
    view.event(DevicesEvent::Desk(DeskState::Open));
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(0));
    assert!(texts(&mut view).contains(text));
}

/// Its keys are not asked, and the devices stay until somebody moves them where the lines
/// to them are.
#[test]
fn another_computer_only_sets_the_rule() {
    for (keeper, sentence) in [
        (
            "Kitchen",
            "Porch stays where it is until somebody moves it on Kitchen.",
        ),
        (
            "",
            "Porch stays where it is until somebody moves it on the computer that keeps your list.",
        ),
    ] {
        for keys in [
            KeysState::Open,
            KeysState::Locked,
            KeysState::NoFile,
            KeysState::Unknown,
        ] {
            let mut view = house_at(keeper, DeskState::Open);
            for number in [1, 2] {
                is_in(&mut view, number, "Harbour", MoveState::Still);
            }
            with_keys(&mut view, keys, &["Harbour"]);
            act(&mut view, Act::Change(None));
            assert_eq!(step(&view), Some(Step::Network), "{keys:?}");
            let shown = texts(&mut view);
            // Also those that only the rules and the devices have.
            has(
                &shown,
                &["Harbour", "Garage", "Old", "For a Wi-Fi that is not here"],
            );
            for one in [Act::Type, Act::Unlock] {
                assert!(!actions(&mut view, SIZE).contains(&Action::Wifi(one)));
                act(&mut view, one);
                assert_eq!(step(&view), Some(Step::Network), "{one:?}");
            }
            act(&mut view, Act::Choose(0));
            assert_eq!(step(&view), Some(Step::Agree), "{keys:?}");
            let shown = texts(&mut view);
            let title = "Use \"Harbour\" for all devices?";
            has(&shown, &[title, "No device moves now.", sentence]);
            has_not(&shown, &["password", "Move it"]);
            view.act(Action::Agree);
            assert_eq!(view.take_keys_wish(), None, "nobody lets anything out");
            let (ids, moved) = told(&mut view);
            assert_eq!((ids.len(), moved.len()), (1, 0));
            view.event(DevicesEvent::Done { id: ids[0] });
            assert_eq!(view.question, None);
        }
    }
}

#[test]
fn a_new_tag_on_another_computer_asks_nothing() {
    let mut view = house_at("Kitchen", DeskState::Open);
    view.act(Action::Open(key(3)));
    view.act(Action::EditTags);
    write(&mut view, Field::Tags, "Room: Garage");
    view.act(Action::SaveTags);
    assert_eq!(view.question, None);
    assert_eq!(view.take_effects().len(), 1);
}

#[test]
fn a_dialog_about_a_wifi_survives_a_unit_and_a_short_silence() {
    let mut view = house_at("Kitchen", DeskState::Open);
    act(&mut view, Act::Change(None));
    act(&mut view, Act::Choose(2));
    let mut managers = [
        manager(1, "Kitchen"),
        manager(2, "Study"),
        manager(3, "Attic"),
    ];
    (managers[0].is_me, managers[1].is_me) = (false, true);
    view.event(with_managers("Home", managers.into()));
    view.event(DevicesEvent::Desk(DeskState::Asking));
    view.event(DevicesEvent::Desk(DeskState::Open));
    assert_eq!(step(&view), Some(Step::Agree));
    view.event(DevicesEvent::Desk(DeskState::Away));
    assert_eq!(view.question, None);
}

#[test]
fn a_lost_service_closes_the_dialog_with_everything_in_it() {
    let mut view = house();
    with_keys(&mut view, KeysState::NoFile, &[]);
    act(&mut view, Act::Change(None));
    view.draft.password.set(PASSWORD);
    view.lost();
    assert!(view.question.is_none() && view.wifi.wanted.is_none());
    assert!(view.draft.password.is_blank());
}

#[test]
fn every_dialog_fits_and_can_be_left() {
    let mut fonts = Fonts::new();
    for size in [(320, 200), (800, 600), (1920, 1080), (3840, 2160)] {
        let mut view = house();
        let garage = label(&mut view, "Room: Garage");
        for open in [
            Act::AskGroup,
            Act::Change(None),
            Act::Move(None),
            Act::Remove(Some(garage)),
        ] {
            act(&mut view, open);
            view.view(&mut fonts, size);
            let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
            assert!(stops.contains(&Action::Cancel), "{open:?} at {size:?}");
            for (area, action) in &view.hits {
                let fits = area.x >= 0 && area.right() <= size.0 && area.bottom() <= size.1;
                assert!(fits, "{action:?} at {size:?}");
            }
            view.act(Action::Cancel);
        }
    }
}
