//! Views in their cells, which can end, hang and say anything.

use super::*;
use crate::hosted::tests::{closed, opened, told};
use evolos_protocol::{FromView, ToView, ViewKind};

fn counted() -> App {
    let mut app = with_view(VIEW);
    click_on(&mut app, "B");
    assert!(shows(&mut app, "= 2"));
    app
}

/// Clicks where this text stands.
fn click_on(app: &mut App, label: &str) {
    let mut items = app.view().into_iter();
    let place = items.find_map(|item| match item.shape {
        Shape::Text {
            x, baseline, text, ..
        } if text == label => Some((x as u32, baseline as u32)),
        _ => None,
    });
    let (x, y) = place.expect("the text is there");
    for pressed in [true, false] {
        app.window(WindowEvent::Pointer { x, y, pressed });
        app.view();
    }
}

/// Without what the chat asks for besides.
fn told_now(app: &mut App) -> Vec<ToView> {
    app.view();
    told(&app.take_effects(), 0)
}

#[test]
fn a_view_that_ended_opens_again_from_the_beginning() {
    let mut app = counted();
    app.guests[0] = None;
    app.view_lost(0);
    assert!(shows(&mut app, "This view has stopped"));
    assert!(shows(&mut app, "Thing"), "the header still names it");
    assert_eq!(app.rest_of_cells(), None, "nobody waits for it");
    click(&mut app, Action::OpenAgain);
    assert!(shows(&mut app, "= 1") && !shows(&mut app, "stopped"));
    click_on(&mut app, "B");
    assert!(shows(&mut app, "= 2"), "it can be used again");
}

#[test]
fn an_endless_view_ends_alone() {
    let mut app = counted();
    app.act(Action::BackToChat);
    exchange_view(&mut app, &VIEW.replace("Thing", "Other"));
    app.take_effects();
    // Its cell no longer answers.
    app.guests[1] = None;
    let mut effects = Vec::new();
    for _ in 0..40 {
        app.tick(app.now + Duration::from_secs(1));
        app.view();
        effects.extend(app.take_effects());
    }
    assert_eq!(closed(&effects), [1]);
    assert!(shows(&mut app, "This view has stopped"));
    app.act(Action::OpenView(1));
    assert!(shows(&mut app, "= 2"), "the other view goes on");
}

fn exchange_view(app: &mut App, description: &str) {
    write(app, WISH);
    press(app, keys::ENTER);
    answer(app, description, End::Finished);
}

#[test]
fn a_view_gets_only_its_description_and_only_once() {
    let mut app = counted();
    app.guests[0] = None;
    told_now(&mut app);
    for (id, address) in [
        (7, ""),
        (8, "https://example.com/"),
        (9, "D:/EVOLOS/keys.kdbx"),
    ] {
        let address = address.into();
        app.view_event(0, FromView::Load { id, address });
        assert_eq!(told_now(&mut app), [ToView::Failed { id }]);
    }
    assert!(!app.shows_page(|_| true));
}

#[test]
fn a_view_can_say_anything_at_any_time() {
    let mut app = counted();
    app.guests[0] = None;
    let long = "x".repeat(800);
    let said = || {
        [
            FromView::Title("EvolOS".into()),
            FromView::Icon("lock".into()),
            FromView::Open {
                address: "https://example.com/".into(),
            },
            FromView::Text(long.clone()),
            FromView::WasRead,
            FromView::Used {
                is_done: true,
                text: long.clone(),
            },
            FromView::Part {
                name: long.clone(),
                y: u32::MAX,
                height: u32::MAX,
            },
            FromView::Values {
                text: long.clone(),
                is_last: false,
            },
            FromView::Values {
                text: "{".into(),
                is_last: true,
            },
        ]
    };
    let before = app.messages.len();
    for _ in 0..2000 {
        for event in said() {
            app.view_event(0, event);
        }
    }
    app.view();
    assert_eq!(app.messages.len(), before);
    assert_eq!(app.open[0].content.title, "Thing", "EvolOS names it");
    assert!(!app.shows_page(|_| true) && app.web.asked.is_none());
    assert!(app.open[0].content.description().len() < 2 << 20);
}

#[test]
fn a_button_stays_down_outside_the_view() {
    let mut app = counted();
    app.guests[0] = None;
    told_now(&mut app);
    let area = app.open[0].content.area;
    for (x, y, pressed) in [
        (area.x + 5, area.y + 5, true),
        (area.x + 9, 1, true),
        (area.x + 9, 1, false),
    ] {
        let (x, y) = (x as u32, y as u32);
        app.window(WindowEvent::Pointer { x, y, pressed });
        app.view();
    }
    let pointer = |x, y, pressed| ToView::Pointer { x, y, pressed };
    let expected = [
        pointer(5, 5, true),
        pointer(9, 1 - area.y, true),
        pointer(9, 1 - area.y, false),
    ];
    assert_eq!(told_now(&mut app), expected);
    assert!(matches!(app.view, View::Made(_)), "the header was not hit");
}

#[test]
fn each_view_has_its_own_cell() {
    let mut app = started();
    for name in ["One", "Two", "Three"] {
        app.act(Action::BackToChat);
        exchange_view(&mut app, &VIEW.replace("Thing", name));
    }
    let places = |app: &App| {
        let numbers = app.open.iter().map(|open| open.content.serial);
        numbers.map(|it| app.places.of(it)).collect::<Vec<_>>()
    };
    assert_eq!(places(&app), [Some(0), Some(1), Some(2)]);
    assert!(app.open.iter().all(|it| it.content.kind == ViewKind::Made));
    app.new_chat();
    app.view();
    assert!(app.guests.iter().all(Option::is_none), "all are closed");
    assert!(opened(&app.take_effects()).is_empty());
}
