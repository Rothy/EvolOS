//! What was not meant for the card must do nothing, and everybody has to be able to use it.

use super::{
    tests::{PORT, meets, plugged, ready_for, sent, settle, tell_keys, thermometer},
    *,
};
use crate::{
    app::{Action, tests::*},
    automation::tests::{asked, pass},
};
use evolos_protocol::{AnalysisEvent, AnalysisState, AnalysisStep, WindowEvent, keys};
use evolos_setup::Section;
use std::{boxed::Box, vec};

/// The device has said what it is, and the card is not on the screen yet.
fn not_shown_yet(state: KeysState) -> App {
    let mut app = ready_for(&["Home"], state);
    app.device(plugged());
    app.device(DevicesEvent::Met(Box::new(thermometer(1))));
    app.tick(app.now);
    assert_eq!(app.question, Some(Question::Device));
    app
}

#[test]
fn a_press_right_after_the_card_appeared_does_nothing() {
    for usage in [
        keys::ENTER,
        keys::KEYPAD_ENTER,
        keys::SPACE,
        keys::ESCAPE,
        keys::TAB,
        keys::RIGHT,
        keys::A,
    ] {
        let mut app = not_shown_yet(KeysState::Open);
        for wait in [0, 400] {
            pass(&mut app, wait);
            press(&mut app, usage);
            assert_eq!(app.question, Some(Question::Device), "{usage}");
            assert_eq!(app.focus, Some(Action::Cancel), "{usage}");
        }
        assert_eq!(sent(&mut app), []);
    }
    for action in [
        Action::Agree,
        Action::Cancel,
        Action::Device(Act::OtherWifi),
    ] {
        let mut app = not_shown_yet(KeysState::Open);
        pass(&mut app, 400);
        let before = app.arriving.key();
        click(&mut app, action);
        assert_eq!(app.question, Some(Question::Device), "{action:?}");
        assert_eq!(app.arriving.key(), before, "{action:?}");
        assert_eq!(sent(&mut app), []);
    }
}

#[test]
fn letters_for_something_else_do_not_end_up_in_a_field() {
    let mut app = ready_for(&[], KeysState::Locked);
    write(&mut app, "turn on ");
    app.device(DevicesEvent::Met(Box::new(thermometer(1))));
    app.tick(app.now);
    app.view();
    write(&mut app, "the light\n");
    assert!(app.arriving.passphrase.letters().is_empty());
    settle(&mut app);
    write(&mut app, "secret");
    assert_eq!(app.arriving.passphrase.text(), "secret");
    assert_eq!(app.editor.text(), "turn on ", "it is still there");
}

/// Where Enter gives it to a model.
#[test]
fn the_rest_of_a_password_does_not_end_up_in_the_conversation() {
    let gone: [fn(&mut App); 2] = [
        |app| app.device(DevicesEvent::Unplugged(PORT)),
        App::devices_lost,
    ];
    for state in [KeysState::Locked, KeysState::NoFile] {
        for go in gone {
            let mut app = ready_for(&[], state);
            write(&mut app, "turn on ");
            meets(&mut app, thermometer(1));
            write(&mut app, "sec");
            go(&mut app);
            settle(&mut app);
            for letter in ["r", "e", "t", "\n"] {
                pass(&mut app, 1000);
                write(&mut app, letter);
            }
            assert_eq!(app.editor.text(), "turn on ");
            assert_eq!(sent(&mut app), []);
            let hint = app.hint.clone().unwrap().0;
            assert_eq!(hint, "The device is not connected any more.");
            pass(&mut app, 3000);
            write(&mut app, "the light");
            assert_eq!(app.editor.text(), "turn on the light");
        }
    }
    // Whoever leaves the card knows that it is gone.
    let mut app = ready_for(&[], KeysState::NoFile);
    meets(&mut app, thermometer(1));
    press(&mut app, keys::ESCAPE);
    write(&mut app, "hello");
    assert_eq!(app.editor.text(), "hello");
}

/// The button that agrees must not come below a finger by itself either.
#[test]
fn every_new_text_begins_the_time_again() {
    let mut app = ready_for(&["Garage", "Home"], KeysState::Open);
    meets(&mut app, thermometer(1));
    click(&mut app, Action::Device(Act::Choose(0)));
    click(&mut app, Action::Agree);
    assert_eq!(sent(&mut app), [], "the second click of two fast ones");
    settle(&mut app);
    click(&mut app, Action::Agree);
    assert_eq!(sent(&mut app).len(), 1);
}

#[test]
fn it_never_covers_another_question() {
    let mut app = asked();
    tell_keys(&mut app, &["Home"], KeysState::Open);
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, Some(Question::Automation));
    let hint = app.hint.clone().unwrap().0;
    assert!(hint.contains("show devices"), "{hint}");
    press(&mut app, keys::ESCAPE);
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device), "it comes afterwards");

    // The dialog of a view is one, too.
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.show_devices("");
    app.devices.ask_unit();
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None);
    app.change_device(evolos_devices_view::Action::Cancel);
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device));

    // So are the steps of the first start.
    let mut app = ready_for(&["Home"], KeysState::Open);
    app.open(Section::Keyboard);
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None);
    app.setup.is_finished = true;
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device));
}

#[test]
fn it_waits_until_the_passphrase_was_asked() {
    let mut app = App::at_start();
    app.window(WindowEvent::Surface {
        width: 1280,
        height: 800,
    });
    app.tick(Duration::from_secs(1));
    tell_keys(&mut app, &[], KeysState::Locked);
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None);
    tell_keys(&mut app, &["Home"], KeysState::Open);
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device));
}

#[test]
fn it_waits_until_the_keys_have_said_what_they_know() {
    let mut app = ready_for(&[], KeysState::Unknown);
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None);
    tell_keys(&mut app, &["Home"], KeysState::Open);
    settle(&mut app);
    assert_eq!(app.question, Some(Question::Device));
}

/// Goes once around with Tab, and returns what can be chosen.
fn stops(app: &mut App) -> Vec<Action> {
    let mut seen = vec![];
    while let Some(focus) = app.focus.filter(|focus| !seen.contains(focus)) {
        seen.push(focus);
        press(app, keys::TAB);
    }
    seen
}

#[test]
fn everything_works_with_the_keyboard_alone() {
    let act = Action::Device;
    let write_in = |field| act(Act::Write(field));
    let ways: [(&[&str], KeysState, &[Action]); 4] = [
        (
            &["Home"],
            KeysState::Open,
            &[Action::Cancel, Action::Agree, act(Act::OtherWifi)],
        ),
        (
            &["Garage", "Home"],
            KeysState::Open,
            &[
                Action::Cancel,
                act(Act::Choose(0)),
                act(Act::Choose(1)),
                act(Act::Type),
            ],
        ),
        (
            &[],
            KeysState::Locked,
            &[
                write_in(Field::Passphrase),
                act(Act::OtherWifi),
                Action::Cancel,
            ],
        ),
        (
            &[],
            KeysState::NoFile,
            &[
                write_in(Field::Network),
                write_in(Field::Password),
                Action::Cancel,
            ],
        ),
    ];
    for (names, state, expected) in ways {
        for size in [(3840, 2160), (1920, 1080), (800, 600), (320, 200)] {
            let mut app = ready_for(names, state);
            app.window(WindowEvent::Surface {
                width: size.0,
                height: size.1,
            });
            meets(&mut app, thermometer(1));
            assert_eq!(stops(&mut app), expected, "{size:?}");
            // Whatever has the focus is on the screen.
            for _ in expected {
                let hit = app.hits.iter().find(|hit| Some(hit.1) == app.focus);
                let area = hit.expect("visible").0;
                assert!(area.y >= 0 && area.y < size.1 as i32, "{size:?}");
                press(&mut app, keys::TAB);
            }
        }
    }
}

#[test]
fn a_space_belongs_to_a_field_and_presses_a_button() {
    let mut app = ready_for(&[], KeysState::Locked);
    meets(&mut app, thermometer(1));
    assert!(app.is_space_a_letter());
    write(&mut app, "two words");
    assert_eq!(app.arriving.passphrase.text(), "two words");
    press(&mut app, keys::LEFT);
    press(&mut app, keys::BACKSPACE);
    assert_eq!(app.arriving.passphrase.text(), "two wors");
    press(&mut app, keys::TAB);
    assert!(!app.is_space_a_letter());
    // Whoever goes on writing means the field.
    write(&mut app, "s");
    assert_eq!(app.arriving.passphrase.text(), "two worss");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.question, None);
    assert!(app.arriving.passphrase.letters().is_empty());
}

/// The board measures for the page of an old device. Nobody wants to pair it after that.
#[test]
fn a_helper_needs_no_card() {
    let mut app = ready_for(&[], KeysState::NoFile);
    app.show(View::Analysis);
    app.analysis(AnalysisEvent::State(AnalysisState {
        step: AnalysisStep::Measure,
        ..AnalysisState::default()
    }));
    assert!(app.asks_for_helper());
    meets(&mut app, thermometer(1));
    assert_eq!(app.question, None);
    app.show(View::Chat);
    settle(&mut app);
    assert_eq!(app.question, None);
    // It is a device like any other once it is plugged in again.
    app.device(DevicesEvent::Unplugged(PORT));
    meets(&mut app, thermometer(2));
    assert_eq!(app.question, Some(Question::Device));
}
