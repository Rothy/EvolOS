//! What the card does when the device, the Wi-Fi of this PC or the list changes while a
//! person has it before them.

use super::{
    tests::{
        NEW, PORT, assert_says, assert_silent, connected, joined, lets, meets, pairs, plugged,
        ready_for, sent, settle, tell_keys, thermometer, wanted_from_keys,
    },
    *,
};
use crate::{
    app::{Action, Effect, tests::*},
    automation::tests::pass,
    devices::tests::info,
};
use evolos_devices_view::Action as Change;
use evolos_protocol::{DevicesRequest, NetworkStage, NetworkState, Safety, WifiEvent, keys};
use std::{boxed::Box, vec};

const AGREE: Action = Action::Agree;
const OTHER: Action = Action::Device(Act::OtherWifi);

/// The device says something again, or another device does at the same port.
fn says(app: &mut App, met: Met) {
    app.device(DevicesEvent::Met(Box::new(met)));
}

/// One letter after the other, like somebody who does not look at the screen.
fn goes_on_writing(app: &mut App, text: &str) {
    for letter in text.chars() {
        pass(app, 150);
        write(app, &std::string::String::from(letter));
    }
}

fn known(met: Met) -> Met {
    Met {
        known: Some(NEW),
        ..met
    }
}

fn beside(met: Met) -> Met {
    Met {
        beside_input: true,
        ..met
    }
}

fn is_away(app: &mut App) {
    let mut away = info(NEW, "Thermometer");
    away.is_connected = false;
    app.device(DevicesEvent::Device(away));
}

fn is_reached(app: &mut App) {
    app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
    settle(app);
}

fn wifi(app: &mut App, state: WifiState) {
    app.wifi(WifiEvent::State {
        state,
        looking: false,
    });
}

/// It neither reaches the conversation nor a field that shows it, and presses nothing.
#[test]
fn the_rest_of_a_password_does_nothing_on_the_next_card() {
    let comes_back = |app: &mut App, met: Met| {
        app.device(DevicesEvent::Unplugged(PORT));
        app.device(plugged());
        says(app, met);
    };
    let changes: [&dyn Fn(&mut App); 5] = [
        &|app| says(app, beside(thermometer(2))),
        &|app| says(app, connected(thermometer(2), "Garage")),
        &|app| comes_back(app, connected(thermometer(2), "Garage")),
        &|app| comes_back(app, beside(thermometer(2))),
        // The next card has fields again, and one of them shows what is written.
        &|app| comes_back(app, thermometer(2)),
    ];
    for state in [KeysState::Locked, KeysState::NoFile] {
        for (number, change) in changes.iter().enumerate() {
            let mut app = ready_for(&[], state);
            meets(&mut app, thermometer(1));
            if state == KeysState::NoFile {
                write(&mut app, "home\n");
            }
            write(&mut app, "corr");
            change(&mut app);
            goes_on_writing(&mut app, "ect horse battery\n");
            assert_eq!(app.question, Some(Question::Device), "{state:?} {number}");
            assert!(app.editor.text().is_empty(), "{state:?} {number}");
            assert!(!app.arriving.network.text().contains("ect"), "{number}");
            assert!(app.arriving.password.letters().is_empty(), "{number}");
            assert!(app.arriving.passphrase.letters().is_empty(), "{number}");
            assert_eq!(caused(&mut app), [], "{state:?} {number}");
            // Whoever looks at the screen again can go on.
            pass(&mut app, 3000);
            press(&mut app, keys::ESCAPE);
            assert_eq!(app.question, None, "{state:?} {number}");
            write(&mut app, "hello");
            assert_eq!(app.editor.text(), "hello");
        }
    }
}

/// Somebody opened them in Setup of another computer, for example.
#[test]
fn the_rest_of_a_passphrase_does_nothing_after_the_keys_are_open() {
    let mut app = ready_for(&[], KeysState::Locked);
    meets(&mut app, thermometer(1));
    write(&mut app, "corr");
    tell_keys(&mut app, &["Home"], KeysState::Open);
    goes_on_writing(&mut app, "ect horse\n");
    assert_eq!(
        (app.question, sent(&mut app)),
        (Some(Question::Device), vec![])
    );
    assert_says(&mut app, "Use this device?");
}

#[test]
fn a_network_with_only_wpa3_stays_away_after_this_pc_has_left_it() {
    let only_wpa3 = joined("home", ForDevices::OnlyWpa3, Safety::Wpa3);
    let text = "\"home\" allows only WPA3, which this device cannot do yet. Choose another";
    for state in [
        WifiState::Idle,
        WifiState::Joining("home".into()),
        WifiState::NoCard,
    ] {
        let mut app = ready_for(&["home"], KeysState::Open);
        app.wifi(only_wpa3.clone());
        wifi(&mut app, state);
        meets(&mut app, thermometer(1));
        assert_says(&mut app, text);
        write(&mut app, "home\na long password\n");
        assert_eq!(sent(&mut app), [], "somebody else could have this name");
        assert_says(&mut app, text);
    }
    // It allows more by now.
    let mut app = ready_for(&["home"], KeysState::Open);
    app.wifi(only_wpa3);
    app.wifi(joined("home", ForDevices::Fits, Safety::Wpa2));
    wifi(&mut app, WifiState::Idle);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "It joins your Wi-Fi \"home\"");
}

/// This PC can find it out between the card and the yes, and between the yes and the
/// answer of the keys.
#[test]
fn a_yes_does_not_count_for_a_network_that_has_only_wpa3() {
    let text = "\"Home\" allows only WPA3";
    let only_wpa3 = || joined("Home", ForDevices::OnlyWpa3, Safety::Wpa3);
    let mut app = ready_for(&["Garage", "Home"], KeysState::Open);
    meets(&mut app, thermometer(1));
    click(&mut app, Action::Device(Act::Choose(1)));
    settle(&mut app);
    app.wifi(only_wpa3());
    settle(&mut app);
    click(&mut app, AGREE);
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    assert_says(&mut app, text);
    assert_says(&mut app, "It joins your Wi-Fi \"Garage\"");

    let mut app = ready_for(&["Home"], KeysState::Open);
    meets(&mut app, thermometer(1));
    click(&mut app, AGREE);
    let (id, ..) = wanted_from_keys(&mut app);
    app.wifi(only_wpa3());
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(&mut app);
    assert_eq!(sent(&mut app), []);
    assert_says(&mut app, text);
}

#[test]
fn the_card_follows_the_wifi_of_this_pc() {
    let home = || joined("Home", ForDevices::Fits, Safety::Wpa2);
    let mut app = ready_for(&["Garage", "Home"], KeysState::Open);
    wifi(&mut app, WifiState::Idle);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "Which Wi-Fi?");
    wifi(&mut app, WifiState::Joining("Home".into()));
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    // Nobody knows yet whether devices can join it.
    assert_says(&mut app, "This computer is joining \"Home\" right now.");
    assert!(!is_shown(&mut app, AGREE) && is_shown(&mut app, OTHER));
    app.wifi(home());
    settle(&mut app);
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));

    // It was a wrong guess before.
    let mut app = ready_for(&["Garage*", "Home"], KeysState::Open);
    wifi(&mut app, WifiState::Idle);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "It joins your Wi-Fi \"Garage\"");
    app.wifi(home());
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");

    // What a person chose or is about to choose stays.
    let mut app = ready_for(&["Garage", "Home"], KeysState::Open);
    app.wifi(home());
    meets(&mut app, thermometer(1));
    click(&mut app, OTHER);
    settle(&mut app);
    wifi(&mut app, WifiState::Idle);
    app.wifi(home());
    settle(&mut app);
    assert_says(&mut app, "Which Wi-Fi?");
    click(&mut app, Action::Device(Act::Choose(1)));
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Garage\"");
    wifi(&mut app, WifiState::Joining("Home".into()));
    settle(&mut app);
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Garage".into()));
}

#[test]
fn a_typed_wifi_waits_until_this_pc_knows_more_about_it() {
    let mut app = ready_for(&[], KeysState::NoFile);
    wifi(&mut app, WifiState::Joining("home".into()));
    meets(&mut app, thermometer(1));
    write(&mut app, "home\na long password\n");
    assert_eq!(sent(&mut app), []);
    assert_says(&mut app, "This computer is joining \"home\" right now.");
    app.wifi(joined("home", ForDevices::Fits, Safety::Wpa2));
    press(&mut app, keys::ENTER);
    assert_eq!(wanted_from_keys(&mut app).1, "home");
}

/// After a power cut, a router can need longer than the device.
#[test]
fn a_device_that_is_connected_again_needs_no_wifi() {
    let failed = || {
        let mut met = known(thermometer(1));
        met.network.link = Link::Connecting(Some(NetworkProblem::NotFound));
        met
    };
    let back = Some(("Thermometer is in your Wi-Fi again.".into(), false));
    let mut app = ready_for(&["Home"], KeysState::Open);
    is_away(&mut app);
    meets(&mut app, failed());
    assert_says(&mut app, "Use this device again?");
    is_reached(&mut app);
    assert_eq!((app.question, &app.hint), (None, &back));

    // The list was faster.
    let mut app = ready_for(&["Home"], KeysState::Open);
    is_reached(&mut app);
    meets(&mut app, failed());
    assert_eq!(app.question, None);
    let listed = Some(("Thermometer is already in your list.".into(), false));
    assert_eq!(app.hint, listed);
    // It was wrong, because it had not noticed yet.
    is_away(&mut app);
    settle(&mut app);
    assert_says(&mut app, "Use this device again?");

    // Somebody writes while the card goes.
    let mut app = ready_for(&[], KeysState::Locked);
    is_away(&mut app);
    meets(&mut app, failed());
    write(&mut app, "corr");
    is_reached(&mut app);
    goes_on_writing(&mut app, "ect horse\n");
    assert_eq!((app.question, &app.hint), (None, &back));
    assert_eq!((app.editor.text().as_str(), caused(&mut app)), ("", vec![]));
}

#[test]
fn what_the_list_has_paired_gets_no_card() {
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.show_devices("");
    app.device(plugged());
    // Nobody knows more about it yet.
    app.change_device(Change::AskPair(PORT));
    let writes = |field| Change::Write(field);
    app.change_device(writes(evolos_devices_view::Field::Network));
    write(&mut app, "home");
    app.change_device(writes(evolos_devices_view::Field::Password));
    write(&mut app, "a long password");
    says(&mut app, thermometer(1));
    settle(&mut app);
    assert_eq!(app.question, None, "somebody writes in the dialog");
    write(&mut app, "\n");
    let (id, _) = pairs(&mut app);
    super::tests::is_paired(&mut app, id, "Evolos");
    assert_eq!(app.question, None);
    // The device says it again after that.
    says(&mut app, known(connected(thermometer(2), "home")));
    settle(&mut app);
    app.show(View::Chat);
    settle(&mut app);
    assert_eq!(app.question, None);
}

/// A guest Wi-Fi keeps the devices in it apart.
#[test]
fn a_device_that_is_not_reached_can_get_another_wifi() {
    let choose = |app: &mut App| {
        click(app, OTHER);
        settle(app);
        assert_says(app, "Which Wi-Fi?");
        assert_says(app, "EvolOS does not reach it in its Wi-Fi.");
        click(app, Action::Device(Act::Choose(1)));
        settle(app);
        click(app, AGREE);
        let (id, ..) = wanted_from_keys(app);
        app.keys(KeysEvent::Let { id, is_let: true });
        let effects = sent(app);
        let [Effect::Devices(DevicesRequest::Rejoin { id, met, .. })] = effects[..] else {
            panic!("{effects:?}");
        };
        app.device(DevicesEvent::Paired { id, device: NEW });
        is_reached(app);
        assert_eq!((app.view, app.question), (View::Chat, None));
        met
    };
    let names = ["Guests", "Home"];
    let mut app = ready_for(&names, KeysState::Open);
    meets(&mut app, thermometer(1));
    click(&mut app, Action::Device(Act::Choose(0)));
    settle(&mut app);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    is_away(&mut app);
    app.device(DevicesEvent::Paired { id, device: NEW });
    // EvolOS looks at it again.
    says(&mut app, known(connected(thermometer(2), "Guests")));
    pass(&mut app, 30_000);
    settle(&mut app);
    assert_says(&mut app, "this computer does not reach it there.");
    assert_eq!(choose(&mut app), 2);

    // It was plugged in again later.
    let mut app = ready_for(&names, KeysState::Open);
    is_away(&mut app);
    meets(&mut app, known(connected(thermometer(3), "Guests")));
    assert_eq!(app.question, None, "it can still answer");
    assert!(
        app.rest()
            .is_some_and(|rest| rest <= Duration::from_secs(30))
    );
    pass(&mut app, 30_000);
    settle(&mut app);
    assert_says(&mut app, "EvolOS does not reach Thermometer");
    assert_eq!(choose(&mut app), 3);
    // Nobody asks again while it is well.
    is_away(&mut app);
    pass(&mut app, 60_000);
    settle(&mut app);
    assert_eq!(app.question, None);

    // Without its cable, nothing can give it another one.
    let mut app = ready_for(&names, KeysState::Open);
    is_away(&mut app);
    meets(&mut app, known(connected(thermometer(1), "Guests")));
    pass(&mut app, 30_000);
    settle(&mut app);
    app.device(DevicesEvent::Unplugged(PORT));
    settle(&mut app);
    assert!(!is_shown(&mut app, OTHER));
}

#[test]
fn a_device_is_not_blamed_for_the_network_of_this_pc() {
    let line = |address| NetworkState {
        stage: NetworkStage::NoCable,
        card: None,
        hardware_address: None,
        automatic: true,
        address,
        router: None,
        names: None,
        speed: None,
        problem: None,
    };
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.setup.network = vec![line(None)];
    is_away(&mut app);
    meets(&mut app, known(connected(thermometer(1), "Home")));
    pass(&mut app, 60_000);
    settle(&mut app);
    assert_eq!(app.question, None);
    app.setup.network = vec![line(Some(evolos_protocol::Address {
        ip: [192, 168, 1, 50].into(),
        prefix: 24,
    }))];
    settle(&mut app);
    assert_eq!(app.question, None, "it needs a moment");
    pass(&mut app, 30_000);
    settle(&mut app);
    assert_says(&mut app, "EvolOS does not reach Thermometer");
}

#[test]
fn a_relay_that_waits_for_a_yes_says_so() {
    let steers = Met {
        steers: true,
        ..thermometer(1)
    };
    let mut app = ready_for(&["Home"], KeysState::Open);
    meets(&mut app, steers);
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    press(&mut app, keys::ESCAPE);
    app.show(View::Tasks);
    app.device(DevicesEvent::Device(info(NEW, "Relay")));
    app.device(DevicesEvent::Paired { id, device: NEW });
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Tasks, None));
    let text = "Relay is paired. Write \"show devices\" to decide what EvolOS may use of it.";
    let hint = Some((text.into(), false));
    assert_eq!(app.hint, hint);
    pass(&mut app, 125_000);
    assert_eq!(app.hint, hint);
}

#[test]
fn a_device_without_its_cable_needs_power() {
    let unplugged = |is_hidden: bool| {
        let mut app = ready_for(&["Home"], KeysState::Open);
        meets(&mut app, thermometer(1));
        click(&mut app, AGREE);
        let (id, _) = lets(&mut app);
        is_away(&mut app);
        app.device(DevicesEvent::Paired { id, device: NEW });
        app.device(DevicesEvent::Unplugged(PORT));
        settle(&mut app);
        assert_says(&mut app, "The device needs power from somewhere else now.");
        if is_hidden {
            press(&mut app, keys::ESCAPE);
        }
        pass(&mut app, 30_000);
        settle(&mut app);
        app
    };
    let mut app = unplugged(false);
    assert_silent(&mut app, "guest Wi-Fi");
    let text = "The device does not answer. It needs power, for example from a USB charger.";
    assert_says(&mut app, text);
    // It is at another port now, and in the wrong Wi-Fi.
    let mut met = known(connected(thermometer(2), "Home"));
    met.port = PORT + 1;
    says(&mut app, met);
    settle(&mut app);
    assert_silent(&mut app, text);
    assert_says(&mut app, "this computer does not reach it there.");
    assert!(is_shown(&mut app, OTHER));
    is_reached(&mut app);
    assert_silent(&mut app, "this computer does not reach it there.");

    let mut app = unplugged(true);
    pass(&mut app, 90_000);
    let hint = "Thermometer has your Wi-Fi, but it needs power to answer.";
    assert_eq!(app.hint, Some((hint.into(), true)));
}

#[test]
fn a_removed_device_that_keeps_the_wifi_is_told() {
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.device(DevicesEvent::Removed(NEW));
    app.device(DevicesEvent::KeepsWifi("Thermometer".into()));
    let text = "Thermometer is removed, but EvolOS did not reach it. It still knows your Wi-Fi \
                password, and whoever has it can read it.";
    assert_eq!(app.hint, Some((text.into(), true)));
}

#[test]
fn the_button_of_the_list_opens_the_card() {
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.device(plugged());
    let hint = app.hint.clone().unwrap().0;
    assert!(
        hint.starts_with("EvolOS is looking at the device"),
        "{hint}"
    );
    app.show_devices("");
    app.change_device(Change::AskPair(PORT));
    settle(&mut app);
    assert_says(&mut app, "Password of the Wi-Fi");
    // The dialog is still empty, and the card asks for less.
    says(&mut app, thermometer(1));
    settle(&mut app);
    assert_says(&mut app, "Use this device?");
    assert_silent(&mut app, "Password of the Wi-Fi");
    press(&mut app, keys::ESCAPE);
    settle(&mut app);
    assert_eq!((app.view, app.question), (View::Devices, None));
    app.change_device(Change::AskPair(PORT));
    settle(&mut app);
    assert_says(&mut app, "Use this device?");
    click(&mut app, AGREE);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));
    // It is on its way, so the button only shows it again.
    press(&mut app, keys::ESCAPE);
    app.change_device(Change::AskPair(PORT));
    settle(&mut app);
    assert_says(&mut app, "Connecting the device");
    assert_eq!(sent(&mut app), []);
}
