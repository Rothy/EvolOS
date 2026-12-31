use super::*;
use crate::{
    afar::tests::unit,
    app::{View, tests::*},
    automation::tests::{pass, texts},
    unlock::Unlock,
};
use core::time::Duration;
use evolos_protocol::{
    DevicesEvent, KeysEvent, KeysState, RemoteChoice, RemoteQuestion, RemoteWish, keys,
};
use std::{string::ToString, vec};

const SIZES: [(u32, u32); 5] = [
    (1920, 1080),
    (1280, 800),
    (800, 600),
    (400, 480),
    (320, 200),
];

fn session(with: &str, end: Option<RemoteEnd>) -> DevicesEvent {
    DevicesEvent::Session(RemoteSession {
        with: with.into(),
        what: What::See,
        layout: "us".into(),
        end,
    })
}

fn allows(app: &mut App, choice: RemoteChoice) {
    app.device(DevicesEvent::Remote {
        choice,
        was_asked: true,
        can_save: true,
    });
}

fn always() -> RemoteChoice {
    RemoteChoice::new(Choice::Always, Choice::Always)
}

/// The study sees this screen.
fn shown() -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.devices_connected();
    app.device(unit());
    allows(&mut app, always());
    app.device(session("Study", None));
    app.view();
    app.take_effects();
    app
}

fn ends(app: &mut App, end: RemoteEnd) {
    app.device(session("Study", Some(end)));
    pass(app, 0);
}

fn all_text(app: &mut App) -> String {
    let all = texts(app).join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn requests(app: &mut App) -> Vec<DevicesRequest> {
    let effects = app.take_effects().into_iter();
    let requests = effects.filter_map(|effect| match effect {
        Effect::Devices(
            request @ (DevicesRequest::CloseRemote(_) | DevicesRequest::AllowRemote(_)),
        ) => Some(request),
        _ => None,
    });
    requests.collect()
}

fn stop() -> Vec<DevicesRequest> {
    vec![DevicesRequest::CloseRemote(RemoteSide::Shown)]
}

fn point(app: &mut App, (x, y): (i32, i32), pressed: bool) {
    app.window(WindowEvent::Pointer {
        x: x as u32,
        y: y as u32,
        pressed,
    });
}

fn middle(area: Rect) -> (i32, i32) {
    (area.x + area.width / 2, area.y + area.height / 2)
}

#[test]
fn the_bar_says_who_sees_this_screen() {
    let mut app = started();
    app.devices_connected();
    let whole = app.size;
    for (who, expected) in [
        (
            "Study",
            "Study sees this screen. Click the X or press Control + Escape to stop.",
        ),
        (
            "",
            "The EvolOS that started the unit sees this screen. Click the X or press Control + \
             Escape to stop.",
        ),
    ] {
        app.device(session(who, None));
        assert!(app.size.1 < whole.1);
        let text = all_text(&mut app);
        assert!(text.contains(expected), "{text}");
        app.device(session(who, Some(RemoteEnd::Closed)));
        assert_eq!(app.size, whole);
        assert!(!all_text(&mut app).contains("sees this screen"));
    }
}

#[test]
fn the_bar_covers_nothing() {
    for (width, height) in SIZES {
        let mut app = shown();
        app.device(session("The computer in the living room", None));
        app.window(WindowEvent::Surface { width, height });
        for view in [View::Chat, View::Devices, View::Setup] {
            app.show(view);
            let items = app.view();
            let end = app.size.1;
            let bar = Rect::new(0, end, width as i32, height as i32 - end);
            assert!(end >= height as i32 / 2, "{width}: {end}");
            assert!(bar.height >= BUTTON);
            for (area, action) in &app.hits {
                let is_above = area.intersection(bar).is_empty();
                assert!(is_above, "{action:?} on {width}");
            }
            let close = app.shown_to.close;
            assert_eq!(close.intersection(bar), close, "{width}");
            // The display draws its sign there and takes every click on it.
            let size = (SIGN_SIZE.0 as i32, SIGN_SIZE.1 as i32);
            let place = (width as i32 - size.0, height as i32 - size.1);
            let sign = Rect::new(place.0, place.1, size.0, size.1);
            assert_eq!(sign.intersection(bar), sign, "{width}");
            assert!(close.intersection(sign).is_empty(), "{width}");
            let whole = Rect::new(0, 0, width as i32, height as i32);
            let is_filled = items
                .iter()
                .any(|item| item.visible.contains((1, height as i32 - 2)));
            assert!(is_filled && !whole.is_empty());
        }
    }
}

#[test]
fn a_click_on_the_x_ends_it() {
    let mut app = shown();
    let close = middle(app.shown_to.close);
    for pressed in [false, true] {
        point(&mut app, close, pressed);
        assert_eq!(requests(&mut app), []);
    }
    point(&mut app, close, false);
    assert_eq!(requests(&mut app), stop());
    // Until the answer comes, the bar still says it.
    assert!(all_text(&mut app).contains("Study sees this screen."));
}

#[test]
fn a_click_beside_the_x_ends_nothing() {
    let mut app = shown();
    let close = middle(app.shown_to.close);
    let beside = (20, close.1);
    let above = (close.0, 10);
    for (from, to) in [
        (beside, beside),
        (beside, close),
        (close, beside),
        (above, close),
    ] {
        point(&mut app, from, false);
        point(&mut app, from, true);
        point(&mut app, to, true);
        point(&mut app, to, false);
        assert_eq!(requests(&mut app), [], "{from:?} {to:?}");
    }
}

/// Whoever drags out of a view, a list for example, still ends that in the view.
#[test]
fn a_button_that_is_held_stays_with_the_view() {
    let mut app = shown();
    let close = middle(app.shown_to.close);
    point(&mut app, (300, 300), true);
    let event = |pressed| WindowEvent::Pointer {
        x: close.0 as u32,
        y: close.1 as u32,
        pressed,
    };
    assert!(!app.is_for_bar(event(true)));
    assert!(
        !app.is_for_bar(event(false)),
        "the view hears that it ended"
    );
    assert!(app.is_for_bar(event(false)));
}

#[test]
fn it_can_be_ended_above_every_question() {
    for state in [KeysState::Unknown, KeysState::Locked] {
        let mut app = shown();
        app.unlock = Unlock::waiting();
        app.setup.keys(KeysEvent::State(state));
        app.tick(app.now);
        assert!(all_text(&mut app).contains("Study sees this screen."));
        let close = middle(app.shown_to.close);
        for pressed in [false, true, false] {
            point(&mut app, close, pressed);
        }
        assert_eq!(requests(&mut app), stop());
    }
    let mut app = shown();
    app.act(Action::Power);
    app.view();
    let close = middle(app.shown_to.close);
    for pressed in [false, true, false] {
        point(&mut app, close, pressed);
    }
    assert_eq!(requests(&mut app), stop());
    assert_eq!(app.question, Some(Question::Power));
}

/// Always means always, also right after a stop. Whoever does not want that says it
/// with one click.
#[test]
fn after_a_stop_one_click_makes_it_less() {
    for (action, expected) in [
        (Action::Cancel, None),
        (Action::AskHere, Some(Choice::Ask)),
        (Action::AllowNothing, Some(Choice::Never)),
    ] {
        let mut app = shown();
        ends(&mut app, RemoteEnd::StoppedThere);
        assert_eq!(app.question, Some(Question::Stopped));
        let text = all_text(&mut app);
        assert!(text.contains("Study may come back at any time."), "{text}");
        pass(&mut app, 500);
        requests(&mut app);
        click(&mut app, action);
        let choice = expected.map(|choice| RemoteChoice::new(choice, choice));
        let expected = choice.map(DevicesRequest::AllowRemote);
        assert_eq!(requests(&mut app), expected.into_iter().collect::<Vec<_>>());
        pass(&mut app, 500);
        assert_eq!(app.question, None);
    }
}

#[test]
fn only_a_stop_here_with_always_asks_anything() {
    use RemoteEnd::*;
    for end in [Closed, Replaced("Attic".into()), Choice, Unit, Line, Fault] {
        let mut app = shown();
        ends(&mut app, end.clone());
        assert_eq!(app.question, None, "{end:?}");
    }
    for choice in [evolos_protocol::Choice::Ask, evolos_protocol::Choice::Never] {
        let mut app = shown();
        allows(&mut app, RemoteChoice::new(choice, choice));
        ends(&mut app, StoppedThere);
        assert_eq!(
            app.question, None,
            "{choice:?} asks anyway, or allows nothing"
        );
    }
}

/// Somebody clicked or typed something else when the card appeared.
#[test]
fn what_came_too_early_changes_nothing() {
    for action in [Action::AskHere, Action::AllowNothing] {
        let mut app = shown();
        ends(&mut app, RemoteEnd::StoppedThere);
        click(&mut app, action);
        assert_eq!(requests(&mut app), []);
        assert_eq!(app.question, Some(Question::Stopped));
        press(&mut app, keys::ENTER);
        assert_eq!((app.question, requests(&mut app)), (None, vec![]));
    }
}

#[test]
fn whoever_comes_back_closes_the_card() {
    let mut app = shown();
    ends(&mut app, RemoteEnd::StoppedThere);
    app.device(session("Study", None));
    pass(&mut app, 0);
    assert_eq!(app.question, None);
    assert!(all_text(&mut app).contains("Study sees this screen."));
}

#[test]
fn it_waits_behind_another_card() {
    let mut app = shown();
    app.act(Action::Power);
    ends(&mut app, RemoteEnd::StoppedThere);
    assert_eq!(app.question, Some(Question::Power));
    app.act(Action::Cancel);
    pass(&mut app, 0);
    assert_eq!(app.question, Some(Question::Stopped));
    // And another question waits behind it.
    app.device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
        number: 1,
        from: "Attic".into(),
        wish: RemoteWish::Session(What::See),
        seconds: Some(60),
    })));
    app.act(Action::Cancel);
    pass(&mut app, 0);
    assert_eq!(app.question, Some(Question::Remote));
}

#[test]
fn a_service_that_fell_over_shows_nothing_any_more() {
    let mut app = shown();
    app.devices_lost();
    assert!(!app.is_shown_to_others());
    assert_eq!(app.size, (1280, 800));
    let mut app = shown();
    ends(&mut app, RemoteEnd::StoppedThere);
    app.devices_lost();
    pass(&mut app, 0);
    assert_eq!(app.question, None);
}

#[test]
fn the_card_fits_on_every_screen() {
    for (width, height) in SIZES {
        let mut app = shown();
        app.window(WindowEvent::Surface { width, height });
        app.device(session(
            &"living room ".repeat(5).to_string(),
            Some(RemoteEnd::StoppedThere),
        ));
        pass(&mut app, 0);
        app.view();
        for action in [Action::Cancel, Action::AskHere, Action::AllowNothing] {
            let is_there = app.stops.iter().any(|stop| stop.action == action);
            assert!(is_there, "{action:?} on {width}");
        }
    }
}

#[test]
fn an_unknown_keyboard_there_is_said() {
    let sentence = "This computer does not know the keyboard there";
    for (what, layout, is_said) in [
        (What::Operate, "us", false),
        (What::Operate, "german", false),
        (What::Operate, "dvorak", true),
        (What::See, "dvorak", false),
    ] {
        let mut app = shown();
        app.device(DevicesEvent::Session(RemoteSession {
            with: "Study".into(),
            what,
            layout: layout.into(),
            end: None,
        }));
        for (width, height) in SIZES {
            app.window(WindowEvent::Surface { width, height });
            assert_eq!(all_text(&mut app).contains(sentence), is_said, "{layout}");
        }
    }
}
