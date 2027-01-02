use super::*;
use crate::{
    afar::tests::unit,
    app::{Effect, Question, View, tests::*},
    drivers::tests::{build, device, plug, ready, saved},
    music::tests::play_music,
};
use alloc::vec::Vec;
use evolos_protocol::{
    CellState, End, OwnFilesRequest, Safety, SettingsEvent, ToManager, WifiEvent, WifiNetwork,
    WifiState,
};

fn called(app: &mut App, question: &str, what: &str, name: &str) {
    let answer =
        format!(r#"{{"name": "choose", "arguments": {{"what": "{what}", "name": "{name}"}}}}"#);
    exchange(app, question, &answer, End::Finished);
}

fn opened(app: &mut App) -> Vec<u32> {
    let all = app.take_effects().into_iter();
    let files = all.filter_map(|effect| match effect {
        Effect::OwnFiles(OwnFilesRequest::Open(number)) => Some(number),
        _ => None,
    });
    files.collect()
}

#[test]
fn a_song_plays_if_the_person_wrote_its_name() {
    let mut app = started();
    play_music(&mut app);
    called(
        &mut app,
        "I would love to hear morning",
        "play_song",
        "Morning",
    );
    assert_eq!(app.question, None);
    assert_eq!(app.messages[1].text, "Playing Morning.");
    assert_eq!(opened(&mut app), [1]);
}

#[test]
fn a_song_for_later_does_not_play_now() {
    for (name, text, is_later) in [
        ("Morning", "I would love to hear morning", false),
        ("Morning", "Play \"Morning\", please", false),
        ("Evening rain", "I want to hear Evening Rain!", false),
        ("Morning", "Tomorrow at 7 I want to hear Morning", true),
        // The name is no piece of another word, and half of it is not the name.
        ("M", "play M tomorrow", true),
        ("Evening rain", "play some rain tomorrow evening", true),
        ("", "play it tomorrow", true),
        ("?", "play it tomorrow", true),
    ] {
        assert_eq!(is_later_without(name, text), is_later, "{name}: {text}");
    }
    let mut app = started();
    play_music(&mut app);
    let text = "Tomorrow at 7 I want to hear Morning";
    called(&mut app, text, "play_song", "Morning");
    assert!(opened(&mut app).is_empty());
}

#[test]
fn a_song_that_a_model_chose_needs_a_yes() {
    let mut app = started();
    play_music(&mut app);
    called(&mut app, "Something for bad weather", "play_song", "rain");
    let play = Call::Choose(PickId::PlaySong);
    assert_eq!(app.question, Some(Question::Call(play)));
    assert_eq!(app.messages[1].text, "Play Evening rain?");
    assert!(opened(&mut app).is_empty());
    click(&mut app, Action::Run(play));
    assert_eq!(opened(&mut app), [2]);
    assert_eq!(app.question, None);
    // What was agreed to once happens once.
    app.choose(PickId::PlaySong);
    assert!(opened(&mut app).is_empty());
}

#[test]
fn what_is_not_there_is_said() {
    let mut app = started();
    play_music(&mut app);
    for (what, name, text) in [
        ("play_song", "Thunder", "There is no music with this name."),
        (
            "use_model",
            "llama",
            "EvolOS knows no model with this name.",
        ),
        (
            "remove_model",
            "llama",
            "EvolOS knows no model with this name.",
        ),
    ] {
        called(&mut app, &format!("I want {name}"), what, name);
        let last = app.messages.last().unwrap();
        assert_eq!((last.text.as_str(), app.question), (text, None));
    }
    let mut app = started();
    app.settings(SettingsEvent::AllSent);
    app.show(View::Chat);
    called(&mut app, "I want to hear Morning", "play_song", "Morning");
    assert!(app.messages[1].text.contains("to add it"));
}

#[test]
fn a_long_name_fits_on_the_card() {
    assert_eq!(short("Morning".into()), "Morning");
    let long = short("ä ".repeat(300));
    assert!(long.chars().count() <= MOST + 1 && long.ends_with("ä…"));
}

#[test]
fn every_thing_has_a_card() {
    for pick in &evolos_actions::PICKS {
        let (question, button) = card_of(pick.id);
        assert!(question.ends_with('?') && !button.is_empty());
    }
}

fn near(app: &mut App, names: &[&str]) {
    app.setup.wifi(WifiEvent::State {
        state: WifiState::Idle,
        looking: false,
    });
    let network = |name: &&str| WifiNetwork {
        name: (*name).into(),
        signal: -50,
        safety: Safety::Wpa2,
        known: false,
    };
    app.setup.wifi(WifiEvent::Networks {
        networks: names.iter().map(network).collect(),
        last: true,
    });
}

#[test]
fn a_wifi_always_needs_a_yes() {
    let mut app = started();
    near(&mut app, &["Harbour", "Lighthouse"]);
    let join = Call::Choose(PickId::JoinWifi);
    called(&mut app, "Connect to harbour", "join_wifi", "harbour");
    assert_eq!(app.question, Some(Question::Call(join)));
    assert_eq!(app.messages[1].text, "Connect to Harbour?");
    assert!(!is_open(&app, Section::Network));
    click(&mut app, Action::Run(join));
    assert!(is_open(&app, Section::Network));
    assert_eq!(app.question, None);
    assert_eq!(app.hint, None);
}

/// The page of a device opens at once. What changes something waits for a yes there.
#[test]
fn a_device_or_a_computer_is_opened_by_its_name() {
    let mut app = started();
    app.devices_connected();
    app.device(unit());
    called(
        &mut app,
        "Where is the one for cooking?",
        "open_device",
        "kitchen",
    );
    assert_eq!(app.messages[1].text, "Here is Kitchen.");
    assert_eq!(app.view, View::Devices);
    assert!(app.devices.shows_computer());

    app.show(View::Chat);
    called(
        &mut app,
        "Move it to the kitchen",
        "run_automation_on",
        "kitchen",
    );
    let said = &app.messages.last().unwrap().text;
    assert!(
        said.contains("Only the computer that keeps the list"),
        "{said}"
    );
    assert_eq!((app.view, app.question), (View::Chat, None));
}

/// What a dialog asks for is up to a person, so it only opens. For a computer there is none.
#[test]
fn what_belongs_to_a_device_is_not_for_a_computer() {
    for what in [
        "rename_device",
        "tag_device",
        "add_connection",
        "use_output",
        "change_device_wifi",
    ] {
        let mut app = started();
        app.devices_connected();
        app.device(unit());
        called(&mut app, "Do it for the kitchen", what, "kitchen");
        let said = &app.messages.last().unwrap().text;
        assert!(said.contains("only for a device"), "{what}: {said}");
        assert_eq!((app.view, app.question), (View::Chat, None));
    }
}

#[test]
fn a_cell_starts_again_only_after_a_yes() {
    let mut app = started();
    app.cells = ["chat", "network", "view 1"]
        .map(|name| cell(name, ""))
        .into();
    app.cells[2].state = CellState::NotNeeded;
    called(&mut app, "The internet hangs", "restart_cell", "network");
    let Some(Question::Call(call)) = app.question else {
        panic!("no card");
    };
    let restart = Effect::Manager(ToManager::EndCell(1));
    assert!(!app.take_effects().contains(&restart));
    click(&mut app, Action::Run(call));
    assert!(app.take_effects().contains(&restart));

    for (name, why) in [("kitchen", "no cell"), ("view 1", "by itself")] {
        called(&mut app, "Restart it", "restart_cell", name);
        let said = &app.messages.last().unwrap().text;
        assert!(said.contains(why), "{name}: {said}");
        assert_eq!(app.question, None);
    }
}

/// It can be on another computer.
#[test]
fn a_model_hears_no_names_that_it_did_not_say() {
    let mut app = started();
    near(&mut app, &["Harbour 1", "Harbour 2", "Lighthouse"]);
    called(&mut app, "Connect to harbour", "join_wifi", "harbour");
    let text = &app.messages[1].text;
    assert!(
        text.contains("Several") && !text.contains("Harbour"),
        "{text}"
    );
    called(&mut app, "Connect to light", "join_wifi", "light");
    assert_eq!(app.messages.last().unwrap().text, "Connect to Lighthouse?");
    let heard = app.did.clone().unwrap();
    assert!(!heard.contains("Lighthouse"), "{heard}");

    let mut app = started();
    play_music(&mut app);
    called(&mut app, "play some rain", "play_song", "rain");
    let heard = app.did.clone().unwrap();
    assert!(!heard.contains("Evening"), "{heard}");
}

#[test]
fn a_driver_begins_where_its_buttons_are() {
    let mut app = started();
    plug(&mut app, &[device(1, 2)]);
    called(
        &mut app,
        "Build a driver for the reader",
        "build_driver",
        "reader",
    );
    assert_eq!(app.messages[1].text, "Here you build a driver for Reader.");
    assert_eq!(app.view, View::Workshop);

    for (what, text) in [
        ("remove_driver", "You keep no driver for this device."),
        ("start_driver", "Its driver does not have to start again."),
    ] {
        let mut app = started();
        plug(&mut app, &[device(1, 2)]);
        called(&mut app, "The reader, please", what, "reader");
        assert_eq!(app.messages[1].text, text);
        assert_eq!((app.view, app.question), (View::Chat, None));
    }
}

#[test]
fn a_driver_is_removed_only_after_setup_asked() {
    let reader = device(1, 2);
    let mut app = ready();
    plug(&mut app, std::slice::from_ref(&reader));
    build(&mut app, &reader, "go()");
    plug(&mut app, std::slice::from_ref(&reader));
    app.show(View::Chat);
    app.take_effects();
    called(
        &mut app,
        "Remove the driver of the reader",
        "remove_driver",
        "reader",
    );
    assert!(app.messages.last().unwrap().text.starts_with("Setup asks"));
    assert!(is_open(&app, Section::Hardware));
    assert_eq!(saved(app.take_effects()), [], "nothing is gone yet");
    app.change(Change::Agree);
    assert!(!saved(app.take_effects()).is_empty());
}
