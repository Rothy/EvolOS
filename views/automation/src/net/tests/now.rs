//! The page that says how it is now: the sentence, the rooms and what a click there does.

use super::*;
use evolos_protocol::{ControlProblem, Sensor, ThingKind, Use};

/// What is written there, as a person reads it.
fn now(things: impl IntoIterator<Item = Thing>) -> Automation {
    let mut view = Automation::default();
    view.tick(NOW);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    learn_net(&mut view, 1, &Net::default());
    for one in things {
        view.event(AutomationEvent::Thing(one));
    }
    act(&mut view, Step::Now);
    view
}

fn room(view: &mut Automation, name: &str) -> Step {
    let key = Key::Room(name.to_lowercase());
    let place = view.net.model.place(&key).expect("the room");
    Step::Node(view.net.model.places[place].id)
}

fn switches(view: &mut Automation) -> Vec<Action> {
    view.view(&mut Fonts::new(), SIZE);
    let stops = view.stops.iter().map(|stop| stop.action);
    stops
        .filter(|one| matches!(one, Action::Switch(..)))
        .collect()
}

fn door(owner: u8, room: &str, on: Option<bool>) -> Thing {
    let mut door = window(owner, room, on);
    door.id.name = "terrace door".into();
    door
}

#[test]
fn the_sentence_says_what_is_on_and_open() {
    let lamp = |owner, on| output(owner, "lamp", "Kitchen", Some(on));
    let fan = |owner, on| output(owner, "fan", "Kitchen", Some(on));
    let shut = || window(9, "Kitchen", Some(true));
    for (things, wanted) in [
        (vec![lamp(1, true)], "One lamp is on: Lamp."),
        (vec![lamp(1, true), lamp(2, true)], "Two lamps are on."),
        (vec![lamp(1, false)], "The lamp is off."),
        (vec![lamp(1, false), lamp(2, false)], "All lamps are off."),
        (
            vec![lamp(1, true), fan(2, true)],
            "One lamp is on: Lamp. One other thing is on: Fan.",
        ),
        (
            vec![lamp(1, false), fan(2, true)],
            "The lamp is off. One thing is on: Fan.",
        ),
        (vec![fan(1, false), fan(2, false)], "Nothing is on."),
        (
            vec![lamp(1, false), shut(), window(8, "Hall", Some(true))],
            "The lamp is off. All windows are closed.",
        ),
        (
            vec![shut(), window(8, "Hall", Some(false))],
            "One window is open: Window (Hall).",
        ),
        (
            vec![door(7, "Hall", Some(false)), window(8, "Hall", Some(false))],
            "Two windows and doors are open.",
        ),
        (vec![door(7, "Hall", Some(true))], "The door is closed."),
        (
            Vec::from_iter((1..=13).map(|one| lamp(one, true))),
            "13 lamps are on.",
        ),
    ] {
        assert!(says(&mut now(things), wanted), "{wanted}");
    }
}

/// Somebody decides in bed whether to get up once more, so nothing is called off or closed
/// that nobody has measured.
#[test]
fn the_sentence_never_claims_what_nobody_knows() {
    let away = Thing {
        is_reached: false,
        ..output(2, "lamp", "Hall", Some(false))
    };
    let mut view = now([lamp(), away.clone()]);
    assert!(says(
        &mut view,
        "One device is not reached: Board 2. No other lamp is on."
    ));
    assert!(says(&mut view, "not reached"));
    // Two things of the same device are one reason.
    let other = Thing {
        id: ThingId {
            name: "fan".into(),
            ..away.id.clone()
        },
        ..away
    };
    view.event(AutomationEvent::Thing(other));
    assert!(says(&mut view, "One device is not reached: Board 2."));

    let mut view = now([output(1, "lamp", "Kitchen", None), window(2, "Hall", None)]);
    assert!(says(&mut view, "EvolOS does not know yet how it is now."));
    assert!(says(&mut view, "not known"));
    for lie in ["off", "closed"] {
        assert!(!says(&mut view, lie), "{lie}");
    }

    // A contact that was measured long ago is no closed window.
    let old = Thing {
        measured: Some(NOW - Duration::from_secs(3600)),
        ..window(1, "Kitchen", Some(true))
    };
    assert!(!says(&mut now([old]), "closed"));
}

/// "Nothing else is open" is only true after everything that could be open was named.
#[test]
fn the_sentence_names_what_is_not_known_before_it_calms_anybody() {
    let lamp = |owner, on| output(owner, &format!("lamp {owner}"), "Kitchen", on);
    let fan = |on| output(9, "fan", "Kitchen", on);
    let old = Thing {
        measured: Some(NOW - Duration::from_secs(3600)),
        ..window(1, "Kitchen", Some(true))
    };
    let (kitchen, hall) = (window(1, "Kitchen", None), |on| window(2, "Hall", on));
    for (things, wanted) in [
        (
            vec![kitchen.clone(), hall(Some(true))],
            "One state is not known: Window (Kitchen). Nothing else is open.",
        ),
        (
            vec![old, hall(Some(true))],
            "One state is not known: Window (Kitchen). Nothing else is open.",
        ),
        (
            vec![kitchen.clone(), hall(Some(false))],
            "One state is not known: Window (Kitchen). One window is open: Window (Hall).",
        ),
        (
            vec![lamp(1, None), lamp(2, Some(false))],
            "One state is not known: Lamp 1. No other lamp is on.",
        ),
        (
            vec![lamp(1, None), lamp(2, Some(true))],
            "One state is not known: Lamp 1. One lamp is on: Lamp 2.",
        ),
        (
            vec![lamp(1, Some(false)), fan(None)],
            "One state is not known: Fan. The lamp is off.",
        ),
        (
            vec![lamp(1, None), lamp(2, None), hall(Some(true))],
            "Two states are not known. The window is closed.",
        ),
    ] {
        assert!(says(&mut now(things), wanted), "{wanted}");
    }

    // As long as some devices have not answered, one of them can have a lamp that is on.
    let mut view = now([lamp(1, Some(false)), hall(Some(true))]);
    assert!(says(&mut view, "The lamp is off. The window is closed."));
    for state in [DevicesState::Missing, DevicesState::Passive] {
        view.event(AutomationEvent::Devices(state));
        assert!(!says(&mut view, "The lamp is off."), "{state:?}");
        assert!(!says(&mut view, "The window is closed."), "{state:?}");
        assert!(says(&mut view, "EvolOS does not know yet how it is now."));
    }
    let mut view = now([lamp(1, Some(true))]);
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    assert!(says(&mut view, "One lamp is on: Lamp 1."));
}

#[test]
fn a_click_switches_and_says_what_happens() {
    let mut view = now([lamp(), window(4, "Kitchen", Some(true))]);
    let [action] = switches(&mut view)[..] else {
        panic!("a window cannot be switched");
    };
    assert!(matches!(action, Action::Switch(_, true)));
    view.act(action);
    let sent = view.take_effects();
    let [AutomationRequest::Switch { id, on: true, .. }] = sent[..] else {
        panic!("{sent:?}");
    };
    assert!(says(&mut view, "switching on"));
    assert!(says(&mut view, "The lamp is off."), "a wish is no state");
    view.event(AutomationEvent::Waiting { id });
    assert!(says(&mut view, "waits for you"));
    view.event(AutomationEvent::Switched { id, on: true });
    let on = output(1, "lamp", "Kitchen", Some(true));
    view.event(AutomationEvent::Thing(on));
    assert!(says(&mut view, "One lamp is on: Lamp."));
    let off = switches(&mut view);
    assert!(matches!(off[..], [Action::Switch(_, false)]));

    view.act(off[0]);
    let Some(AutomationRequest::Switch { id, .. }) = view.take_effects().pop() else {
        panic!("nothing was sent");
    };
    let problem = ControlProblem::Unreachable;
    view.event(AutomationEvent::Failed { id, problem });
    assert!(says(&mut view, "The device was not reached"));
}

#[test]
fn what_may_not_be_switched_is_only_to_look_at() {
    let locked = Thing {
        may_switch: false,
        ..lamp()
    };
    assert!(switches(&mut now([locked])).is_empty());
    let mut view = now([lamp()]);
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert!(switches(&mut view).is_empty());
    assert!(says(
        &mut view,
        "Your automations run on another computer of your unit."
    ));
}

/// What somebody wanted differs from what was measured.
#[test]
fn a_lamp_that_does_not_do_what_it_should_says_so() {
    let wanted = Thing {
        desired: Some(true),
        ..lamp()
    };
    assert!(says(&mut now([wanted]), "off, should be on"));
}

#[test]
fn a_room_alone_shows_everything_in_it() {
    let many = (1..=12).map(|one| output(one, &format!("lamp {one}"), "Kitchen", Some(one == 12)));
    let others = [button(), window(20, "Hall", Some(true))];
    let mut view = now(many.chain(others));
    assert!(says(&mut view, "5 more"));
    assert!(says(&mut view, "show all"));
    assert!(!says(&mut view, "Lamp 12 on"));
    assert!(!says(&mut view, "Button"), "it says nothing about now");

    let kitchen = room(&mut view, "Kitchen");
    act(&mut view, kitchen);
    assert!(!says(&mut view, "5 more"));
    assert!(says(&mut view, "Lamp 12 on"));
    assert!(!says(&mut view, "Hall"));
    assert!(
        !says(&mut view, "closed"),
        "the sentence is about this room"
    );
    // The same click leads back.
    act(&mut view, kitchen);
    assert!(says(&mut view, "Hall"));
    let hall = room(&mut view, "Hall");
    act(&mut view, hall);
    assert!(says(&mut view, "Button"));

    // Escape closes one after the other.
    press(&mut view, keys::ESCAPE);
    assert!(says(&mut view, "Kitchen"));
    press(&mut view, keys::ESCAPE);
    assert!(view.is_picture_shown());
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
}

/// What was selected before in the net would hide rooms here.
#[test]
fn it_begins_with_all_rooms() {
    let mut view = home();
    let garden = room(&mut view, "Garden");
    act(&mut view, garden);
    act(&mut view, Step::Now);
    for name in ["Garden", "Kitchen", "Office", "21 °C"] {
        assert!(says(&mut view, name), "{name}");
    }
    act(&mut view, Step::ToNet);
    assert!(view.is_picture_shown());
    // The next time, Automation begins with the net.
    act(&mut view, Step::Now);
    view.act(Action::Close);
    assert!(view.is_picture_shown());
}

#[test]
fn a_draft_waits_in_the_net() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    act(&mut view, Step::Now);
    assert_eq!(view.question_key(), None);
    assert!(view.leaves_letters(), "they mean the line of the chat");
    let kitchen = room(&mut view, "Kitchen");
    act(&mut view, kitchen);
    press(&mut view, keys::ESCAPE);
    press(&mut view, keys::ESCAPE);
    assert!(view.is_picture_shown());
    assert!(view.net.draft.is_some());
    assert!(view.question_key().is_some());
}

#[test]
fn only_what_is_in_the_net_is_there() {
    let mut view = home();
    let other = Net {
        name: "Nothing".into(),
        joins: evolos_protocol::Joins::Nothing,
        ..Net::default()
    };
    learn_net(&mut view, 2, &other);
    act(&mut view, Step::Now);
    act(&mut view, Step::Net(2));
    assert!(view.is_net_shown() && !view.is_picture_shown());
    assert!(says(
        &mut view,
        "Nothing in this net can be switched or measured yet."
    ));
    assert!(!says(&mut view, "Kitchen"));
    act(&mut view, Step::Net(1));
    assert!(says(&mut view, "Kitchen"));
}

#[test]
fn a_wrong_value_stands_in_its_room() {
    let warm = |watched| Sensor {
        room: Some("Cellar".into()),
        watched,
        ..crate::tests::cards::freezer(9, watched)
    };
    let mut view = now([]);
    let since = NOW - Duration::from_secs(600);
    view.event(AutomationEvent::Sensor(warm(Watched::Alert { since })));
    let mut humid = sensor(8, "humidity", 48_000);
    humid.room = Some("Cellar".into());
    humid.what_for = Some(Use::Room);
    view.event(AutomationEvent::Sensor(humid));
    assert!(says(&mut view, "Cellar"));
    assert!(says(&mut view, "48 %"));
    assert!(says(&mut view, "This is measured now."));
    let red = evolos_elements::style::RED;
    let items = view.view(&mut Fonts::new(), SIZE);
    assert!(items.iter().any(|item| matches!(
        item.shape,
        evolos_elements::paint::Shape::Box { color, border: Some(_), .. } if color == red
    )));
}

/// Nobody hits the right lamp if it moves when another one goes on.
#[test]
fn everything_keeps_its_place() {
    let places = |on: bool| {
        let lamps = (1..=9).map(|one| {
            let room = ["Kitchen", "Hall", "Office"][one as usize % 3];
            output(one, &format!("lamp {one}"), room, Some(on))
        });
        let mut view = now(lamps);
        view.view(&mut Fonts::new(), SIZE);
        let hits = view.hits.iter().filter(|(_, action)| {
            matches!(action, Action::Switch(..) | Action::Net(Step::Node(_)))
        });
        let middles = hits.map(|(area, _)| area.y + area.height / 2);
        middles.collect::<Vec<_>>()
    };
    assert_eq!(places(true), places(false));
}

/// In any window, nothing lies on something else, and the keyboard reaches all of it.
#[test]
fn nothing_covers_something_else() {
    let things = (0..30).map(|one: u8| {
        let room = format!("Room {}", one % 9);
        let thing = output(one, &format!("a lamp with number {one}"), &room, Some(true));
        Thing {
            kind: ThingKind::Output,
            ..thing
        }
    });
    let mut view = now(things);
    for size in [
        (1920, 1080),
        SIZE,
        (1024, 768),
        (800, 600),
        (480, 640),
        (320, 480),
    ] {
        view.view(&mut Fonts::new(), size);
        let stops = view
            .stops
            .iter()
            .filter(|stop| matches!(stop.action, Action::Switch(..) | Action::Net(Step::Node(_))));
        let stops: Vec<_> = stops.map(|stop| stop.area).collect();
        assert_eq!(stops.len(), 39, "{size:?}");
        for (place, one) in stops.iter().enumerate() {
            assert!(one.x >= 0 && one.right() <= size.0, "{size:?} {one:?}");
            for other in &stops[..place] {
                // The corners of the box around a circle are empty.
                let both = one.grown(-8).intersection(other.grown(-8));
                assert!(both.is_empty(), "{size:?}: {one:?} {other:?}");
            }
        }
    }
    view.view(&mut Fonts::new(), (480, 640));
    for _ in 0..39 {
        let before = view.focus;
        view.move_focus(true);
        assert_ne!(view.focus, before);
        view.view(&mut Fonts::new(), (480, 640));
        let stop = view
            .stops
            .iter()
            .find(|stop| Some(stop.action) == view.focus);
        let stop = stop.expect("the focus is there");
        assert!(stop.area.y >= 0 && stop.area.bottom() <= 640, "{stop:?}");
    }
}
