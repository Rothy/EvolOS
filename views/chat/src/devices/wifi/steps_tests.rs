//! Every key of `tests/qemu/device_wifi.py`, in the same order. The other cells say what
//! they say there.

use evolos_device::{NetworkProblem, PublicKey};
use evolos_devices_view::{Action as Change, Field, Show, WifiAct};
use evolos_protocol::{
    DeviceKind, DevicesEvent, DevicesRequest, Key, KeysEvent, KeysState, MoveEnd, MoveState,
    MoveStep, Moving, WifiName, WindowEvent, keys,
};
use evolos_setup::Marked;
use std::{string::ToString, vec, vec::Vec};

use super::tests::{BALCONY, HALL, device, house, is_in, rules};
use crate::{
    app::{App, Effect, View, tests::*},
    arriving::tests::{assert_says, sent, settle, tell_keys, wanted_from_keys},
};

const NAME: &str = "Harbour";
const NEW_PASSWORD: &str = "sevenredboats";
const ROOM: &str = "Room: Garage";
const BOTH: [PublicKey; 2] = [BALCONY, HALL];

/// Presses a key like the scene, which waits for a reaction.
#[track_caller]
fn tap(app: &mut App, usage: u8) {
    let before = app.view();
    press(app, usage);
    assert!(app.view() != before, "nothing happens after {usage}");
}

/// What the scene calls it.
fn label(change: Change) -> &'static str {
    match change {
        Change::Back => "All devices",
        Change::EditTags => "Tags",
        Change::Agree => "Move",
        Change::Show(Show::All) => "All",
        Change::Show(Show::NeedsYou) => "Needs you",
        Change::Show(Show::Connected) => "Connected",
        Change::Show(Show::NotReached) => "Not reached",
        Change::Kind(None) => "Everything",
        Change::Kind(Some(DeviceKind::Computer)) => "Computers",
        Change::Kind(Some(_)) => "Microcontrollers",
        Change::AskFolders => "Folders",
        Change::AskTags => "Tags",
        Change::AskMore => "Add tags",
        Change::Wifi(act) => match act {
            WifiAct::Open => "Wi-Fi",
            WifiAct::Change(None) => "Choose a Wi-Fi",
            WifiAct::Change(_) => "Change",
            WifiAct::Remove(_) => "Remove",
            WifiAct::AskGroup => "Another Wi-Fi for a group",
            WifiAct::Group(_) => ROOM,
            WifiAct::Choose(0) => NAME,
            WifiAct::Filter(..) => "Show",
            WifiAct::Move(_) => "Move them",
            WifiAct::Retype(_) => "Type the password again",
            _ => "another button",
        },
        _ => "something else",
    }
}

/// Goes on with Tab, over all of these.
#[track_caller]
fn walk(app: &mut App, all: &[&str]) {
    go(app, all, false);
}

#[track_caller]
fn go(app: &mut App, all: &[&str], shift: bool) {
    let mut seen: Vec<&str> = vec![];
    // Says the whole way if it is another one.
    while seen.last() != all.last() && seen.len() < 20 {
        app.window(WindowEvent::Key(Key {
            usage: keys::TAB,
            shift,
            ..Key::default()
        }));
        app.view();
        seen.push(app.devices.focus().map_or("outside of the view", label));
    }
    assert_eq!(seen, all);
}

const TO_WIFI: [&str; 11] = [
    "All",
    "Needs you",
    "Connected",
    "Not reached",
    "Everything",
    "Computers",
    "Microcontrollers",
    "Folders",
    "Tags",
    "Add tags",
    "Wi-Fi",
];
const TO_MOVE: [&str; 4] = ["All devices", "Choose a Wi-Fi", "Show", "Move them"];
/// Backwards from the button that opened the last dialog.
const TO_TYPE_AGAIN: [&str; 4] = ["Remove", "Change", "Move them", "Type the password again"];

/// The dialog was read. The button that agrees is behind "Cancel".
#[track_caller]
fn agree(app: &mut App) {
    walk(app, &["Move"]);
    assert_eq!(sent(app), [], "nobody has agreed");
    tap(app, keys::ENTER);
}

fn type_text(app: &mut App, text: &str) {
    for letter in text.chars() {
        match letter {
            ':' => app.window(WindowEvent::Key(Key {
                usage: 0x33,
                shift: true,
                ..Key::default()
            })),
            letter if letter.is_uppercase() => app.window(WindowEvent::Key(Key {
                usage: keys::A + (letter.to_ascii_lowercase() as u8 - b'a'),
                shift: true,
                ..Key::default()
            })),
            letter => write(app, &letter.to_string()),
        }
    }
}

/// A person tags the device on its page, and goes back to the chat.
fn add_tag(app: &mut App, key: PublicKey, name: &str) {
    write(app, "show devices\n");
    tap(app, keys::TAB);
    for _ in 0..4 {
        press(app, keys::BACKSPACE);
    }
    write(app, &name.to_lowercase()[..4]);
    tap(app, keys::ENTER);
    // There, the person accepts the functions before.
    walk(app, &["All devices", "Tags"]);
    tap(app, keys::ENTER);
    assert_eq!(app.devices.focus(), Some(Change::Write(Field::Tags)));
    type_text(app, ROOM);
    app.take_effects();
    tap(app, keys::ENTER);
    let effects = sent(app);
    assert!(
        matches!(&effects[..], [Effect::Devices(DevicesRequest::Tag { device, tags })] if *device == key && tags[0].to_string() == ROOM),
        "{effects:?}"
    );
    device(app, key, name, &[ROOM]);
    settle(app);
    tap(app, keys::ESCAPE);
    tap(app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

fn open_page(app: &mut App) {
    write(app, "show devices\n");
    tap(app, keys::TAB);
    for _ in 0..4 {
        press(app, keys::BACKSPACE);
    }
    walk(app, &TO_WIFI);
    tap(app, keys::ENTER);
    settle(app);
}

fn moving(app: &mut App, done: u16, step: MoveStep) {
    app.device(DevicesEvent::Moving(Moving {
        network: WifiName(NAME.into()),
        done,
        all: 2,
        step,
    }));
}

/// The garage gets "Harbour", and both devices in it should move.
fn move_garage() -> App {
    let mut app = house(&[NAME], KeysState::Open);
    app.window(WindowEvent::Surface {
        width: 1920,
        height: 1080,
    });
    app.view();
    add_tag(&mut app, BALCONY, "Balcony");
    add_tag(&mut app, HALL, "Hall");
    app.take_effects();
    open_page(&mut app);
    walk(
        &mut app,
        &["All devices", "Choose a Wi-Fi", "Another Wi-Fi for a group"],
    );
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    walk(&mut app, &[ROOM]);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    walk(&mut app, &[NAME]);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    assert_says(&mut app, "Move 2 devices to \"Harbour\"?");
    assert_says(&mut app, "Balcony, Hall");
    agree(&mut app);
    starts(&mut app, None, true);
    app
}

/// The keys let devices have the Wi-Fi, and `devices` begins.
fn starts(app: &mut App, typed: Option<&str>, has_rule: bool) {
    let (id, name, password) = wanted_from_keys(app);
    assert_eq!((name.as_str(), password.as_deref()), (NAME, typed));
    app.keys(KeysEvent::Let { id, is_let: true });
    let mut effects = sent(app);
    if has_rule {
        let Effect::Devices(DevicesRequest::SetWifi { id, .. }) = effects.remove(0) else {
            panic!("no rule");
        };
        rules(app, &[(ROOM, NAME)]);
        app.device(DevicesEvent::Done { id });
    }
    let [Effect::Devices(DevicesRequest::Move { id, devices, .. })] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(devices[..], BOTH);
    app.device(DevicesEvent::Done { id: *id });
    for key in BOTH {
        is_in(app, key, "Home", MoveState::Waits);
    }
    is_in(app, BALCONY, "Home", MoveState::Tries);
    moving(app, 0, MoveStep::At(BALCONY));
    settle(app);
    assert_eq!(app.devices.wifi_question(), None);
}

fn all_are_there(app: &mut App) {
    is_in(app, BALCONY, NAME, MoveState::Still);
    is_in(app, HALL, "Home", MoveState::Tries);
    moving(app, 1, MoveStep::At(HALL));
    settle(app);
    is_in(app, HALL, NAME, MoveState::Still);
    moving(app, 2, MoveStep::Over(MoveEnd::Done));
    settle(app);
    assert_says(app, "2 of 2 are in it");
}

#[test]
fn a_group_moves_one_after_the_other() {
    let mut app = move_garage();
    all_are_there(&mut app);
    for _ in 0..2 {
        tap(&mut app, keys::ESCAPE);
    }
    assert_eq!(app.view, View::Chat);
}

#[test]
fn the_password_is_typed_again_after_the_first_one_failed() {
    let mut app = move_garage();
    let state = MoveState::Failed(NetworkProblem::Password);
    is_in(&mut app, BALCONY, "Home", state);
    is_in(&mut app, HALL, "Home", MoveState::Still);
    moving(&mut app, 0, MoveStep::Over(MoveEnd::First(BALCONY)));
    settle(&mut app);
    go(&mut app, &TO_TYPE_AGAIN, true);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    write(&mut app, NEW_PASSWORD);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    agree(&mut app);
    starts(&mut app, Some(NEW_PASSWORD), false);
    all_are_there(&mut app);
}

#[test]
fn after_a_power_cut_a_person_moves_the_other_one() {
    let mut app = house(&[], KeysState::Locked);
    app.window(WindowEvent::Surface {
        width: 1920,
        height: 1080,
    });
    tell_keys(&mut app, &[NAME], KeysState::Open);
    device(&mut app, BALCONY, "Balcony", &[ROOM]);
    device(&mut app, HALL, "Hall", &[ROOM]);
    rules(&mut app, &[(ROOM, NAME)]);
    is_in(&mut app, BALCONY, NAME, MoveState::Still);
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    write(&mut app, "show devices\n");
    tap(&mut app, keys::TAB);
    walk(&mut app, &TO_WIFI);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    assert_says(&mut app, "1 of 2 is in it");
    walk(&mut app, &TO_MOVE);
    tap(&mut app, keys::ENTER);
    settle(&mut app);
    assert_says(&mut app, "Move Hall to \"Harbour\"?");
    agree(&mut app);
    assert_eq!(wanted_from_keys(&mut app).1, NAME);
}
