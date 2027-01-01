//! Kiosk mode, as somebody at the screen sees it.

use super::*;
use crate::{
    app::{Effect, View, tests::press},
    automation::{
        rooms_tests::{at_rooms, is_there, says, with_kept},
        tests::{pass, question},
    },
};
use evolos_automation_view::{Action as ThingChange, net::Step};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, DevicesEvent, KeyFileFault, KeysEvent, KeysRequest,
    SettingsEvent, SettingsRequest,
};
use evolos_setup::{Effect as Request, Marked};

const QUESTION: &str = "End kiosk mode?";

/// The view with the lamp, alone on the screen.
fn kiosk() -> App {
    let mut app = with_kept();
    app.act(Action::OpenRooms(1));
    app.change_thing(ThingChange::Net(Step::Screens));
    app.view();
    app.change_thing(ThingChange::Net(Step::Assign(Shown::Forced)));
    app.view();
    assert!(app.is_kiosk());
    app.keys(KeysEvent::State(KeysState::NoFile));
    app
}

fn shows_only_the_view(app: &mut App) -> bool {
    app.view();
    is_there(app, "Lamp") && !is_there(app, "Pump") && app.hits.is_empty()
}

fn point(app: &mut App, place: (u32, u32), pressed: bool) {
    let (x, y) = place;
    app.window(WindowEvent::Pointer { x, y, pressed });
    app.view();
}

/// Where the lamp is, as the keyboard finds it.
fn lamp(app: &mut App) -> (u32, u32) {
    press(app, keys::TAB);
    let hits = app.automation.hits().iter();
    let (area, _) = hits
        .copied()
        .find(|(_, action)| matches!(action, ThingChange::Switch(..)))
        .expect("the lamp");
    let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
    (x as u32, y as u32)
}

fn switched(app: &mut App) -> usize {
    let sent = app.take_effects().into_iter();
    sent.filter(|one| matches!(one, Effect::Automation(AutomationRequest::Switch { .. })))
        .count()
}

fn escape_three_times(app: &mut App) {
    for _ in 0..3 {
        press(app, keys::ESCAPE);
    }
}

#[test]
fn nothing_but_the_view_is_there() {
    let mut app = kiosk();
    assert!(shows_only_the_view(&mut app));
    for usage in [keys::A, keys::MENU, keys::F1, keys::ESCAPE] {
        press(&mut app, usage);
        assert!(
            app.shown.is_none() && shows_only_the_view(&mut app),
            "{usage}"
        );
    }
    assert!(app.editor.is_blank());
    // Something asks, and nobody here is the one to answer.
    app.device(DevicesEvent::Question(Some(question(1, "pump", true))));
    pass(&mut app, 1_000);
    app.show(View::Chat);
    assert!(shows_only_the_view(&mut app));
    press(&mut app, keys::ENTER);
    assert!(shows_only_the_view(&mut app));
}

#[test]
fn a_tap_switches_and_a_long_press_asks_for_the_way_out() {
    let mut app = kiosk();
    let place = lamp(&mut app);
    app.take_effects();
    point(&mut app, place, true);
    pass(&mut app, 400);
    point(&mut app, place, false);
    assert_eq!(switched(&mut app), 1);
    point(&mut app, place, true);
    assert!(app.rest().is_some_and(|rest| rest <= HOLD));
    pass(&mut app, 2_900);
    assert!(!is_there(&mut app, QUESTION));
    pass(&mut app, 200);
    assert!(is_there(&mut app, QUESTION));
    point(&mut app, place, false);
    assert_eq!(switched(&mut app), 0, "the lamp stays as it is");
    assert!(is_there(&mut app, QUESTION), "the finger only goes up");
}

#[test]
fn without_a_passphrase_a_yes_ends_it() {
    let mut app = kiosk();
    escape_three_times(&mut app);
    assert!(is_there(&mut app, QUESTION) && !is_there(&mut app, "Passphrase"));
    // Whoever is not sure stays.
    press(&mut app, keys::ENTER);
    assert!(app.is_kiosk() && shows_only_the_view(&mut app));
    escape_three_times(&mut app);
    press(&mut app, keys::UP);
    press(&mut app, keys::ENTER);
    assert!(!app.is_kiosk() && app.view == View::Chat);
    assert!(app.view_named("Hall wall").is_some(), "it is in the menu");
}

#[test]
fn slow_escapes_mean_nothing_and_the_question_goes_by_itself() {
    let mut app = kiosk();
    for _ in 0..4 {
        press(&mut app, keys::ESCAPE);
        pass(&mut app, 2_000);
    }
    assert!(!is_there(&mut app, QUESTION));
    pass(&mut app, 4_000);
    escape_three_times(&mut app);
    pass(&mut app, 59_000);
    assert!(is_there(&mut app, QUESTION));
    pass(&mut app, 1_100);
    assert!(shows_only_the_view(&mut app));
}

#[test]
fn only_the_passphrase_ends_it_if_there_is_one() {
    for state in [KeysState::Open, KeysState::Locked] {
        let mut app = kiosk();
        app.keys(KeysEvent::State(state));
        app.take_effects();
        escape_three_times(&mut app);
        assert!(is_there(&mut app, "Passphrase"), "{state:?}");
        press(&mut app, keys::A);
        press(&mut app, keys::ENTER);
        let sent = app.take_effects();
        let tried = |one: &Effect| matches!(one, Effect::Setup(Request::Keys(KeysRequest::Open(text))) if text == "a");
        assert!(sent.iter().any(tried), "{sent:?}");
        app.keys(KeysEvent::WrongPassphrase);
        app.keys(KeysEvent::State(state));
        app.view();
        assert!(is_there(
            &mut app,
            "That passphrase does not open your keys."
        ));
        assert!(app.is_kiosk());
        press(&mut app, keys::A);
        press(&mut app, keys::ENTER);
        app.keys(KeysEvent::Proven);
        app.view();
        assert!(!app.is_kiosk() && app.view == View::Chat, "{state:?}");
    }
}

/// Right after a start, nobody knows yet whether there is a passphrase.
#[test]
fn a_yes_is_not_enough_before_the_keys_are_found() {
    let searching = || {
        let mut app = kiosk();
        app.keys(KeysEvent::State(KeysState::Unknown));
        escape_three_times(&mut app);
        assert!(is_there(&mut app, "Looking for your keys."));
        press(&mut app, keys::UP);
        press(&mut app, keys::ENTER);
        assert!(app.is_kiosk());
        if !is_there(&mut app, QUESTION) {
            escape_three_times(&mut app);
        }
        app
    };
    let mut app = searching();
    app.keys(KeysEvent::State(KeysState::Locked));
    pass(&mut app, 10);
    assert!(is_there(&mut app, "Passphrase"));
    press(&mut app, keys::A);
    press(&mut app, keys::ENTER);
    assert!(app.is_kiosk());
    // Without the stick, nobody is locked in.
    let mut app = searching();
    assert!(
        app.rest()
            .is_some_and(|rest| rest <= Duration::from_secs(8))
    );
    pass(&mut app, 8_100);
    assert!(!is_there(&mut app, "Looking for your keys."));
    press(&mut app, keys::UP);
    press(&mut app, keys::ENTER);
    assert!(!app.is_kiosk());
}

/// No passphrase opens it, so asking for one would lock everybody in.
#[test]
fn a_damaged_file_of_keys_asks_only_for_a_yes() {
    let mut app = kiosk();
    app.keys(KeysEvent::State(KeysState::Unusable(KeyFileFault::Damaged)));
    escape_three_times(&mut app);
    assert!(!is_there(&mut app, "Passphrase"));
    press(&mut app, keys::UP);
    press(&mut app, keys::ENTER);
    assert!(!app.is_kiosk());
}

/// Somebody else opens the keys, for example from another computer.
#[test]
fn open_keys_alone_end_nothing() {
    let mut app = kiosk();
    app.keys(KeysEvent::State(KeysState::Locked));
    escape_three_times(&mut app);
    app.keys(KeysEvent::State(KeysState::Open));
    pass(&mut app, 100);
    assert!(app.is_kiosk() && is_there(&mut app, "Passphrase"));
    press(&mut app, keys::ESCAPE);
    app.keys(KeysEvent::Proven);
    assert!(app.is_kiosk(), "nobody asks any more");
}

#[test]
fn a_start_leads_into_it() {
    let mut app = kiosk();
    let sent = app.take_effects();
    let mut app = at_rooms();
    app.show(View::Chat);
    for effect in sent {
        if let Effect::Setup(Request::Settings(SettingsRequest::Set { name, value })) = effect {
            app.setup.settings(SettingsEvent::Value { name, value });
        }
    }
    pass(&mut app, 10);
    assert!(app.is_kiosk() && app.view == View::Automation);
    assert!(!is_there(&mut app, "Pump"), "not everything meanwhile");
    assert!(is_there(&mut app, "One moment."));
}

#[test]
fn a_view_that_is_gone_ends_it() {
    let mut app = kiosk();
    app.automation(AutomationEvent::ViewGone(1));
    app.view();
    assert!(!app.is_kiosk() && app.view == View::Chat);
}

#[test]
fn what_is_not_in_the_menu_is_not_opened_by_its_name() {
    let mut app = with_kept();
    app.setup.show_view(1, Shown::Never);
    assert!(app.view_named("Hall wall").is_none());
    assert_eq!(app.rooms_in_menu().len(), 1);
}

/// A sentence leads to the page, and only a person starts it.
#[test]
fn a_sentence_opens_the_page() {
    let mut app = with_kept();
    app.act(Action::OpenRooms(1));
    app.view();
    says(&mut app, "kiosk mode");
    assert!(is_there(&mut app, "Where should this view be shown?"));
    assert!(!app.is_kiosk() && app.messages.is_empty());
}
