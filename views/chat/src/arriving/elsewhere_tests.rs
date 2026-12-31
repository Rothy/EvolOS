//! The person plugs a device in here, and another computer keeps the list.

use super::{
    tests::{
        NEW, PORT, assert_says, assert_silent, connected, fails, is_paired, joined, lets, meets,
        ready_for, sent, settle, tell_keys, thermometer, wanted_from_keys,
    },
    *,
};
use crate::{
    app::{Action, Effect, tests::*},
    automation::tests::pass,
    devices::tests::info,
};
use evolos_protocol::{
    Contact, DevicesRequest, DevicesState, ManagerInfo, PairingStep, Safety, UnitInfo, keys,
};
use evolos_setup::Effect as Request;
use std::{format, vec};

const AGREE: Action = Action::Agree;
const HERE: PublicKey = PublicKey([2; 32]);
const THERE: PublicKey = PublicKey([1; 32]);

/// This is the study. The other one keeps the list, and runs Automation.
fn unit(name: &str) -> DevicesEvent {
    let manager = |key: PublicKey, name: &str| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == THERE,
        is_me: key == HERE,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == THERE,
        can_run_automation: false,
    };
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: vec![manager(THERE, name), manager(HERE, "Study")],
    }))
}

fn becomes(app: &mut App, desk: DeskState) {
    app.device(DevicesEvent::Desk(desk));
    settle(app);
}

fn in_study(name: &str, desk: DeskState) -> App {
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.automation(evolos_protocol::AutomationEvent::Devices(
        DevicesState::Passive,
    ));
    app.device(unit(name));
    becomes(&mut app, desk);
    app
}

fn begins(app: &mut App, id: u32) {
    let step = PairingStep::Asking;
    app.device(DevicesEvent::Pairing { id, step });
}

#[test]
fn it_is_paired_here_and_ready_without_a_value() {
    for is_hidden in [false, true] {
        let mut app = in_study("Kitchen", DeskState::Open);
        meets(&mut app, thermometer(1));
        assert_says(&mut app, "Use this device?");
        assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
        click(&mut app, AGREE);
        let (name, wifi) = lets(&mut app);
        assert_eq!(wifi, PairWifi::Known("Home".into()));
        begins(&mut app, name);
        if is_hidden {
            press(&mut app, keys::ESCAPE);
        }
        let mut away = info(NEW, "Thermometer");
        away.is_connected = false;
        app.device(DevicesEvent::Device(away));
        app.device(DevicesEvent::Paired {
            id: name,
            device: NEW,
        });
        settle(&mut app);
        assert_silent(&mut app, "value");
        app.device(DevicesEvent::Device(info(NEW, "Thermometer")));
        settle(&mut app);
        assert_eq!((app.question, app.view), (None, View::Chat));
        assert_eq!(app.hint, Some(("Thermometer is ready.".into(), false)));
        pass(&mut app, 130_000);
        assert_eq!(app.question, None, "its values are on the other computer");
    }
}

#[test]
fn a_typed_password_is_still_mentioned_at_the_end() {
    let mut app = in_study("Kitchen", DeskState::Open);
    tell_keys(&mut app, &["Home*"], KeysState::NoFile);
    meets(&mut app, thermometer(1));
    click(&mut app, AGREE);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Thermometer");
    let (hint, _) = app.hint.clone().expect("the end");
    assert!(
        hint.starts_with("Thermometer is ready. EvolOS forgets"),
        "{hint}"
    );
}

/// Nothing else happens in this second, so the chat has to wake up by itself.
#[test]
fn the_list_says_after_a_moment_that_it_asks() {
    let mut app = in_study("Kitchen", DeskState::Open);
    enter(&mut app, "show devices");
    pass(&mut app, 5000);
    let asking = "Asking for the state of your devices.";
    becomes(&mut app, DeskState::Asking);
    assert_silent(&mut app, asking);
    let rest = app.rest().expect("a moment");
    assert!(rest <= core::time::Duration::from_secs(1), "{rest:?}");
    pass(&mut app, 1000);
    assert_says(&mut app, asking);
}

#[test]
fn the_card_waits_for_the_other_computer_and_follows_it() {
    let mut app = in_study("Kitchen", DeskState::Asking);
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None, "it answers in a moment");
    becomes(&mut app, DeskState::Open);
    assert_says(&mut app, "Use this device?");
    assert!(is_shown(&mut app, AGREE));
    becomes(&mut app, DeskState::Asking);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    becomes(&mut app, DeskState::Away);
    assert_says(&mut app, "Kitchen does not answer");
    // It comes back, and nobody has to do anything.
    becomes(&mut app, DeskState::Asking);
    assert_says(&mut app, "Kitchen does not answer");
    becomes(&mut app, DeskState::Open);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    click(&mut app, AGREE);
    lets(&mut app);

    // Who opens the card in the list learns why there is no button yet.
    let mut app = in_study("Kitchen", DeskState::Asking);
    meets(&mut app, thermometer(1));
    assert!(app.asks_about_port(PORT));
    settle(&mut app);
    assert_says(&mut app, "Asking for the state of your devices.");
    assert!(!is_shown(&mut app, AGREE));
    becomes(&mut app, DeskState::Open);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
}

#[test]
fn a_new_device_needs_the_computer_with_the_list() {
    for (name, title, text) in [
        (
            "Kitchen",
            "Kitchen does not answer",
            "It keeps the list of your devices. Switch it on, or plug the device in there.",
        ),
        (
            "",
            "The computer that keeps your list does not answer",
            "Switch it on, or plug the device in there.",
        ),
    ] {
        let mut app = in_study(name, DeskState::Away);
        meets(&mut app, thermometer(1));
        assert_says(&mut app, title);
        assert_says(&mut app, text);
        assert_silent(&mut app, "still");
        click(&mut app, AGREE);
        settle(&mut app);
        assert_says(&mut app, "It still does not answer.");
        assert_eq!(sent(&mut app), [], "no password leaves the keys");
        press(&mut app, keys::ENTER);
        settle(&mut app);
        assert_eq!((app.question, sent(&mut app)), (None, vec![]));
    }

    let mut app = in_study("Kitchen", DeskState::Away);
    meets(&mut app, thermometer(1));
    app.device(DevicesEvent::Unplugged(PORT));
    settle(&mut app);
    assert_eq!(app.question, None);
}

#[test]
fn two_versions_say_which_one_is_older() {
    let older = "The computer that keeps your list has an older version. Update it to change \
                 devices here.";
    for (name, text, button) in [
        (
            "Kitchen",
            "Kitchen has an older version. Update it to change devices here.",
            "Open Kitchen",
        ),
        ("", older, "Open its page"),
    ] {
        let mut app = in_study(name, DeskState::Older);
        meets(&mut app, thermometer(1));
        assert_says(&mut app, text);
        assert_says(&mut app, button);
        assert!(!is_shown(&mut app, AGREE));
        click(&mut app, Action::Device(Act::Keeper));
        assert_eq!((app.view, app.question), (View::Devices, None));
        app.view();
        assert!(app.devices.question_key().is_some(), "its page is open");
    }

    let mut app = in_study("Kitchen", DeskState::Newer);
    meets(&mut app, thermometer(1));
    let text = "This computer has an older version. Update it to change devices here.";
    assert_says(&mut app, text);
    assert!(!is_shown(&mut app, AGREE));
    assert_silent(&mut app, "Open Kitchen");
}

#[test]
fn whoever_waits_for_nothing_hears_whether_the_device_has_its_wifi() {
    let ready = "The device is ready, but the computer that keeps your list does not answer.";
    for has_begun in [false, true] {
        let mut app = in_study("Kitchen", DeskState::Open);
        meets(&mut app, thermometer(1));
        click(&mut app, AGREE);
        let (id, _) = lets(&mut app);
        if has_begun {
            begins(&mut app, id);
        }
        becomes(&mut app, DeskState::Away);
        fails(&mut app, id, PairingProblem::Away);
        assert_says(&mut app, "Kitchen does not answer");
        if !has_begun {
            assert_silent(&mut app, ready);
            continue;
        }
        assert_says(&mut app, ready);
        assert_silent(&mut app, "Switch it on");
        // It says where it is now, and nobody has read the text yet.
        let there = connected(thermometer(2), "Home");
        app.device(DevicesEvent::Met(there.into()));
        settle(&mut app);
        assert_says(&mut app, ready);
        // One click adds it, without a password.
        becomes(&mut app, DeskState::Open);
        assert_says(&mut app, "It stays in the Wi-Fi \"Home\".");
        click(&mut app, AGREE);
        let effects = sent(&mut app);
        let [
            Effect::Devices(DevicesRequest::Pair {
                id,
                wifi: PairWifi::Keep,
                met: Some(2),
                ..
            }),
        ] = effects[..]
        else {
            panic!("{effects:?}");
        };
        // This time it did not begin.
        fails(&mut app, id, PairingProblem::Away);
        assert_silent(&mut app, ready);
    }
}

/// After a new router, no computer reaches another one.
#[test]
fn a_device_of_the_list_gets_its_wifi_without_the_other_computer() {
    let states = [
        DeskState::Asking,
        DeskState::Open,
        DeskState::Away,
        DeskState::Older,
        DeskState::Newer,
    ];
    for desk in states {
        let mut app = in_study("Kitchen", desk);
        let mut away = info(NEW, "Thermometer");
        away.is_connected = false;
        app.device(DevicesEvent::Device(away));
        let known = Met {
            known: Some(NEW),
            ..thermometer(3)
        };
        meets(&mut app, known);
        assert_says(&mut app, "Give it \"Home\"?");
        click(&mut app, AGREE);
        let (id, ..) = wanted_from_keys(&mut app);
        app.keys(KeysEvent::Let { id, is_let: true });
        let effects = sent(&mut app);
        let [Effect::Devices(DevicesRequest::Rejoin { id, .. })] = effects[..] else {
            panic!("{desk:?}: {effects:?}");
        };
        app.device(DevicesEvent::Paired { id, device: NEW });
        settle(&mut app);
        let back = Some(("Thermometer is in your Wi-Fi again.".into(), false));
        if matches!(desk, DeskState::Asking | DeskState::Open) {
            assert_says(&mut app, "Thermometer has your Wi-Fi again");
            becomes(&mut app, DeskState::Away);
        }
        assert_eq!((app.question, &app.hint), (None, &back), "{desk:?}");
    }
}

#[test]
fn only_with_the_list_it_is_known_whether_a_device_is_reached() {
    let known = Met {
        known: Some(NEW),
        ..connected(thermometer(1), "Home")
    };
    let mut away = info(NEW, "Thermometer");
    away.is_connected = false;
    for desk in [DeskState::Away, DeskState::Older, DeskState::Asking] {
        let mut app = in_study("Kitchen", desk);
        app.device(DevicesEvent::Device(away.clone()));
        meets(&mut app, known.clone());
        pass(&mut app, 60_000);
        settle(&mut app);
        assert_eq!(app.question, None, "{desk:?}");
    }
    let mut app = in_study("Kitchen", DeskState::Open);
    app.device(DevicesEvent::Device(away));
    app.wifi(joined("Home", ForDevices::Fits, Safety::Wpa2));
    meets(&mut app, known);
    pass(&mut app, 60_000);
    settle(&mut app);
    let text = "but the computer that keeps your list does not reach it there.";
    assert_says(&mut app, text);
    assert_silent(&mut app, "this computer does not reach it");
}

/// Wherever the card is, no name of a role is on it.
#[test]
fn nobody_reads_who_is_active() {
    let states = [
        DeskState::Here,
        DeskState::Asking,
        DeskState::Open,
        DeskState::Away,
        DeskState::Older,
        DeskState::Newer,
    ];
    for desk in states {
        let mut app = in_study("", desk);
        meets(&mut app, thermometer(1));
        app.asks_about_port(PORT);
        settle(&mut app);
        assert!(app.question.is_some(), "{desk:?}");
        for word in ["active", "passive", "keeper", "manager"] {
            assert_silent(&mut app, word);
        }
        let effects = format!("{:?}", sent(&mut app));
        assert!(!effects.contains("Pair"), "{effects}");
    }
}

#[test]
fn the_keys_of_this_computer_open_for_it() {
    let mut app = in_study("Kitchen", DeskState::Open);
    tell_keys(&mut app, &[], KeysState::Locked);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "Open it with your passphrase.");
    write(&mut app, "right one\n");
    let open = evolos_protocol::KeysRequest::Open("right one".into());
    assert_eq!(sent(&mut app), [Effect::Setup(Request::Keys(open))]);
}
