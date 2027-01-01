//! The page "Wi-Fi" of the devices together with the keys: what leaves the chat for a yes,
//! and what never does.

use evolos_device::{PublicKey, Rights};
use evolos_devices_view::{Action as Change, WifiAct};
use evolos_protocol::{
    DeviceInfo, DeviceWifi, DevicesEvent, DevicesRequest, End, ForDevices, Hand, KeysEvent,
    KeysRequest, KeysState, Missed, MoveState, RemoteSession, Safety, Tag, What, WifiName,
    WifiRule, WindowEvent, WindowRequest, keys,
};
use evolos_setup::{Effect as Request, Marked};
use std::{format, string::String, time::Duration, vec, vec::Vec};

use crate::{
    app::{App, Effect, Question, View, tests::*},
    arriving::tests::{
        assert_says, assert_silent, joined, ready_for, sent, settle, tell_keys, texts,
        wanted_from_keys,
    },
    automation::tests::pass,
    devices::tests::info,
};

pub(super) const BALCONY: PublicKey = PublicKey([1; 32]);
pub(super) const HALL: PublicKey = PublicKey([2; 32]);
pub(super) const CELLAR: PublicKey = PublicKey([3; 32]);
const PASSWORD: &str = "sevengreenboats";

pub(super) fn tag(text: &str) -> Tag {
    let (group, value) = text.split_once(": ").unwrap();
    Tag {
        group: Some(group.into()),
        value: value.into(),
    }
}

pub(super) fn device(app: &mut App, key: PublicKey, name: &str, tags: &[&str]) {
    app.device(DevicesEvent::Device(DeviceInfo {
        firmware: "0.9.1".into(),
        rights: Rights::ALL,
        tags: tags.iter().map(|text| tag(text)).collect(),
        ..info(key, name)
    }));
}

pub(super) fn is_in(app: &mut App, device: PublicKey, network: &str, state: MoveState) {
    app.device(DevicesEvent::DeviceWifi(DeviceWifi {
        device,
        has: Some(WifiName(network.into())),
        state,
    }));
}

pub(super) fn rules(app: &mut App, all: &[(&str, &str)]) {
    let rule = |(place, network): &(&str, &str)| WifiRule {
        place: (!place.is_empty()).then(|| tag(place)),
        network: WifiName(String::from(*network)),
    };
    app.device(DevicesEvent::WifiRules {
        first: true,
        rules: all.iter().map(rule).collect(),
        last: true,
    });
}

/// Three devices in the Wi-Fi "Home", and no rule yet.
pub(super) fn house(networks: &[&str], state: KeysState) -> App {
    let mut app = ready_for(networks, state);
    for (key, name) in [(BALCONY, "Balcony"), (HALL, "Hall"), (CELLAR, "Cellar")] {
        device(&mut app, key, name, &[]);
        is_in(&mut app, key, "Home", MoveState::Still);
    }
    rules(&mut app, &[]);
    settle(&mut app);
    app.take_effects();
    app
}

fn wifi(act: WifiAct) -> Change {
    Change::Wifi(act)
}

/// The page is open, and all devices should be in this Wi-Fi.
fn at_page(networks: &[&str], state: KeysState, rule: &str) -> App {
    let mut app = house(networks, state);
    rules(&mut app, &[("", rule)]);
    app.window(WindowEvent::Surface {
        width: 1366,
        height: 2000,
    });
    app.show_devices("");
    app.change_device(wifi(WifiAct::Open));
    settle(&mut app);
    app
}

/// Where a button of the view is.
#[track_caller]
fn place_of(app: &mut App, change: Change) -> (u32, u32) {
    app.view();
    let hit = app.devices.hits().iter().rfind(|hit| hit.1 == change);
    let area = hit.unwrap_or_else(|| panic!("{change:?} is not there")).0;
    let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
    (x as u32, y as u32)
}

#[track_caller]
fn hit(app: &mut App, change: Change) {
    let (x, y) = place_of(app, change);
    for pressed in [false, true, false] {
        app.window(WindowEvent::Pointer { x, y, pressed });
    }
    app.view();
}

/// Whether the button that agrees is there and works.
fn can_agree(app: &mut App) -> bool {
    app.view();
    app.devices.hits().iter().any(|hit| hit.1 == Change::Agree)
}

const MOVE: Change = Change::Wifi(WifiAct::Move(None));

/// The numbers of the wishes to move, and whom they name.
#[track_caller]
fn moves(app: &mut App) -> (u32, Vec<PublicKey>) {
    match &sent(app)[..] {
        [
            Effect::Devices(DevicesRequest::Move {
                id,
                devices,
                last: true,
                ..
            }),
        ] => (*id, devices.clone()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_yes_asks_the_keys_first_and_then_moves_exactly_the_named_devices() {
    let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
    assert_says(&mut app, "All devices: Harbour");
    hit(&mut app, MOVE);
    assert_says(&mut app, "Balcony, Cellar, Hall");
    assert_eq!(sent(&mut app), [], "nobody has agreed");
    settle(&mut app);
    // It comes while the dialog is open, so the dialog does not name it.
    device(&mut app, PublicKey([4; 32]), "Porch", &[]);
    is_in(&mut app, PublicKey([4; 32]), "Home", MoveState::Still);
    settle(&mut app);
    hit(&mut app, Change::Agree);
    let (id, name, password) = wanted_from_keys(&mut app);
    assert_eq!((name.as_str(), password), ("Harbour", None));
    app.keys(KeysEvent::Let {
        id: id + 1,
        is_let: true,
    });
    assert_eq!(sent(&mut app), [], "that was another question");
    app.keys(KeysEvent::Let { id, is_let: true });
    let (id, devices) = moves(&mut app);
    assert_eq!(devices, [BALCONY, CELLAR, HALL]);
    app.device(DevicesEvent::Done { id });
    settle(&mut app);
    assert_eq!(app.devices.wifi_question(), None);
}

/// The button that agrees must not come below a finger that already clicks.
#[test]
fn what_a_person_does_too_early_means_nothing() {
    let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
    hit(&mut app, MOVE);
    let question = app.devices.wifi_question();
    assert!(question.is_some());
    for early in [0, 400] {
        pass(&mut app, early);
        hit(&mut app, Change::Agree);
        for usage in [
            keys::TAB,
            keys::ENTER,
            keys::RIGHT,
            keys::ENTER,
            keys::ESCAPE,
        ] {
            press(&mut app, usage);
        }
        assert_eq!(app.devices.wifi_question(), question);
        assert_eq!(app.devices.focus(), Some(Change::Cancel));
        assert_eq!(sent(&mut app), []);
    }
    pass(&mut app, 600);
    // Whoever only presses Enter declines.
    press(&mut app, keys::ENTER);
    assert_eq!(
        (app.devices.wifi_question(), sent(&mut app)),
        (None, vec![])
    );

    // A picture that is on no screen yet was seen by nobody.
    hit(&mut app, MOVE);
    app.tick(app.now + Duration::from_secs(5));
    app.view();
    app.change_device(Change::Agree);
    assert_eq!(sent(&mut app), []);
    settle(&mut app);
    // A slow program counts what happened while it was busy.
    app.set_late(Duration::from_secs(2));
    app.change_device(Change::Agree);
    assert_eq!(sent(&mut app), []);
    app.set_late(Duration::ZERO);
    app.change_device(Change::Agree);
    assert_eq!(sent(&mut app).len(), 1);
}

/// A click that began before the dialog said something else means nothing either.
#[test]
fn another_text_begins_the_time_again() {
    let mut app = at_page(&["Garage", "Harbour"], KeysState::Open, "Harbour");
    hit(&mut app, wifi(WifiAct::Change(None)));
    settle(&mut app);
    tell_keys(&mut app, &["Attic", "Garage", "Harbour"], KeysState::Open);
    app.view();
    hit(&mut app, wifi(WifiAct::Choose(0)));
    assert_says(&mut app, "Which Wi-Fi for all devices?");
    settle(&mut app);
    hit(&mut app, wifi(WifiAct::Choose(0)));
    assert_says(&mut app, "Move 3 devices to \"Attic\"?");
    assert_eq!(sent(&mut app), []);
}

#[test]
fn closed_keys_open_in_the_dialog() {
    let mut app = at_page(&[], KeysState::Locked, "Harbour");
    hit(&mut app, MOVE);
    assert_says(&mut app, "Open your keys");
    write(&mut app, "correct horse");
    assert_silent(&mut app, "correct horse");
    settle(&mut app);
    press(&mut app, keys::ENTER);
    let open = KeysRequest::Open("correct horse".into());
    assert_eq!(sent(&mut app), [Effect::Setup(Request::Keys(open))]);
    app.keys(KeysEvent::WrongPassphrase);
    app.keys(KeysEvent::State(KeysState::Locked));
    settle(&mut app);
    assert_says(
        &mut app,
        "That passphrase does not open your keys. Try again.",
    );
    write(&mut app, "correct horses");
    press(&mut app, keys::ENTER);
    assert_eq!(sent(&mut app).len(), 1);
    tell_keys(&mut app, &["Harbour"], KeysState::Open);
    settle(&mut app);
    assert_says(&mut app, "Move 3 devices to \"Harbour\"?");
    assert_eq!(sent(&mut app), [], "to open the keys is no yes");
    hit(&mut app, Change::Agree);
    let (_, name, _) = wanted_from_keys(&mut app);
    assert_eq!(name, "Harbour");
}

/// Somebody opens the keys elsewhere while a person still writes here. The rest of the
/// passphrase ends up nowhere.
#[test]
fn letters_of_a_secret_stay_out_of_what_comes_next() {
    let mut app = at_page(&[], KeysState::Locked, "Harbour");
    hit(&mut app, MOVE);
    settle(&mut app);
    write(&mut app, "correct");
    tell_keys(&mut app, &["Harbour"], KeysState::Open);
    write(&mut app, " horse\n");
    assert_eq!(sent(&mut app), []);
    assert!(app.devices.wifi_question().is_some());
    assert_eq!(app.editor.text(), "");

    let mut app = at_page(&[], KeysState::Locked, "Harbour");
    hit(&mut app, MOVE);
    settle(&mut app);
    write(&mut app, "correct");
    app.devices_lost();
    write(&mut app, " horse\n");
    assert_eq!(app.editor.text(), "");
    assert!(app.messages.is_empty() && !texts(&mut app).contains("horse"));
}

#[test]
fn without_a_file_the_password_goes_to_the_keys_once() {
    let mut app = at_page(&[], KeysState::NoFile, "Harbour");
    hit(&mut app, MOVE);
    assert_says(&mut app, "until you switch this PC off");
    settle(&mut app);
    write(&mut app, PASSWORD);
    assert_silent(&mut app, PASSWORD);
    let sight = app.sight();
    assert!(!sight.contains(PASSWORD) && !sight.contains("Harbour"));
    press(&mut app, keys::ENTER);
    settle(&mut app);
    assert_eq!(sent(&mut app), [], "nobody has agreed");
    assert_says(&mut app, "Move 3 devices to \"Harbour\"?");
    hit(&mut app, Change::Agree);
    let (id, name, password) = wanted_from_keys(&mut app);
    assert_eq!(name, "Harbour");
    assert_eq!(password.as_deref(), Some(PASSWORD));
    app.keys(KeysEvent::Let { id, is_let: true });
    let effects = sent(&mut app);
    let printed = format!("{effects:?}");
    assert!(!printed.contains(PASSWORD) && !printed.contains("Harbour"));
    assert_eq!(effects.len(), 1);
}

#[test]
fn keys_that_say_no_or_nothing_move_nobody() {
    let agreed = || {
        let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
        hit(&mut app, MOVE);
        settle(&mut app);
        hit(&mut app, Change::Agree);
        let (id, ..) = wanted_from_keys(&mut app);
        (app, id)
    };
    let (mut app, id) = agreed();
    app.keys(KeysEvent::Let { id, is_let: false });
    settle(&mut app);
    assert_says(&mut app, "EvolOS does not know the password");
    assert_eq!(sent(&mut app), []);
    app.keys(KeysEvent::Let { id, is_let: true });
    assert_eq!(sent(&mut app), [], "one answer to one question");

    let (mut app, id) = agreed();
    app.keys_lost();
    settle(&mut app);
    assert_says(&mut app, "EvolOS got no answer about the password.");
    app.keys(KeysEvent::Let { id, is_let: true });
    assert_eq!(sent(&mut app), [], "the new keys were never asked");

    let (mut app, id) = agreed();
    pass(&mut app, 61_000);
    assert_says(&mut app, "EvolOS got no answer about the password.");
    app.keys(KeysEvent::Let { id, is_let: true });
    assert_eq!(sent(&mut app), [], "the person has read something else");
}

#[test]
fn a_wifi_that_only_new_devices_can_join_is_not_offered() {
    let mut app = at_page(&["Home", "Harbour"], KeysState::Open, "Home");
    app.wifi(joined("Harbour", ForDevices::OnlyWpa3, Safety::Wpa3));
    hit(&mut app, wifi(WifiAct::Change(None)));
    settle(&mut app);
    let shown = texts(&mut app);
    let dialog = shown.split("Which Wi-Fi for all devices?").nth(1).unwrap();
    assert!(!dialog.contains("Harbour"), "{dialog}");
}

#[test]
fn no_model_reads_the_names_on_the_page() {
    let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
    let there = wifi(WifiAct::Filter(None, false));
    let steps: [&[Change]; 4] = [&[], &[MOVE], &[wifi(WifiAct::Change(None))], &[there]];
    for changes in steps {
        for &change in changes {
            settle(&mut app);
            app.change_device(change);
        }
        settle(&mut app);
        assert_says(&mut app, "Harbour");
        let sight = app.sight();
        assert!(!sight.is_empty(), "{changes:?}");
        assert!(
            !sight.contains("Harbour") && !sight.contains("Home"),
            "{sight}"
        );
        assert_says(&mut app, "Harbour");
        if app.devices.wifi_question().is_some() {
            app.change_device(Change::Cancel);
        }
    }
}

/// The other computer counts the time itself, but it answers only what it still sees.
#[test]
fn somebody_at_another_computer_answers_what_they_saw() {
    let mut app = at_page(&["Garage", "Harbour"], KeysState::Open, "Harbour");
    app.setup.network = vec![crate::wish::tests::online()];
    let DevicesEvent::Unit(Some(mut unit)) = crate::afar::tests::unit() else {
        unreachable!();
    };
    for one in &mut unit.managers {
        one.is_active = one.is_me;
    }
    app.device(DevicesEvent::Unit(Some(unit)));
    app.device(DevicesEvent::Session(RemoteSession {
        with: "Study".into(),
        what: What::Operate,
        layout: "us".into(),
        end: None,
    }));
    settle(&mut app);
    let far = |app: &mut App, scene, (x, y), pressed| {
        app.window(WindowEvent::Far {
            count: 3,
            scene,
            moved: false,
            hand: Hand::Pointer { x, y, pressed },
        });
        match app.take_took() {
            Some(WindowRequest::Took { missed, .. }) => missed,
            other => panic!("{other:?}"),
        }
    };
    let place = place_of(&mut app, MOVE);
    let scene = app.scene_now().number;
    // The rule is another one now, so the same button means another Wi-Fi.
    rules(&mut app, &[("", "Garage")]);
    app.view();
    assert_eq!(far(&mut app, scene, place, true), Some(Missed::Click));
    far(&mut app, scene, place, false);
    assert_eq!(app.devices.wifi_question(), None);
    app.view();
    let scene = app.scene_now().number;
    assert_eq!(far(&mut app, scene, place, true), None);
    assert_eq!(far(&mut app, scene, place, false), None);
    assert!(app.devices.wifi_question().is_some());
    // The list of the dialog is another one, although it looks the same.
    settle(&mut app);
    let place = place_of(&mut app, Change::Agree);
    let old = app.scene_now().number;
    assert_eq!(far(&mut app, scene, place, true), Some(Missed::Click));
    far(&mut app, scene, place, false);
    assert_eq!(far(&mut app, old, place, true), None);
    assert_eq!(far(&mut app, old, place, false), None);
    assert_eq!(wanted_from_keys(&mut app).1, "Garage");
}

#[test]
fn no_card_covers_a_dialog_of_the_page_and_no_update_ends_it() {
    let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
    hit(&mut app, MOVE);
    crate::arriving::tests::meets(&mut app, crate::arriving::tests::thermometer(1));
    assert_eq!(app.question, None);
    app.change_device(Change::Cancel);
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device));
}

#[test]
fn it_works_on_every_screen_with_the_keyboard_alone() {
    for size in [(3840, 2160), (1920, 1080), (800, 600), (320, 200)] {
        let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
        for number in 10..200 {
            let key = PublicKey([number; 32]);
            device(&mut app, key, &format!("Lamp {number}"), &[]);
            is_in(&mut app, key, "Home", MoveState::Still);
        }
        app.window(WindowEvent::Surface {
            width: size.0,
            height: size.1,
        });
        settle(&mut app);
        let reach = |app: &mut App, change: Change| {
            for _ in 0..40 {
                if app.devices.focus() == Some(change) && app.focus.is_none() {
                    return;
                }
                press(app, keys::TAB);
            }
            panic!("{change:?} is never reached at {size:?}");
        };
        reach(&mut app, MOVE);
        press(&mut app, keys::ENTER);
        settle(&mut app);
        assert_eq!(app.devices.focus(), Some(Change::Cancel));
        reach(&mut app, Change::Agree);
        let (x, y) = place_of(&mut app, Change::Agree);
        assert!(x < size.0 && y < size.1, "{size:?}");
        press(&mut app, keys::ENTER);
        let (id, ..) = wanted_from_keys(&mut app);
        app.keys(KeysEvent::Let { id, is_let: true });
        let moved: usize = sent(&mut app)
            .iter()
            .map(|effect| match effect {
                Effect::Devices(DevicesRequest::Move { devices, .. }) => devices.len(),
                other => panic!("{other:?}"),
            })
            .sum();
        assert_eq!(moved, 193);
    }
}

#[test]
fn escape_leads_back_step_by_step() {
    let mut app = at_page(&["Harbour"], KeysState::Open, "Harbour");
    hit(&mut app, MOVE);
    settle(&mut app);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.devices.wifi_question(), None);
    assert_says(&mut app, "Wi-Fi of your devices");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Devices);
    assert!(!can_agree(&mut app));
    assert_silent(&mut app, "Wi-Fi of your devices");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    assert_eq!(sent(&mut app), []);
}

/// Without the mouse, and without a model. Nothing leaves the chat before a yes.
#[test]
fn a_sentence_opens_the_page_or_its_dialogs() {
    for (text, shown) in [
        ("Wi-Fi of my devices", "Wi-Fi of your devices"),
        ("Change the Wi-Fi of the devices", "Harbour"),
        ("Tag all devices", "Tag 3 devices"),
    ] {
        let mut app = house(&["Home", "Harbour"], KeysState::Open);
        app.show(View::Chat);
        enter(&mut app, text);
        assert_eq!(app.view, View::Devices, "{text}");
        assert_says(&mut app, shown);
        assert_eq!(app.hint, None, "{text}");
        assert_eq!(sent(&mut app), [], "{text}");
    }
    // The page is open, so that somebody can choose there.
    let mut app = house(&["Home"], KeysState::Open);
    rules(&mut app, &[("", "Home"), ("Room: Garage", "Garage")]);
    app.show(View::Chat);
    enter(&mut app, "Remove the Wi-Fi of the devices");
    assert_says(&mut app, "Another Wi-Fi for a group");
    let hint = app.hint.as_ref().map(|hint| hint.0.as_str());
    assert!(hint.is_some_and(|hint| hint.contains("several Wi-Fi networks")));
}

/// What a model wrote stands in the dialog, and nothing of it happens before a yes.
#[test]
fn a_model_fills_in_the_dialog_that_it_opens() {
    let called = |app: &mut App, name: &str, arguments: &str| {
        app.model(ready(1));
        app.show(View::Chat);
        let answer = format!(r#"{{"name": "{name}", "arguments": {arguments}}}"#);
        exchange(app, "Please do that", &answer, End::Finished);
        assert_eq!(app.view, View::Devices, "{arguments}");
    };
    let mut app = house(&["Home", "Harbour"], KeysState::Open);
    let rename = r#"{"what": "rename_device", "name": "Balcony", "value": "Terrace"}"#;
    called(&mut app, "choose", rename);
    assert_says(&mut app, "Terrace");
    let all = r#"{"what": "change_devices_wifi", "value": "Harbour"}"#;
    called(&mut app, "do", all);
    app.view();
    assert!(can_agree(&mut app), "the next step asks for a yes");
    let changes = |one: &Effect| {
        matches!(
            one,
            Effect::Devices(
                DevicesRequest::Rename { .. }
                    | DevicesRequest::Move { .. }
                    | DevicesRequest::SetWifi { .. }
            )
        )
    };
    assert!(!sent(&mut app).iter().any(changes));

    // The next dialog knows nothing of it.
    let hall = r#"{"what": "rename_device", "name": "Hall"}"#;
    called(&mut app, "choose", hall);
    assert_silent(&mut app, "Terrace");
}
