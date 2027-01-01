//! Pictures of how it is now: the sentence and the rooms.

use std::path::Path;

use evolos_automation_view::{Action, net::Step};
use evolos_protocol::{AutomationEvent, Sensor, Thing, Use};

use super::{
    SMALL, USUAL, contact,
    net::{Home, board, furnished, save_all},
    save, sensor, thing,
};

/// Four rooms, as in the draft that the maintainer has chosen.
fn four_rooms() -> Home {
    let mut home = Home::new();
    for (room, name, on) in [
        ("Kitchen", "Sink lamp", true),
        ("Kitchen", "Fan", false),
        ("Living room", "Ceiling lamp", false),
        ("Living room", "Reading lamp", true),
        ("Living room", "Blinds", false),
        ("Hall", "Hall lamp", false),
        ("Bath", "Heater", false),
    ] {
        home.thing(thing(name, &board(room), room, Some(on)));
    }
    for (room, name, is_open) in [
        ("Kitchen", "Window", false),
        ("Living room", "Terrace door", true),
        ("Hall", "Front door", false),
    ] {
        home.thing(contact(thing(name, &board(room), room, Some(!is_open))));
    }
    for (room, value) in [
        ("Kitchen", 21_000),
        ("Living room", 22_000),
        ("Hall", 19_000),
        ("Bath", 23_000),
    ] {
        home.view.event(AutomationEvent::Sensor(Sensor {
            room: Some(room.into()),
            what_for: Some(Use::Room),
            ..sensor(&board(room), "temperature", "°C", value)
        }));
    }
    home
}

pub fn save_now(folder: &Path) {
    let mut home = four_rooms();
    home.act(Step::Now);
    save_all(&mut home, folder, "now-01-four");
    save(&mut home.view, folder, "now-01-four-phone", (400, 760));
    let lamp = (1..20).find(|&number| {
        let one = home.view.thing_of(number);
        one.is_some_and(|one| one.name == "Sink lamp")
    });
    home.view
        .act(Action::Switch(lamp.expect("the lamp"), false));
    home.thing(Thing {
        is_reached: false,
        ..thing("Heater", &board("Bath"), "Bath", Some(false))
    });
    save(&mut home.view, folder, "now-02-switching", USUAL);
    let mut home = furnished();
    home.act(Step::Now);
    save_all(&mut home, folder, "now-03-eight");
    save(&mut home.view, folder, "now-03-eight-800", (800, 600));
    for number in 0..40 {
        let name = format!("Spot {number}");
        home.thing(thing(
            &name,
            &board("Office"),
            "Office",
            Some(number % 3 == 0),
        ));
    }
    save(&mut home.view, folder, "now-04-many", USUAL);
    let mut one = Home::new();
    for number in 0..26 {
        let name = format!("Spot {number}");
        one.thing(thing(
            &name,
            &board("Office"),
            "Office",
            Some(number % 3 == 0),
        ));
    }
    one.act(Step::Now);
    save(&mut one.view, folder, "now-05-one-room", USUAL);
    save(&mut one.view, folder, "now-05-one-room-small", SMALL);
}
