//! What a person wants to see of the rooms, and how it is kept.

use super::*;
use evolos_actions::wanted_rooms;
use evolos_protocol::{KnownGroup, MAX_ROOM_VIEWS, RoomPart, RoomView, Sensor, Use};

use crate::NoSight;

/// Two rooms with lamps, a fan, a window, a door and values.
pub(super) fn rooms() -> Automation {
    let mut view = Automation::default();
    view.tick(NOW);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    learn_net(&mut view, 1, &Net::default());
    let mut door = window(5, "Hall", Some(true));
    door.id.name = "front door".into();
    for one in [
        output(1, "sink lamp", "Kitchen", Some(false)),
        output(2, "fan", "Kitchen", Some(true)),
        window(3, "Kitchen", Some(true)),
        output(4, "hall lamp", "Hall", Some(true)),
        door,
    ] {
        view.event(AutomationEvent::Thing(one));
    }
    for (owner, what, room, value) in [
        (6, "temperature", "Kitchen", 21_000),
        (7, "humidity", "Hall", 48_000),
    ] {
        view.event(AutomationEvent::Sensor(Sensor {
            room: Some(room.into()),
            what_for: Some(Use::Room),
            ..sensor(owner, what, value)
        }));
    }
    act(&mut view, Step::Now);
    view
}

pub(super) fn see(view: &mut Automation, text: &str) -> Result<(), NoSight> {
    view.see(&wanted_rooms(text).expect(text))
}

/// The view after this sentence.
fn with(text: &str) -> Automation {
    let mut view = rooms();
    assert_eq!(see(&mut view, text), Ok(()), "{text}");
    view
}

/// What of these is there.
pub(super) fn there(view: &mut Automation) -> Vec<&'static str> {
    // With their states, because the line above names what is left out.
    let all = [
        ("Sink lamp", " off"),
        ("Fan", " on"),
        ("Window", " closed"),
        ("Hall lamp", " on"),
        ("Front door", " closed"),
        ("21 °C", ""),
        ("48 %", ""),
    ];
    let there = all.map(|(name, state)| says(view, &format!("{name}{state}")).then_some(name));
    there.into_iter().flatten().collect()
}

fn kept(only: &[RoomPart], name: &str) -> RoomView {
    RoomView {
        name: name.into(),
        net: 1,
        only: only.to_vec(),
        ..RoomView::default()
    }
}

/// What was sent to be kept, with its answer.
pub(super) fn save(view: &mut Automation, given: u32) -> (Option<u32>, RoomView) {
    let sent = view.take_effects().pop();
    let Some(AutomationRequest::SaveView {
        id,
        number,
        view: new,
    }) = sent
    else {
        panic!("{sent:?}");
    };
    let event = AutomationEvent::View {
        number: number.unwrap_or(given),
        view: new.clone(),
    };
    view.event(event);
    view.event(AutomationEvent::Chosen { id });
    (number, new)
}

#[test]
fn a_sentence_says_what_is_shown() {
    for (text, wanted) in [
        ("only the lamps", &["Sink lamp", "Hall lamp"][..]),
        ("Nur die Türen und Fenster", &["Window", "Front door"]),
        ("only the lamps in the kitchen", &["Sink lamp"]),
        ("show the hall", &["Hall lamp", "Front door", "48 %"]),
        ("without the hall", &["Sink lamp", "Fan", "Window", "21 °C"]),
        ("only the temperatures", &["21 °C"]),
        ("nur Werte", &["21 °C", "48 %"]),
        ("only other things", &["Fan"]),
        ("only the fan and the front door", &["Fan", "Front door"]),
        (
            "only the kitchen without the fan",
            &["Sink lamp", "Window", "21 °C"],
        ),
        ("only hall lamp", &["Hall lamp"]),
        (
            "larger",
            &[
                "Sink lamp",
                "Fan",
                "Window",
                "Hall lamp",
                "Front door",
                "21 °C",
                "48 %",
            ],
        ),
    ] {
        assert_eq!(there(&mut with(text)), wanted, "{text}");
    }
}

/// One sentence after the other, each about what is there now.
#[test]
fn the_next_sentence_goes_on_from_there() {
    let mut view = with("only the lamps");
    see(&mut view, "also the doors").unwrap();
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp", "Front door"]);
    see(&mut view, "without the lamps").unwrap();
    assert_eq!(there(&mut view), ["Front door"]);
    assert_eq!(see(&mut view, "without the doors"), Err(NoSight::Nothing));
    assert_eq!(see(&mut view, "also the kitchen"), Err(NoSight::Mixed));
    let unknown = NoSight::Unknown("sauna".into());
    assert_eq!(see(&mut view, "only the lamps and the sauna"), Err(unknown));
    assert_eq!(there(&mut view), ["Front door"], "nothing has happened");
    see(&mut view, "everything").unwrap();
    assert_eq!(there(&mut view).len(), 7);

    see(&mut view, "without the lamps and the fan").unwrap();
    assert!(says(&mut view, "Left out: Lamps, Fan."));
    see(&mut view, "the lamps too").unwrap();
    assert!(says(&mut view, "Left out: Fan."));
    act(&mut view, Step::Show(None));
    assert_eq!(there(&mut view).len(), 7);
}

/// Somebody who sees only a part must not take it for the whole home.
#[test]
fn the_sentence_is_about_what_is_shown() {
    for (text, wanted) in [
        (
            "only lamps and doors",
            "One lamp is on: Hall lamp. The door is closed.",
        ),
        (
            "only the kitchen",
            "The lamp is off here. One thing is on here: Fan. The window is closed here.",
        ),
        ("only the sink lamp", "The lamp is off here."),
        ("without the fan", "One lamp is on here: Hall lamp."),
        ("only the temperatures", "This is measured now."),
    ] {
        assert!(says(&mut with(text), wanted), "{text}");
    }
    let mut view = with("only other things");
    assert!(says(&mut view, "One thing is on here: Fan."), "a lamp too");
    let fan = output(2, "fan", "Kitchen", Some(false));
    view.event(AutomationEvent::Thing(fan));
    assert!(says(&mut view, "Nothing is on here."), "a lamp is on");

    // A window that nobody sees can be open.
    let mut view = with("only the doors");
    let mut other = window(8, "Kitchen", None);
    other.id.name = "back door".into();
    view.event(AutomationEvent::Thing(other));
    view.event(AutomationEvent::Thing(window(3, "Kitchen", Some(false))));
    assert!(says(&mut view, "Nothing else is open here."));

    // The same is true for a room that somebody has selected.
    let mut view = rooms();
    let key = Key::Room("kitchen".into());
    let place = view.net.model.place(&key).unwrap();
    let id = view.net.model.places[place].id;
    act(&mut view, Step::Node(id));
    assert!(says(&mut view, "The lamp is off here."));
}

/// A group follows its members, and a kind what comes later.
#[test]
fn a_view_is_no_list_of_things() {
    let mut view = rooms();
    let thing = |owner, name: &str| {
        evolos_protocol::Member::Thing(ThingId {
            owner: [owner; 16],
            name: name.into(),
        })
    };
    let group = evolos_protocol::Group {
        name: "Evening".into(),
        members: vec![thing(4, "hall lamp"), thing(2, "fan")],
        tells: None,
        turned: Vec::new(),
    };
    let known = KnownGroup {
        number: 1,
        group,
        watched: Watched::Well,
    };
    for (data, last) in evolos_protocol::in_parts(&known) {
        view.event(AutomationEvent::Group { data, last });
    }
    see(&mut view, "only evening").unwrap();
    assert_eq!(there(&mut view), ["Fan", "Hall lamp"]);
    see(&mut view, "only the lamps").unwrap();
    let new = output(9, "desk lamp", "Office", Some(false));
    view.event(AutomationEvent::Thing(new));
    assert!(says(&mut view, "Desk lamp"));
}

#[test]
fn larger_is_larger() {
    let width = |text: &str| {
        let mut view = with(text);
        view.view(&mut Fonts::new(), SIZE);
        let is_room = |action: &Action| matches!(action, Action::Net(Step::Node(_)));
        let hit = view.hits.iter().find(|(_, action)| is_room(action));
        hit.expect("a room").0.width
    };
    let usual = width("only the lamps");
    assert!(width("only the lamps, larger") > usual);
    assert!(width("only the lamps, larger, larger") > width("only the lamps, larger"));
    assert!(width("only the lamps, smaller") < usual);
    let most = width("only the lamps, larger, larger, larger");
    assert_eq!(width("only the lamps, larger larger larger larger"), most);
}

#[test]
fn a_view_is_kept_and_opened_again() {
    let mut view = with("only the lamps");
    assert!(says(&mut view, "You see only: Lamps."));
    act(&mut view, Step::Keep);
    assert!(says(&mut view, "Saving the view..."));
    act(&mut view, Step::Keep);
    assert_eq!(save(&mut view, 4), (None, kept(&[RoomPart::Lamps], "")));
    assert!(view.take_effects().is_empty(), "once is enough");
    assert!(!says(&mut view, "Keep this view"));
    assert!(says(&mut view, "Remove this view"));

    act(&mut view, Step::Show(None));
    assert_eq!(there(&mut view).len(), 7);
    see(&mut view, "show lamps").unwrap();
    assert!(says(&mut view, "Remove this view"), "it is the kept one");

    // What is said about it changes it, and "only" begins another one.
    see(&mut view, "larger").unwrap();
    act(&mut view, Step::Keep);
    let (number, new) = save(&mut view, 9);
    assert_eq!((number, new.larger), (Some(4), 1));
    see(&mut view, "only the doors").unwrap();
    act(&mut view, Step::Keep);
    assert_eq!(save(&mut view, 5).0, None);
}

#[test]
fn a_view_gets_its_name_from_a_sentence() {
    let mut view = with("only the lamps, and save it as Hallway");
    let lamps = kept(&[RoomPart::Lamps], "Hallway");
    assert_eq!(save(&mut view, 4), (None, lamps.clone()));
    see(&mut view, "call it Entrance").unwrap();
    let named = RoomView {
        name: "Entrance".into(),
        ..lamps
    };
    assert_eq!(save(&mut view, 9), (Some(4), named));
    see(&mut view, "everything").unwrap();
    see(&mut view, "show entrance").unwrap();
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
    // The same name again is the same view.
    see(&mut view, "only the doors, save it as entrance").unwrap();
    let (number, new) = save(&mut view, 9);
    assert_eq!((number, new.only), (Some(4), vec![RoomPart::Doors]));
}

/// Whoever has selected a room wants to keep that room.
#[test]
fn a_selected_room_is_kept_as_well() {
    let mut view = with("only the lamps");
    let key = Key::Room("kitchen".into());
    let place = view.net.model.place(&key).unwrap();
    let id = view.net.model.places[place].id;
    act(&mut view, Step::Node(id));
    assert_eq!(there(&mut view), ["Sink lamp"]);
    act(&mut view, Step::Keep);
    let (_, new) = save(&mut view, 1);
    assert_eq!(new.only.len(), 2);
    assert_eq!(there(&mut view), ["Sink lamp"]);
}

/// Nobody is asked before it goes, because it is still there and can be kept again.
#[test]
fn a_removed_view_can_be_kept_again() {
    let mut view = with("only the lamps");
    act(&mut view, Step::Keep);
    save(&mut view, 4);
    act(&mut view, Step::Drop);
    let sent = view.take_effects().pop();
    let Some(AutomationRequest::RemoveView { id, number: 4 }) = sent else {
        panic!("{sent:?}");
    };
    view.event(AutomationEvent::ViewGone(4));
    view.event(AutomationEvent::Chosen { id });
    assert_eq!(see(&mut view, "remove this view"), Err(NoSight::NotKept));
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
    act(&mut view, Step::Keep);
    assert_eq!(save(&mut view, 5), (None, kept(&[RoomPart::Lamps], "")));
    see(&mut view, "everything").unwrap();
    see(&mut view, "remove the view lamps").unwrap();
    let sent = view.take_effects().pop();
    assert!(matches!(
        sent,
        Some(AutomationRequest::RemoveView { number: 5, .. })
    ));
    let unknown = NoSight::Unknown("sauna".into());
    assert_eq!(see(&mut view, "remove the sauna"), Err(unknown));
}

#[test]
fn what_cannot_be_kept_says_so() {
    let mut view = with("only the lamps");
    act(&mut view, Step::Keep);
    let Some(AutomationRequest::SaveView { id, .. }) = view.take_effects().pop() else {
        panic!("nothing was sent");
    };
    view.event(AutomationEvent::NotChosen { id });
    assert!(says(&mut view, "The view was not saved"));
    assert!(says(&mut view, "Keep this view"));
    see(&mut view, "larger").unwrap();
    assert!(!says(&mut view, "The view was not saved"));

    for number in 1..=MAX_ROOM_VIEWS as u32 {
        let view_of = kept(&[RoomPart::Doors], &format!("View {number}"));
        view.event(AutomationEvent::View {
            number,
            view: view_of,
        });
    }
    assert_eq!(see(&mut view, "save it as New"), Err(NoSight::Full));
    assert_eq!(see(&mut view, "save it as View 3"), Ok(()));
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    assert_eq!(see(&mut view, "only the lamps"), Ok(()), "to look is free");
    assert_eq!(see(&mut view, "save it"), Err(NoSight::NotNow));
    assert!(!says(&mut view, "Keep this view"));
}

#[test]
fn a_view_belongs_to_its_net() {
    let mut view = rooms();
    let other = Net {
        name: "Garage".into(),
        joins: evolos_protocol::Joins::Nothing,
        ..Net::default()
    };
    learn_net(&mut view, 2, &other);
    view.event(AutomationEvent::View {
        number: 1,
        view: kept(&[RoomPart::Lamps], "Hallway"),
    });
    act(&mut view, Step::Show(Some(1)));
    act(&mut view, Step::Net(2));
    assert!(!says(&mut view, "Hallway"));
    assert!(says(&mut view, "Nothing in this net can be switched"));
    see(&mut view, "show hallway").unwrap();
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
    view.event(AutomationEvent::NetGone(1));
    assert!(!says(&mut view, "Hallway"));
}

/// Something that a view names can be removed.
#[test]
fn what_is_gone_has_no_name() {
    let mut view = with("only the fan");
    let id = output(2, "fan", "Kitchen", None).id;
    view.event(AutomationEvent::Gone(id));
    assert!(says(&mut view, "Nothing of this is there now."));
    assert!(says(&mut view, "something that was removed"));
}

#[test]
fn escape_leads_back_to_everything_first() {
    let mut view = with("only the lamps");
    press(&mut view, keys::ESCAPE);
    assert_eq!(there(&mut view).len(), 7);
    press(&mut view, keys::ESCAPE);
    assert!(view.is_picture_shown());
    // "What is on" means all of it.
    act(&mut view, Step::Now);
    see(&mut view, "only the lamps").unwrap();
    act(&mut view, Step::Now);
    assert_eq!(there(&mut view).len(), 7);
}

#[test]
fn a_view_from_the_menu_leads_out_at_once() {
    let mut view = rooms();
    learn_net(
        &mut view,
        2,
        &Net {
            name: "Garage".into(),
            ..Net::default()
        },
    );
    for (number, parts, name) in [
        (1, [RoomPart::Lamps], "Hallway"),
        (2, [RoomPart::Doors], ""),
    ] {
        view.event(AutomationEvent::View {
            number,
            view: kept(&parts, name),
        });
    }
    let named = [(1, "Hallway".into()), (2, "Doors".into())];
    assert_eq!(view.room_views(), named);
    act(&mut view, Step::Net(2));
    view.act(Action::Close);
    view.open_room_view(1);
    assert_eq!(
        there(&mut view),
        ["Sink lamp", "Hall lamp"],
        "its net opens"
    );
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
    // What the person changed goes first.
    view.open_room_view(1);
    see(&mut view, "larger").unwrap();
    press(&mut view, keys::ESCAPE);
    assert_eq!(there(&mut view), ["Sink lamp", "Hall lamp"]);
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
    // Whoever wants to see everything is no longer in that view.
    view.open_room_view(1);
    act(&mut view, Step::Show(None));
    assert_ne!(press(&mut view, keys::ESCAPE), Some(Action::Close));
    view.act(Action::Close);
    view.open_room_view(1);
    view.event(AutomationEvent::ViewGone(1));
    press(&mut view, keys::ESCAPE);
    assert_eq!(there(&mut view).len(), 7);
    view.open_room_view(1);
    assert_eq!(view.room_views().len(), 1);
}
