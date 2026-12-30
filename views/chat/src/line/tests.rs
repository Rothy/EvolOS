use super::*;
use crate::{
    app::{Effect, tests::*},
    made::Origin,
};
use alloc::{format, string::String};
use evolos_elements::paint::Shape;
use evolos_protocol::{End, ModelRequest, WindowEvent};
use std::vec::Vec;

const VIEW: &str = r#"{"title":"Thing","values":{"a":1},"content":[{"text":"= {a}"},{"button":"B","do":"a += 1"}]}"#;
const SYSTEM: [View; 6] = [
    View::Setup,
    View::Devices,
    View::Automation,
    View::Tasks,
    View::Workshop,
    View::Analysis,
];

pub(super) fn size(app: &mut App, width: u32, height: u32) {
    app.window(WindowEvent::Surface { width, height });
    app.view();
}

pub(super) fn shows(app: &mut App, text: &str) -> bool {
    app.view()
        .iter()
        .any(|item| matches!(&item.shape, Shape::Text { text: shown, .. } if shown.contains(text)))
}

pub(super) fn at(view: View) -> App {
    let mut app = started();
    app.setup.is_finished = true;
    if let View::Made(_) = view {
        write(&mut app, "i need a flibber");
        press(&mut app, keys::ENTER);
        app.model(text(0, VIEW));
        app.model(done(0, End::Finished, 90));
        app.view();
        app.take_effects();
    } else {
        app.show(view);
    }
    assert_eq!(app.view, view);
    app.view();
    app
}

fn every_view() -> impl Iterator<Item = App> {
    let made = View::Made(Origin::Message(1));
    SYSTEM.into_iter().chain([made]).map(at)
}

pub(super) fn control(app: &mut App, letter: u8) {
    app.window(WindowEvent::Key(Key {
        usage: keys::A + (letter - b'a'),
        control: true,
        ..Key::default()
    }));
    app.view();
}

fn asks(app: &mut App) -> Vec<String> {
    let effects = app.take_effects().into_iter();
    let asked = effects.filter_map(|effect| match effect {
        Effect::Model(ModelRequest::Say { text, .. }) => Some(text),
        _ => None,
    });
    asked.collect()
}

#[test]
fn every_view_has_the_line_at_the_same_place() {
    for (width, height) in [(1920, 1080), (1366, 768), (800, 600), (320, 200)] {
        for mut app in every_view() {
            size(&mut app, width, height);
            let places = app.places();
            let line = places.line.unwrap();
            assert_eq!(line.bottom(), height as i32);
            assert_eq!((line.height, places.view.bottom()), (STRIP, line.y));
            assert!(is_shown(&mut app, Action::Write), "{:?}", app.view);
            assert!(is_shown(&mut app, Action::ToggleLine));
        }
    }
}

#[test]
fn some_views_do_without_it() {
    let mut app = started();
    assert!(!app.has_line(), "the chat is the conversation itself");
    app.show(View::Setup);
    assert!(!app.has_line(), "the first start goes step by step");
    let mut app = at(View::Made(Origin::Message(1)));
    press(&mut app, keys::F11);
    assert!(!app.has_line() && !is_shown(&mut app, Action::BackToChat));
    assert_eq!(app.places().view, Rect::new(0, 0, app.size.0, app.size.1));
}

#[test]
fn a_question_goes_to_the_model_from_every_view() {
    for mut app in every_view() {
        let view = app.view;
        let before = app.messages.len();
        control(&mut app, b'k');
        assert_eq!(app.focus, Some(Action::Write));
        write(&mut app, "why is that");
        assert!(!app.line.is_open);
        press(&mut app, keys::ENTER);
        assert_eq!(asks(&mut app).len(), 1, "{view:?}");
        assert_eq!((app.view, app.messages.len()), (view, before + 2));
        assert!(app.line.is_open, "the answer needs room");
        assert_eq!(app.focus, Some(Action::Write), "more can follow");
        app.model(text(0, "Because of the moon."));
        assert!(shows(&mut app, "Because of the moon."));
        click(&mut app, Action::Stop);
        app.model(done(0, End::Stopped, 90));

        click(&mut app, Action::ToggleLine);
        assert!(!shows(&mut app, "Because of the moon."));
    }
}

#[test]
fn it_opens_beside_the_view_or_over_its_lower_half() {
    for mut app in every_view() {
        size(&mut app, 1366, 768);
        click(&mut app, Action::ToggleLine);
        let places = app.places();
        let line = places.line.unwrap();
        assert_eq!((places.view.right(), line.width), (line.x, PANEL));
        press(&mut app, keys::ESCAPE);
        assert!(app.line.is_open, "it is in nobody's way");

        size(&mut app, 800, 600);
        let places = app.places();
        let line = places.line.unwrap();
        assert!(line.y < places.view.bottom() && line.y > places.view.y);
        press(&mut app, keys::ESCAPE);
        assert!(!app.line.is_open);
        assert_eq!(app.places().view, places.view, "the view keeps its size");
    }
}

#[test]
fn nothing_below_it_can_be_reached() {
    for mut app in every_view() {
        size(&mut app, 800, 600);
        click(&mut app, Action::ToggleLine);
        app.focus = None;
        let line = app.places().line.unwrap();
        let shown = format!("{:?}", app.view);
        for y in (line.y + 4..line.bottom()).step_by(9) {
            for pressed in [false, true, false] {
                let (x, y) = (line.x as u32 + 3, y as u32);
                app.window(WindowEvent::Pointer { x, y, pressed });
                app.view();
            }
        }
        assert_eq!(format!("{:?}", app.view), shown);
        assert_eq!(app.take_effects(), []);
    }
}

#[test]
fn the_tab_key_goes_through_the_view_and_the_line() {
    for mut app in every_view() {
        let mut around = Vec::new();
        for _ in 0..200 {
            press(&mut app, keys::TAB);
            around.extend(app.focus);
        }
        let stops: Vec<Action> = app.stops.iter().map(|stop| stop.action).collect();
        assert!(stops.contains(&Action::Write) && stops.contains(&Action::ToggleLine));
        assert_eq!(around[..stops.len()], stops, "{:?}", app.view);
        assert_eq!(around[stops.len()], stops[0], "it comes back");
    }
}

#[test]
fn the_line_and_the_view_share_the_keys() {
    let mut app = at(View::Made(Origin::Message(1)));
    control(&mut app, b'k');
    write(&mut app, "one two");
    assert_eq!(app.editor.text(), "one two");
    control(&mut app, b'k');
    assert_eq!(app.focus, None);
    press(&mut app, keys::TAB);
    press(&mut app, keys::SPACE);
    assert!(shows(&mut app, "= 2"));
    assert_eq!(app.editor.text(), "one two", "it waits there");
}

#[test]
fn a_full_screen_shows_the_header_on_demand() {
    let mut app = at(View::Made(Origin::Message(1)));
    click(&mut app, Action::ToggleFull);
    let point = |app: &mut App, y| {
        let pressed = false;
        app.window(WindowEvent::Pointer { x: 9, y, pressed });
        is_shown(app, Action::ToggleFull)
    };
    assert!(!point(&mut app, 300));
    assert!(point(&mut app, 0));
    assert!(point(&mut app, HEADER as u32 - 1));
    assert!(!point(&mut app, HEADER as u32));
    press(&mut app, keys::ESCAPE);
    assert!(app.has_line() && app.view != View::Chat);
    press(&mut app, keys::F11);
    app.act(Action::BackToChat);
    app.act(Action::OpenView(1));
    assert!(app.has_line(), "every view begins as usual");
}

#[test]
fn a_change_never_becomes_a_question() {
    let mut app = at(View::Made(Origin::Message(1)));
    click(&mut app, Action::OpenChange);
    write(&mut app, "more");
    app.sends_when_ready = true;
    app.show(View::Devices);
    assert!(!app.sends_when_ready && !app.line.changes);
    assert_eq!(app.editor.text(), "more");
}
