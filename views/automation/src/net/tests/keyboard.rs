//! Everything works without a mouse, and the mouse moves the picture.

use evolos_actions::Layout;
use evolos_elements::font::Fonts;
use evolos_protocol::{Key, keys};

use super::*;
use crate::tests::press;

/// The key to the right of the zero, and the one after it.
const MINUS: u8 = keys::DIGIT_0 + 6;
const EQUALS: u8 = MINUS + 1;

fn press_with(view: &mut Automation, usage: u8, shift: bool) {
    let mut fonts = Fonts::new();
    view.view(&mut fonts, SIZE);
    let key = Key {
        usage,
        shift,
        ..Key::default()
    };
    if let Some(action) = view.key(&mut fonts, key, Layout::Us) {
        view.act(action);
    }
    view.view(&mut fonts, SIZE);
}

fn click(view: &mut Automation, from: (i32, i32), to: (i32, i32)) {
    let mut fonts = Fonts::new();
    view.view(&mut fonts, SIZE);
    let middle = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    for (place, button) in [(from, false), (from, true), (middle, true), (to, true)] {
        view.point(&mut fonts, place, button);
        view.view(&mut fonts, SIZE);
    }
    if let Some(action) = view.point(&mut fonts, to, false) {
        view.act(action);
    }
    view.view(&mut fonts, SIZE);
}

/// The name of what is in the middle.
fn selected(view: &Automation) -> Option<String> {
    let node = view.net.net.node(view.net.selected?)?;
    Some(words::name(&view.net.net, node).to_string())
}

#[test]
fn a_person_walks_through_the_net_with_the_arrow_keys() {
    let (net, pump) = example::garden();
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(pump)));
    // The first key goes to the first start.
    press_with(&mut view, keys::DOWN, false);
    press_with(&mut view, keys::ENTER, false);
    assert_eq!(selected(&view).as_deref(), Some("06:30"));
    // Past the word on the line to what follows.
    press_with(&mut view, keys::RIGHT, false);
    assert!(matches!(view.focus, Some(Action::Net(Step::Explain(_)))));
    press_with(&mut view, keys::ENTER, false);
    assert!(says(
        &mut view,
        "The garden gets water in the morning and at noon."
    ));
    press_with(&mut view, keys::RIGHT, false);
    press_with(&mut view, keys::ENTER, false);
    assert_eq!(selected(&view).as_deref(), Some("Pump"));
    press_with(&mut view, keys::LEFT, false);
    assert_ne!(view.focus, Some(Action::Net(Step::Select(pump))));
}

#[test]
fn escape_goes_back_one_step_after_the_other() {
    let (net, pump) = example::garden();
    let mut view = showing(net);
    view.act(Action::Net(Step::Select(pump)));
    view.act(Action::Net(Step::Explain(0)));
    let escape = |view: &mut Automation| press_with(view, keys::ESCAPE, false);
    escape(&mut view);
    assert_eq!((view.net.explained, view.net.selected), (None, Some(pump)));
    escape(&mut view);
    assert_eq!((view.net.selected, view.net.is_open), (None, true));
    assert_eq!(view.net.marked, Some(pump), "it stays bright");
    escape(&mut view);
    assert!(!view.net.is_open);
    // Now it closes the view, as before.
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}

#[test]
fn the_tab_key_reaches_everything() {
    let (net, pump) = example::garden();
    for select in [false, true] {
        let mut view = showing(net.clone());
        if select {
            view.act(Action::Net(Step::Select(pump)));
        }
        view.view(&mut Fonts::new(), SIZE);
        let count = view.stops.len();
        let mut seen = Vec::new();
        for _ in 0..count {
            press_with(&mut view, keys::TAB, false);
            let focus = view.focus.expect("a focus");
            assert!(!seen.contains(&focus), "{focus:?} twice");
            // It is also on the screen.
            assert!(
                view.hits.iter().any(|(_, action)| *action == focus),
                "{focus:?}"
            );
            seen.push(focus);
        }
        assert!(view.is_at_end(true));
    }
}

#[test]
fn keys_zoom_and_move_the_whole_net() {
    let mut view = showing(example::many(300));
    view.view(&mut Fonts::new(), SIZE);
    let far = view.net.camera;
    press_with(&mut view, EQUALS, false);
    assert_ne!(view.net.camera, far, "the plus, also without Shift");
    press_with(&mut view, MINUS, false);
    assert_eq!(view.net.camera.zoom, far.zoom);
    // Enter opens a room, and there the keys go from thing to thing.
    press_with(&mut view, keys::DOWN, false);
    assert!(matches!(view.focus, Some(Action::Net(Step::Room(_)))));
    press_with(&mut view, keys::ENTER, false);
    assert!(matches!(view.focus, Some(Action::Net(Step::Spot(_)))));
    for _ in 0..30 {
        press_with(&mut view, keys::DOWN, false);
        let focus = view.focus.expect("a focus");
        assert!(view.hits.iter().any(|(_, action)| *action == focus));
    }
    let before = view.net.camera;
    press_with(&mut view, keys::UP, true);
    assert_ne!(view.net.camera, before);
    press_with(&mut view, keys::HOME, false);
    assert_eq!(view.net.camera, far);
}

#[test]
fn a_drag_moves_the_picture_and_selects_nothing() {
    let mut view = showing(example::many(300));
    view.act(Action::Net(Step::Room(4)));
    view.view(&mut Fonts::new(), SIZE);
    let is_spot = |action: Action| matches!(action, Action::Net(Step::Spot(_)));
    let hits = view.hits.iter().filter(|(_, action)| is_spot(*action));
    let (area, _) = *hits.max_by_key(|(area, _)| area.height).unwrap();
    let place = (area.x + area.width / 2, area.y + area.height / 2);
    let before = view.net.camera;
    click(&mut view, place, (place.0 - 90, place.1 - 60));
    assert_ne!(view.net.camera, before);
    assert_eq!(view.net.selected, None);
    let before = view.net.camera;
    view.view(&mut Fonts::new(), SIZE);
    let hits = view.hits.iter().filter(|(_, action)| is_spot(*action));
    let (area, _) = *hits.max_by_key(|(area, _)| area.height).unwrap();
    let place = (area.x + area.width / 2, area.y + area.height / 2);
    // A hand that trembles still selects.
    click(&mut view, place, (place.0 + 2, place.1 + 1));
    assert_eq!(view.net.camera, before);
    assert!(view.net.selected.is_some());
    view.act(Action::Net(Step::ToWhole));
    view.view(&mut Fonts::new(), SIZE);
    let zoom = view.net.camera.zoom;
    view.wheel(1);
    assert!(view.net.camera.zoom > zoom);
}

#[test]
fn news_do_not_take_away_the_focus() {
    let mut view = own_net([freezer(2, Watched::Well), freezer(3, Watched::Well)]);
    let name = |view: &Automation, node: u32| view.net.net.nodes()[node as usize].about.clone();
    let is_board = |node: &Node| node.about == "Board 3";
    let board = view.net.net.nodes().iter().position(is_board).unwrap() as u32;
    view.act(Action::Net(Step::Select(board)));
    press_with(&mut view, keys::DOWN, false);
    let Some(Action::Net(Step::Select(focus))) = view.focus else {
        panic!("{:?}", view.focus);
    };
    let what = view.net.net.nodes()[focus as usize].what.clone();
    // The first one goes, so all numbers are other ones now.
    view.event(AutomationEvent::SensorGone(freezer(2, Watched::Well).id));
    view.view(&mut Fonts::new(), SIZE);
    let middle = view.net.selected.expect("the same one");
    assert_eq!(name(&view, middle), "Board 3");
    let Some(Action::Net(Step::Select(focus))) = view.focus else {
        panic!("{:?}", view.focus);
    };
    assert_eq!(view.net.net.nodes()[focus as usize].what, what);
    // The one in the middle goes too.
    view.event(AutomationEvent::Sensor(freezer(4, Watched::Well)));
    view.event(AutomationEvent::SensorGone(freezer(3, Watched::Well).id));
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.net.selected, None);
}
