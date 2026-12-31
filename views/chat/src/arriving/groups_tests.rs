//! The rules for the Wi-Fi of the devices, on the card for a new one.

use evolos_protocol::{DevicesEvent, DevicesRequest, KeysState, PairWifi, WifiName, WifiRule};
use std::{vec, vec::Vec};

use super::{
    tests::{
        NEW, assert_says, assert_silent, is_paired, lets, meets, ready_for, sent, settle,
        thermometer, wanted_from_keys,
    },
    *,
};
use crate::{
    app::{Action, Effect, tests::*},
    devices::tests::info,
};

fn tag(value: &str) -> Tag {
    Tag {
        group: Some("Room".into()),
        value: value.into(),
    }
}

/// No room means all devices.
fn rules(app: &mut App, all: &[(&str, &str)]) {
    let rule = |(room, network): &(&str, &str)| WifiRule {
        place: (!room.is_empty()).then(|| tag(room)),
        network: WifiName(String::from(*network)),
    };
    app.device(DevicesEvent::WifiRules {
        first: true,
        rules: all.iter().map(rule).collect(),
        last: true,
    });
}

const NETWORKS: [&str; 3] = ["Attic", "Garage", "Home"];
const OTHER: Action = Action::Device(Act::OtherWifi);

fn group(place: usize) -> Action {
    Action::Device(Act::Group(place))
}

#[test]
fn a_new_device_gets_the_wifi_for_all_devices() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    rules(&mut app, &[("", "Home")]);
    meets(&mut app, thermometer(1));
    assert_says(
        &mut app,
        "It joins your Wi-Fi \"Home\" and keeps its password.",
    );
    assert_eq!(sent(&mut app), [], "a rule alone gives nothing away");
    click(&mut app, Action::Agree);
    assert_eq!(lets(&mut app).1, PairWifi::Known("Home".into()));
}

/// The rules can come after the card, and nobody has chosen anything yet.
#[test]
fn a_rule_that_comes_later_changes_the_proposal_and_begins_the_time_again() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    meets(&mut app, thermometer(1));
    assert_says(&mut app, "Which Wi-Fi?");
    rules(&mut app, &[("", "Home")]);
    click(&mut app, Action::Agree);
    assert_eq!(sent(&mut app), [], "nobody has read it yet");
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Home\"");
    // What a person chose stays.
    click(&mut app, OTHER);
    settle(&mut app);
    click(&mut app, Action::Device(Act::Choose(0)));
    settle(&mut app);
    rules(&mut app, &[("", "Garage")]);
    settle(&mut app);
    assert_says(&mut app, "It joins your Wi-Fi \"Attic\"");
}

#[test]
fn a_device_of_the_list_gets_the_wifi_of_its_group() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    rules(&mut app, &[("", "Home"), ("Garage", "Garage")]);
    let mut known = info(NEW, "Gate");
    known.tags = vec![tag("Garage")];
    known.is_connected = false;
    app.device(DevicesEvent::Device(known));
    let met = Met {
        known: Some(NEW),
        ..thermometer(1)
    };
    meets(&mut app, met);
    assert_says(&mut app, "Give it \"Garage\"?");
    click(&mut app, OTHER);
    settle(&mut app);
    assert_silent(&mut app, "It gets this tag");
}

#[test]
fn one_choice_gives_the_tag_and_the_wifi() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    rules(
        &mut app,
        &[("", "Home"), ("Garage", "Garage"), ("Cellar", "Cellar")],
    );
    meets(&mut app, thermometer(1));
    click(&mut app, OTHER);
    settle(&mut app);
    assert_says(&mut app, "Room: Garage");
    assert_says(&mut app, "It gets this tag and the Wi-Fi \"Garage\".");
    assert_silent(&mut app, "Room: Cellar");
    click(&mut app, group(0));
    settle(&mut app);
    assert_says(
        &mut app,
        "It joins your Wi-Fi \"Garage\" and keeps its password.",
    );
    assert_says(&mut app, "It gets the tag \"Room: Garage\".");
    click(&mut app, Action::Agree);
    let (id, wifi) = lets(&mut app);
    assert_eq!(wifi, PairWifi::Known("Garage".into()));
    is_paired(&mut app, id, "Thermometer");
    let tagged = DevicesRequest::Tag {
        device: NEW,
        tags: vec![tag("Garage")],
    };
    assert_eq!(sent(&mut app), [Effect::Devices(tagged)]);
}

#[test]
fn another_choice_takes_the_tag_away_again() {
    let chosen = || {
        let mut app = ready_for(&NETWORKS, KeysState::Open);
        rules(&mut app, &[("Garage", "Garage")]);
        meets(&mut app, thermometer(1));
        click(&mut app, group(0));
        settle(&mut app);
        click(&mut app, OTHER);
        settle(&mut app);
        app
    };
    let mut app = chosen();
    click(&mut app, Action::Device(Act::Choose(2)));
    settle(&mut app);
    assert_silent(&mut app, "It gets the tag");
    click(&mut app, Action::Agree);
    let (id, _) = lets(&mut app);
    is_paired(&mut app, id, "Thermometer");
    assert_eq!(sent(&mut app), []);

    let mut app = chosen();
    click(&mut app, Action::Device(Act::Type));
    settle(&mut app);
    write(&mut app, "cafe\na long password\n");
    let (id, name, _) = wanted_from_keys(&mut app);
    assert_eq!(name, "cafe");
    app.keys(KeysEvent::Let { id, is_let: true });
    settle(&mut app);
    let (id, _) = super::tests::pairs(&mut app);
    is_paired(&mut app, id, "Thermometer");
    assert_eq!(sent(&mut app), []);
}

/// The keys closed in between. The person still means the group.
#[test]
fn the_tag_stays_while_the_keys_open() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    rules(&mut app, &[("Garage", "Garage")]);
    meets(&mut app, thermometer(1));
    click(&mut app, group(0));
    settle(&mut app);
    super::tests::tell_keys(&mut app, &NETWORKS, KeysState::Locked);
    click(&mut app, Action::Agree);
    let (id, ..) = wanted_from_keys(&mut app);
    app.keys(KeysEvent::Let { id, is_let: false });
    settle(&mut app);
    assert_says(&mut app, "Open your keys");
    super::tests::tell_keys(&mut app, &NETWORKS, KeysState::Open);
    settle(&mut app);
    assert_says(&mut app, "It gets the tag \"Room: Garage\".");
}

#[test]
fn other_groups_below_a_finger_begin_the_time_again() {
    let mut app = ready_for(&NETWORKS, KeysState::Open);
    rules(&mut app, &[("Garage", "Garage")]);
    meets(&mut app, thermometer(1));
    let before = app.outline_now();
    rules(&mut app, &[("Attic", "Attic"), ("Garage", "Garage")]);
    assert_ne!(app.outline_now(), before, "it is another scene from afar");
    click(&mut app, group(0));
    settle(&mut app);
    assert_says(&mut app, "Which Wi-Fi?");
    click(&mut app, group(0));
    settle(&mut app);
    assert_says(&mut app, "It gets the tag \"Room: Attic\".");
}

#[test]
fn every_group_is_reached_with_the_keyboard_on_every_screen() {
    for (width, height) in [(3840, 2160), (1920, 1080), (800, 600), (320, 200)] {
        let mut app = ready_for(&NETWORKS, KeysState::Open);
        app.window(evolos_protocol::WindowEvent::Surface { width, height });
        rules(&mut app, &[("Attic", "Attic"), ("Garage", "Garage")]);
        meets(&mut app, thermometer(1));
        let mut seen: Vec<Action> = vec![];
        while let Some(focus) = app.focus.filter(|focus| !seen.contains(focus)) {
            seen.push(focus);
            press(&mut app, evolos_protocol::keys::TAB);
        }
        assert!(seen.contains(&group(0)) && seen.contains(&group(1)));
    }
}
