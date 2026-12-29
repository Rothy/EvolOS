use super::*;
use crate::{
    app::{Action, Effect, tests::*},
    drivers::tests::{build, cell, device, go_to, plug, ready},
    hosted::{
        Order,
        tests::{closed, opened, paint, told},
    },
};
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{
    CellState, End, FromView, Key, ModelRequest, Paper, ToView, WindowEvent, WorkshopEvent, keys,
};
use evolos_setup::Action as Change;
use evolos_workshop_view::Action as Work;
use std::vec;

fn camera(port: u8) -> UsbDevice {
    UsbDevice {
        name: "Cam".into(),
        classes: vec![0x0E_0100, 0x0E_0200],
        ..device(7, port)
    }
}

/// With these devices, as they are plugged in.
fn with(devices: &[UsbDevice]) -> App {
    let mut app = ready();
    plug(&mut app, devices);
    app.view();
    app.take_effects();
    app
}

/// Where the cells of a camera start, and with which device.
fn started_cameras(effects: &[Effect]) -> Vec<(usize, Vec<u8>)> {
    let started = effects.iter().filter_map(|effect| match effect {
        Effect::Cells(Order::Camera { place, device }) => Some((*place, device.clone())),
        _ => None,
    });
    started.collect()
}

/// The camera runs and shows a picture.
fn running() -> App {
    let mut app = with(&[camera(1)]);
    enter(&mut app, "open camera");
    app.view();
    assert_eq!(started_cameras(&app.take_effects()), [(0, vec![1, 1])]);
    paint(&mut app, 0);
    app.view();
    app.take_effects();
    app
}

/// The person writes this below the picture.
fn below(app: &mut App, text: &str) {
    app.focus = Some(Action::Write);
    enter(app, text);
}

fn hint(app: &App) -> &str {
    app.hint.as_ref().map_or("", |(text, _)| text)
}

#[test]
fn a_person_opens_the_camera_in_three_ways() {
    let ways: [fn(&mut App); 3] = [
        |app| enter(app, "open camera"),
        |app| {
            app.act(Action::OpenDevices);
            app.change_device(DeviceChange::OpenCamera(0));
        },
        |app| app.change(Change::Driver(0)),
    ];
    for open in ways {
        let mut app = with(&[camera(1)]);
        open(&mut app);
        assert_eq!(app.view, IS_ON);
        assert!(app.editor.is_blank());
        assert_eq!(app.state_of_camera().0, "The camera starts.");
        app.view();
        let effects = app.take_effects();
        assert_eq!(started_cameras(&effects), [(0, vec![1, 1])]);
        assert!(opened(&effects).is_empty(), "no other view");
        assert!(told(&effects, 0).contains(&ToView::Visible(true)));
        paint(&mut app, 0);
        let (text, color) = app.state_of_camera();
        assert_eq!(text, "The camera is on. Nothing is stored or sent.");
        assert_eq!(color, LIVING);
        assert!(!is_shown(&mut app, Action::OpenChange), "nobody made it");
        assert!(is_shown(&mut app, Action::BackToChat));
        assert_eq!(app.kept.sorted(None).len(), ready().kept.sorted(None).len());
    }
}

#[test]
fn the_camera_ends_as_soon_as_nobody_sees_it() {
    let leave: [fn(&mut App); 5] = [
        |app| {
            // The view has no use for any key.
            let key = Key {
                usage: keys::ESCAPE,
                ..Key::default()
            };
            app.view_event(0, FromView::Unused(key));
        },
        |app| click(app, Action::BackToChat),
        |app| below(app, "close camera"),
        |app| below(app, "settings"),
        |app| app.act(Action::OpenDevices),
    ];
    for leave in leave {
        let mut app = running();
        leave(&mut app);
        assert_ne!(app.view, IS_ON);
        assert_eq!(closed(&app.take_effects()), [0]);
        assert!(app.open.is_empty());
        app.change(Change::Close);
        app.change_device(DeviceChange::Close);
        assert_eq!(app.view, View::Chat, "nothing leads back to it");
        enter(&mut app, "open camera");
        app.view();
        assert_eq!(started_cameras(&app.take_effects()).len(), 1);
    }
    let mut app = running();
    app.act(Action::Power);
    app.act(Action::Cancel);
    app.window(WindowEvent::Surface {
        width: 500,
        height: 800,
    });
    app.act(Action::ToggleCells);
    app.view();
    let effects = app.take_effects();
    assert!(told(&effects, 0).contains(&ToView::Visible(false)));
}

#[test]
fn the_same_order_twice_changes_nothing() {
    let mut app = running();
    below(&mut app, "open camera");
    assert_eq!(app.view, IS_ON);
    assert!(app.editor.is_blank());
    let effects = app.take_effects();
    assert_eq!(
        (started_cameras(&effects), closed(&effects)),
        (vec![], vec![])
    );
}

#[test]
fn without_a_camera_the_text_stays() {
    let mut app = with(&[device(1, 1)]);
    enter(&mut app, "open camera");
    assert_eq!(hint(&app), NONE);
    assert_eq!(app.editor.text(), "open camera");
    assert_eq!(app.view, View::Chat);
    app.editor.clear();
    enter(&mut app, "close camera");
    assert_eq!(hint(&app), OFF);
}

#[test]
fn with_two_cameras_the_person_chooses() {
    let mut app = with(&[camera(1), camera(2)]);
    enter(&mut app, "open camera");
    assert_eq!(app.view, View::Devices);
    app.change_device(DeviceChange::OpenCamera(1));
    app.view();
    assert_eq!(started_cameras(&app.take_effects()), [(0, vec![1, 2])]);
}

#[test]
fn a_problem_can_be_tried_again() {
    for is_lost in [false, true] {
        let mut app = running();
        if is_lost {
            app.view_lost(0);
        } else {
            app.view_event(0, FromView::Problem("It does not work.".into()));
        }
        assert_eq!(app.state_of_camera(), (OFF.into(), AMBER));
        // It may be somewhere else by then.
        plug(&mut app, &[camera(4)]);
        click(&mut app, Action::OpenAgain);
        let effects = app.take_effects();
        assert_eq!(started_cameras(&effects), [(0, vec![1, 4])]);
        assert_eq!(app.state_of_camera().0, "The camera starts.");
    }
}

#[test]
fn a_driver_of_the_person_comes_first() {
    let camera = camera(1);
    let mut app = with(std::slice::from_ref(&camera));
    build(&mut app, &camera, "first()");
    app.show(View::Chat);
    app.change(Change::Driver(0));
    assert_eq!(app.view, View::Devices);
    app.show(View::Chat);
    app.sends_when_ready = false;
    enter(&mut app, "open camera");
    assert_eq!(app.view, View::Devices);
}

const OWN: &str = "function start() { camera.modes([]); }";

#[test]
fn a_camera_on_trial_leads_back_to_the_workshop() {
    let camera = device(1, 1);
    let mut app = with(std::slice::from_ref(&camera));
    app.workshop(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: OWN.into(),
        first: true,
    });
    go_to(&mut app, Step::Question, &camera);
    app.change_workshop(Work::Yes);
    go_to(&mut app, Step::Trying, &camera);
    go_to(&mut app, Step::Runs, &camera);
    app.show(View::Workshop);
    app.view();
    app.take_effects();
    app.change_workshop(Work::OpenCamera);
    assert_eq!(app.view, IS_ON);
    app.view();
    assert_eq!(started_cameras(&app.take_effects()), [(0, vec![1, 1])]);
    paint(&mut app, 0);
    click(&mut app, Action::BackToChat);
    assert_eq!(app.view, View::Workshop, "does it work?");
    assert_eq!(closed(&app.take_effects()), [0]);
}

#[test]
fn a_camera_with_an_own_driver_opens_like_any_other() {
    let camera = device(1, 1);
    let mut app = with(std::slice::from_ref(&camera));
    assert!(!app.has_camera());
    build(&mut app, &camera, OWN);
    for is_kept in [false, true] {
        if is_kept {
            app.workshop_lost();
            app.take_effects();
            assert!(!app.has_camera(), "it starts");
            cell(&mut app, 0, CellState::Running);
        }
        app.show(View::Chat);
        app.view();
        app.take_effects();
        app.sends_when_ready = false;
        enter(&mut app, "open camera");
        assert_eq!(app.view, IS_ON, "{is_kept}");
        app.view();
        assert_eq!(started_cameras(&app.take_effects()), [(0, vec![1, 1])]);
        paint(&mut app, 0);
        click(&mut app, Action::BackToChat);
        assert_eq!(app.view, View::Chat);
    }
}

const CALL: &str = r#"{"name": "show_camera", "arguments": {}}"#;

/// The model answers this question with a call.
fn asked(app: &mut App) -> bool {
    app.model_connected();
    app.model(crate::app::tests::ready(0));
    enter(app, "is my camera dusty");
    let knows = app.take_effects().iter().any(|effect| {
        matches!(effect, Effect::Model(ModelRequest::Facts { text, .. })
            if text.contains("show_camera"))
    });
    app.model(text(0, CALL));
    app.model(done(0, End::Finished, 90));
    knows
}

#[test]
fn a_model_needs_a_yes_for_the_camera() {
    let mut app = with(&[camera(1)]);
    assert!(asked(&mut app), "the model knows the action");
    assert_eq!(app.view, View::Chat);
    let call = evolos_actions::Call::ShowCamera;
    click(&mut app, Action::Run(call));
    assert_eq!(app.view, IS_ON);

    let mut app = with(&[device(1, 1)]);
    assert!(!asked(&mut app), "there is no camera");
    assert_eq!(app.question, None);
}
