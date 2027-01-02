use evolos_protocol::{
    FromManager, MixerRequest, MixerState, OwnFile, OwnFilesRequest, PlayerRequest, Playing,
    SettingsRequest, ToManager, WindowEvent, keys,
};
use evolos_setup::Effect as Request;
use std::vec;

use super::*;
use crate::{app::tests::*, share::tests::shows};
use evolos_actions::{Call, PickId};

/// Plays the first of two songs behind the chat.
pub(crate) fn play_music(app: &mut App) {
    show_music(app);
    app.change_music(Change::Open(2));
    app.player(state(2, 5000));
    app.change_music(Change::Close);
    app.take_effects();
}

fn with_music() -> App {
    let mut app = started();
    show_music(&mut app);
    app
}

fn show_music(app: &mut App) {
    app.own_files_connected();
    app.player_connected();
    app.setup.sound_connected();
    app.setup.sound(MixerState {
        outputs: vec!["Built-in sound".into()],
        volume: 50,
        ..MixerState::default()
    });
    app.take_effects();
    write(app, "play music\n");
    assert_eq!(app.view, View::Music);
    let [Effect::OwnFiles(OwnFilesRequest::Find(_))] = &app.take_effects()[..] else {
        panic!("it looks for music");
    };
    app.own_files(OwnFilesEvent::Begin);
    for (number, name) in [(1, "Morning.mp3"), (2, "Evening rain.ogg")] {
        app.own_files(OwnFilesEvent::File(OwnFile {
            number,
            folder: "Calm".into(),
            name: name.into(),
            bytes: 100,
        }));
    }
    app.own_files(OwnFilesEvent::End { is_all: true });
}

fn playing() -> App {
    let mut app = with_music();
    app.change_music(Change::Open(1));
    let open = Effect::OwnFiles(OwnFilesRequest::Open(1));
    assert_eq!(app.take_effects(), [open]);
    app.player(state(1, 5000));
    app
}

fn state(file: u32, position: u64) -> PlayerState {
    PlayerState {
        file: Some(file),
        position,
        length: Some(300_000),
        playing: Playing::Plays,
        ..PlayerState::default()
    }
}

#[test]
fn the_menu_and_the_keyboard_lead_to_the_music_and_back() {
    let mut app = with_music();
    assert!(shows(&mut app, "Evening rain"));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenMusic);
    assert_eq!(app.view, View::Music);
    app.take_effects();
    press(&mut app, keys::DOWN);
    press(&mut app, keys::ENTER);
    let open = Effect::OwnFiles(OwnFilesRequest::Open(2));
    assert_eq!(app.take_effects(), [open]);
}

#[test]
fn music_goes_on_behind_the_chat_and_follows_sentences() {
    let mut app = playing();
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    assert_eq!(app.take_effects(), []);
    for (text, request) in [
        ("jump to minute three\n", PlayerRequest::Jump(180_000)),
        ("pause\n", PlayerRequest::Pause),
    ] {
        write(&mut app, text);
        assert_eq!(app.take_effects(), [Effect::Player(request)], "{text}");
        assert_eq!(app.hint, None);
    }
    write(&mut app, "play the evening\n");
    assert!(
        app.take_effects()
            .iter()
            .all(|effect| !matches!(effect, Effect::OwnFiles(_)))
    );
    write(&mut app, "play evening rain\n");
    let open = Effect::OwnFiles(OwnFilesRequest::Open(2));
    assert!(app.take_effects().contains(&open));
    assert_eq!(app.view, View::Chat, "nobody asked for the list");
}

/// A model names the time, and the card of a person shows it in one form.
#[test]
fn a_model_jumps_only_to_a_time_in_the_song() {
    let mut app = playing();
    let jump = Call::Choose(PickId::JumpTo);
    for (name, shown, at) in [("1:30", "1:30", 90_000), ("2 minutes", "2:00", 120_000)] {
        app.with_name(jump, Some(name)).unwrap();
        assert!(app.told_of(PickId::JumpTo, false).contains(shown));
        app.choose(PickId::JumpTo);
        let jumped = Effect::Player(PlayerRequest::Jump(at));
        assert_eq!(app.take_effects(), [jumped], "{name}");
    }
    for (name, part) in [("the chorus", "such as 1:30"), ("9:00", "shorter")] {
        let why = app.with_name(jump, Some(name)).unwrap_err();
        assert!(why.contains(part), "{why}");
    }
    let mut app = with_music();
    let why = app.with_name(jump, Some("1:30")).unwrap_err();
    assert!(why.contains("Open some music"), "{why}");
}

#[test]
fn the_bar_changes_the_volume_of_everything() {
    let mut app = playing();
    app.view();
    for x in [1300, 1300] {
        app.window(WindowEvent::Pointer {
            x,
            y: 0,
            pressed: false,
        });
    }
    // Three stops: play, the position and the volume.
    for _ in 0..3 {
        press(&mut app, keys::TAB);
    }
    press(&mut app, keys::RIGHT);
    let effects = app.take_effects();
    let louder = Effect::Setup(Request::Sound(MixerRequest::Volume(55)));
    assert!(effects.contains(&louder), "{effects:?}");
    let is_saved = |effect: &Effect| {
        let Effect::Setup(Request::Settings(SettingsRequest::Set { name, value })) = effect else {
            return false;
        };
        name == "sound" && value == "55"
    };
    assert!(effects.iter().any(is_saved));
}

#[test]
fn a_new_chat_waits_until_the_music_is_over() {
    let mut app = playing();
    press(&mut app, keys::ESCAPE);
    let is_replaced = |app: &mut App| {
        app.take_effects()
            .contains(&Effect::Manager(ToManager::Replace))
    };
    app.manager(FromManager::MayReplace { chat: true });
    assert!(!is_replaced(&mut app), "it would stop");
    app.player(PlayerState {
        playing: Playing::Pauses,
        ..state(1, 6000)
    });
    assert!(is_replaced(&mut app));
}
