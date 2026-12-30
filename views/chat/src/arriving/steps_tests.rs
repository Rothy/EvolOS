//! Every key of `tests/qemu/arriving.py`, in the same order. The other cells say what they
//! say there.

use super::{
    tests::{
        PORT, assert_says, is_paired, lets, meets, plugged, ready_for, sensor, sent, settle,
        tell_keys, texts, thermometer, wanted_from_keys,
    },
    *,
};
use crate::{
    app::{Action, Effect, tests::*},
    automation::tests::pass,
};
use evolos_elements::{paint::Shape, style::TEXT};
use evolos_protocol::{
    AutomationRequest, DevicesRequest, KeysRequest, Plugged, PluggedState, Use, WindowEvent, keys,
};
use evolos_setup::Effect as Request;
use std::vec;

const WIDTH: i32 = 1920;
const HEIGHT: i32 = 1080;
/// Where the scene looks for the button that agrees.
const HALF: (i32, i32) = (280, 300);
const NAME: &str = "Harbour";
const PASSPHRASE: &str = "correct horse";

/// At the upper left corner, the list of devices has nothing, but the page of a device and
/// Automation have a name there.
fn has_name_on_top(app: &mut App) -> bool {
    app.view().iter().any(|item| match &item.shape {
        Shape::Text {
            x, baseline, color, ..
        } => (430..700).contains(x) && (30..56).contains(baseline) && *color == TEXT,
        _ => false,
    })
}

/// Presses a key like the scene, which waits for a reaction.
#[track_caller]
fn tap(app: &mut App, usage: u8) {
    let before = app.view();
    press(app, usage);
    assert!(app.view() != before, "nothing happens after {usage}");
}

#[track_caller]
fn tap_all(app: &mut App, usages: &[u8]) {
    for usage in usages {
        tap(app, *usage);
    }
}

/// The PC has started, and the person asked what is at the port.
fn found_out(names: &[&str], state: KeysState) -> App {
    let mut app = ready_for(names, state);
    app.window(WindowEvent::Surface {
        width: WIDTH as u32,
        height: HEIGHT as u32,
    });
    app.device(DevicesEvent::Plugged(Plugged {
        port: PORT,
        name: "QEMU USB SERIAL".into(),
        state: PluggedState::Waiting,
    }));
    settle(&mut app);
    write(&mut app, "show devices\n");
    assert_eq!(app.view, View::Devices);
    tap(&mut app, keys::TAB);
    // The answer of the other cell changes the picture.
    press(&mut app, keys::ENTER);
    let look = Effect::Devices(DevicesRequest::Look { port: PORT });
    assert!(sent(&mut app).contains(&look));
    assert!(!has_name_on_top(&mut app));
    app
}

/// Whether the button that agrees is where the scene looks for it.
fn button_is_seen(app: &mut App) -> bool {
    app.view();
    let hit = app.hits.iter().rfind(|hit| hit.1 == Action::Agree);
    hit.is_some_and(|hit| {
        let area = hit.0;
        (area.x - WIDTH / 2).abs() < HALF.0 && (area.y - HEIGHT / 2).abs() < HALF.1
    })
}

fn agrees(app: &mut App) {
    assert!(button_is_seen(app));
    tap_all(app, &[keys::TAB, keys::ENTER]);
}

/// The value arrives, and the person says that this is a freezer.
fn say_what_it_is_for(app: &mut App) {
    app.automation(sensor("Thermometer", "temperature", "°C", -18_000));
    app.automation(sensor("Thermometer", "humidity", "%", 48_000));
    settle(app);
    assert_eq!((app.view, app.question), (View::Automation, None));
    assert_says(app, "What is this for?");
    assert!(has_name_on_top(app));
    app.take_effects();
    tap_all(app, &[keys::TAB, keys::TAB, keys::ENTER]);
    let effects = app.take_effects();
    let is_said = |effect: &Effect| {
        matches!(
            effect,
            Effect::Automation(AutomationRequest::Choose {
                what_for: Some(Use::Freezer),
                ..
            })
        )
    };
    assert!(effects.iter().any(is_said), "{effects:?}");
}

#[test]
fn one_yes_leads_to_what_it_is_for() {
    let mut app = found_out(&[NAME], KeysState::Open);
    meets(&mut app, thermometer(1));
    agrees(&mut app);
    let (id, wifi) = lets(&mut app);
    assert_eq!(wifi, PairWifi::Known(NAME.into()));
    is_paired(&mut app, id, "Thermometer");
    say_what_it_is_for(&mut app);
}

#[test]
fn closed_keys_open_on_the_card() {
    let mut app = found_out(&[], KeysState::Locked);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "Open your keys");
    write(&mut app, PASSPHRASE);
    assert!(button_is_seen(&mut app));
    tap(&mut app, keys::ENTER);
    let open = KeysRequest::Open(PASSPHRASE.into());
    assert_eq!(sent(&mut app), [Effect::Setup(Request::Keys(open))]);
    tell_keys(&mut app, &[NAME], KeysState::Open);
    settle(&mut app);
    agrees(&mut app);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Thermometer");
    say_what_it_is_for(&mut app);
}

#[test]
fn a_wrong_password_is_typed_right() {
    let mut app = found_out(&[NAME], KeysState::Open);
    meets(&mut app, thermometer(1));
    agrees(&mut app);
    let (id, _) = lets(&mut app);
    let problem = PairingProblem::Network(NetworkProblem::Password);
    app.device(DevicesEvent::NotPaired { id, problem });
    settle(&mut app);
    assert_says(&mut app, "did not take the password. Type it again.");
    write(&mut app, "sevenredboats");
    assert!(button_is_seen(&mut app));
    tap(&mut app, keys::ENTER);
    let (id, name, password) = wanted_from_keys(&mut app);
    assert_eq!(
        (name.as_str(), password.as_deref()),
        (NAME, Some("sevenredboats"))
    );
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(&mut app);
    let (id, _) = super::tests::pairs(&mut app);
    is_paired(&mut app, id, "Thermometer");
    say_what_it_is_for(&mut app);
}

#[test]
fn a_device_with_an_output_waits_on_its_page() {
    let mut app = found_out(&[NAME], KeysState::Open);
    let steers = Met {
        steers: true,
        ..thermometer(1)
    };
    meets(&mut app, steers);
    agrees(&mut app);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Light sensor");
    assert_eq!((app.view, app.question), (View::Devices, None));
    assert_says(&mut app, "About this device");
    assert!(has_name_on_top(&mut app));
    // Without functions that somebody accepted, there is nothing to switch.
    tap(&mut app, keys::ESCAPE);
    tap(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn beside_a_keyboard_it_needs_another_port() {
    let mut app = found_out(&[NAME], KeysState::Open);
    app.device(plugged());
    settle(&mut app);
    let list = app.view();
    let beside = Met {
        beside_input: true,
        ..thermometer(1)
    };
    meets(&mut app, beside);
    assert_says(&mut app, "Use another port");
    assert!(!button_is_seen(&mut app), "nothing to agree to");
    tap(&mut app, keys::ENTER);
    pass(&mut app, 600);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
    assert!(!texts(&mut app).contains(NAME));
    assert!(app.view() == list, "the list is there again");
}

/// As in `pair_over_usb` of `tests/qemu/devices.py`: the list brings the card back.
#[test]
fn whoever_leaves_the_card_can_pair_in_the_list() {
    let mut app = found_out(&[], KeysState::NoFile);
    let steers = Met {
        steers: true,
        ..thermometer(1)
    };
    meets(&mut app, steers);
    assert_says(&mut app, "Your Wi-Fi");
    // The device there has no name.
    let DevicesEvent::Plugged(mut plugged) = plugged() else {
        unreachable!();
    };
    if let PluggedState::Embedded { name, .. } = &mut plugged.state {
        name.clear();
    }
    app.device(DevicesEvent::Plugged(plugged));
    tap(&mut app, keys::ESCAPE);
    tap_all(&mut app, &[keys::TAB, keys::ENTER]);
    settle(&mut app);
    assert_says(&mut app, "Your Wi-Fi");
    write(&mut app, "home\na long password");
    assert!(button_is_seen(&mut app));
    tap(&mut app, keys::ENTER);
    let (id, name, _) = wanted_from_keys(&mut app);
    assert_eq!(name, "home");
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(&mut app);
    let (id, _) = super::tests::pairs(&mut app);
    is_paired(&mut app, id, "Device");
    assert_eq!((app.view, app.question), (View::Devices, None));
    tap_all(&mut app, &[keys::ESCAPE, keys::ESCAPE]);
    assert_eq!(app.view, View::Chat);
}
