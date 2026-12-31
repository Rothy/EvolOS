use super::*;
use crate::app::{App, Effect};
use std::{boxed::Box, string::ToString, vec, vec::Vec};

const ALL: Area = Area {
    x: 0,
    y: 0,
    width: 40,
    height: 30,
};

/// Room for a picture of this size.
pub(crate) fn memory(width: u32, height: u32) -> &'static [AtomicU32] {
    let points = (0..width * height).map(AtomicU32::new);
    Box::leak(points.collect::<Vec<_>>().into_boxed_slice())
}

/// What the cell at this place hears.
pub(crate) fn told(effects: &[Effect], at: usize) -> Vec<ToView> {
    let told = effects.iter().filter_map(|effect| match effect {
        Effect::Cells(Order::Tell { place, message }) if *place == at => Some(message.clone()),
        _ => None,
    });
    told.collect()
}

pub(crate) fn opened(effects: &[Effect]) -> Vec<usize> {
    let opened = effects.iter().filter_map(|effect| match effect {
        Effect::Cells(Order::Open { place, .. }) => Some(*place),
        _ => None,
    });
    opened.collect()
}

pub(crate) fn closed(effects: &[Effect]) -> Vec<usize> {
    let closed = effects.iter().filter_map(|effect| match effect {
        Effect::Cells(Order::Close { place }) => Some(*place),
        _ => None,
    });
    closed.collect()
}

/// The cell at this place draws in the size that it was asked for.
pub(crate) fn paint(app: &mut App, place: usize) {
    app.view();
    let area = app.view_at(place).expect("a view").area;
    let (width, height) = (area.width as u32, area.height as u32);
    app.view_memory(place, memory(width, height));
    let area = Area {
        width,
        height,
        ..ALL
    };
    app.view_event(place, drawn(width, height, area));
}

fn drawn(width: u32, height: u32, area: Area) -> FromView {
    FromView::Drawn {
        width,
        height,
        area,
    }
}

fn running() -> Hosted {
    let mut view = Hosted::new(ViewKind::Page, "https://example.com/", false);
    view.start(1, Duration::ZERO);
    view.set_visible(true);
    view.view(Rect::new(10, 20, 40, 30));
    view.give_memory(memory(40, 30));
    view.take_messages();
    view
}

#[test]
fn a_picture_waits_until_it_is_on_the_screen() {
    let mut view = running();
    let area = Rect::new(10, 20, 40, 30);
    assert!(view.event(drawn(40, 30, ALL)).is_some());
    assert_eq!(view.take_messages(), []);
    let first = view.view(area);
    assert_eq!(view.take_messages(), [ToView::Shown]);
    assert_eq!(first.len(), 2);
    assert_eq!(view.view(area), first, "nothing is new");
    assert_eq!(view.take_messages(), []);

    let part = Area {
        x: 5,
        y: 6,
        width: 7,
        height: 8,
    };
    view.event(drawn(40, 30, part));
    let second = view.view(area);
    assert_eq!(second[0], first[0], "the rest stays as it was");
    assert_eq!(second[1].visible, Rect::new(15, 26, 7, 8));
    assert_ne!(second[1].shape, first[1].shape);
}

#[test]
fn a_view_cannot_draw_outside_its_picture() {
    let mut view = running();
    let area = Rect::new(10, 20, 40, 30);
    assert_eq!(view.event(drawn(41, 30, ALL)), None, "an older size");
    assert_eq!(view.event(drawn(u32::MAX, 1, ALL)), None);
    assert!(!view.has_picture());
    view.event(drawn(40, 30, ALL));
    view.view(area);
    let wild = Area {
        x: 39,
        y: u32::MAX,
        width: u32::MAX,
        height: u32::MAX,
    };
    view.event(drawn(40, 30, wild));
    let items = view.view(area);
    assert_eq!(items[1].visible.intersection(area), items[1].visible);

    view.give_memory(memory(2, 2));
    assert_eq!(view.event(drawn(40, 30, ALL)), None, "too little memory");
}

#[test]
fn a_hidden_view_goes_on_without_the_screen() {
    let mut view = running();
    view.set_visible(false);
    view.event(drawn(40, 30, ALL));
    let expected = [ToView::Visible(false), ToView::Shown];
    assert_eq!(view.take_messages(), expected);
}

/// Somebody could have taken over its cell from there.
#[test]
fn the_screen_of_another_computer_is_only_a_picture() {
    let mut view = Hosted::new(ViewKind::Remote, "", false);
    view.start(1, Duration::ZERO);
    view.set_visible(true);
    let yes = "Say yes".to_string();
    let others = [
        FromView::Title(yes.clone()),
        FromView::Icon(yes.clone()),
        FromView::Problem(yes.clone()),
        FromView::Unused(Key {
            usage: keys::ENTER,
            ..Key::default()
        }),
        FromView::Text(yes.clone()),
        FromView::Link {
            text: yes.clone(),
            address: yes.clone(),
        },
        FromView::WasRead,
        FromView::Used {
            is_done: true,
            text: yes.clone(),
        },
        FromView::Values {
            text: yes.clone(),
            is_last: true,
        },
        FromView::Part {
            name: yes.clone(),
            y: 0,
            height: 9,
        },
        FromView::Open {
            address: yes.clone(),
        },
    ];
    for event in others {
        assert_eq!(view.event(event), None);
    }
    assert_eq!((&view.title[..], &view.problem[..]), ("", ""));
    assert_eq!((view.description(), view.in_words()), ("", None));

    view.event(FromView::Engine("EvolOS".into()));
    assert!(!view.is_over() && view.life != Life::Starting(Duration::ZERO));
    let size = FromView::RealSize(Some(true));
    assert_eq!(view.event(size.clone()), Some(size));
    view.view(Rect::new(10, 20, 40, 30));
    view.give_memory(memory(40, 30));
    assert!(view.event(drawn(40, 30, ALL)).is_some() && view.has_picture());
}

#[test]
fn a_view_that_never_answers_ends() {
    let mut view = running();
    let at = Duration::from_secs;
    view.event(FromView::Engine("Test 1".into()));
    view.tick(at(1));
    assert_eq!(view.take_messages(), [ToView::Check(1000)]);
    view.event(FromView::Alive(7));
    view.tick(at(3));
    assert!(view.is_silent(), "that was another question");
    let escape = Key {
        usage: keys::ESCAPE,
        ..Key::default()
    };
    assert!(!view.key(escape, None), "the way out stays free");
    view.event(FromView::Alive(1000));
    assert!(view.key(escape, None) && !view.is_silent());
    view.tick(at(4));
    assert_eq!(view.rest(), Some(HUNG + Duration::from_millis(1)));
    view.tick(at(25));
    assert!(view.is_over());
    assert_eq!(view.rest(), None);
    view.tell(ToView::Shown);
    assert_eq!(view.take_messages(), []);
}

#[test]
fn a_cell_that_never_starts_ends() {
    let mut view = running();
    view.tick(LONGEST_START);
    assert!(!view.is_over());
    view.tick(LONGEST_START + Duration::from_millis(1));
    assert!(view.is_over());
}

#[test]
fn a_view_hears_of_the_mouse_only_over_it() {
    let mut view = running();
    assert!(!view.point((1, 1), true));
    assert_eq!(view.take_messages(), []);
    assert!(view.point((11, 22), true));
    assert!(!view.point((1, 1), false));
    assert!(!view.point((0, 1), false));
    let pointer = |x, y, pressed| ToView::Pointer { x, y, pressed };
    let expected = [pointer(1, 2, true), pointer(-9, -19, false)];
    assert_eq!(view.take_messages(), expected);
}

/// The other computer must not take that for the end of a click or of a movement.
#[test]
fn a_button_that_nothing_comes_of_is_let_go_at_another_computer() {
    let pointer = |x, y, pressed| ToView::Pointer { x, y, pressed };
    let let_go = |mut view: Hosted, place| {
        view.view(Rect::new(10, 50, 40, 30));
        view.point((12, 55), true);
        view.take_messages();
        view.point(place, false);
        view.take_messages()
    };
    let remote = || Hosted::remote("Kitchen");
    let gone = pointer(-11, -51, false);
    assert_eq!(let_go(remote(), NOWHERE), [ToView::Leave, gone.clone()]);
    assert_eq!(let_go(remote(), (9, 49)), [pointer(-1, -1, false)]);
    assert_eq!(let_go(Hosted::camera("Camera"), NOWHERE), [gone]);
    let mut view = remote();
    view.view(Rect::new(10, 50, 40, 30));
    view.point((12, 55), false);
    view.take_messages();
    view.point(NOWHERE, false);
    assert_eq!(view.take_messages(), [pointer(-1, -1, false)], "not held");
}

#[test]
fn a_view_has_short_words_in_one_line() {
    let mut view = running();
    view.event(FromView::Title("a\nb\u{7}".into()));
    assert!(!view.title.contains(['\n', '\u{7}']));
    view.event(FromView::Title("x".repeat(900)));
    assert_eq!(view.title.len(), MAX_TITLE);
    let load = FromView::Load {
        id: 1,
        address: "https://example.com/".into(),
    };
    assert_eq!(view.event(load.clone()), Some(load));
    view.open("https://example.com/b", false);
    assert_eq!(view.title, "");
    assert_eq!(view.take_messages().len(), 1);
    assert_eq!(vec![view.is_over()], [false]);
}
