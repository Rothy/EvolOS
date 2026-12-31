//! Writes pictures of the view, to check its look without starting EvolOS:
//! `cargo run -p evolos-automation-view --example preview --target <your PC> -- <folder>`

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use evolos_actions::Layout;
use evolos_automation_view::{
    Action, Automation, Paired, Return, Runs,
    net::{Addition, Away, Days, Does, Link, Net, Node, Pause, Start, State, Step, What},
};
use evolos_elements::{
    font::Fonts,
    paint::{Picture, Rect},
};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, Contact, ControlProblem, DevicesState, Harm, Key, Limit,
    Proof, Sensor, Side, Thing, ThingId, ThingKind, Use, Watched, keys,
};

#[path = "../src/net/example.rs"]
mod example;
#[path = "preview/groups.rs"]
mod groups;

const NOW: Duration = Duration::from_secs(4000);
const USUAL: (i32, i32) = (1366, 768);
/// Shows all of it at once.
const TALL: (i32, i32) = (1366, 1400);
const SMALL: (i32, i32) = (640, 480);

fn thing(name: &str, from: &str, room: &str, reported: Option<bool>) -> Thing {
    let mut owner = [0; 16];
    for (at, byte) in from.bytes().enumerate() {
        owner[at % 16] ^= byte;
    }
    Thing {
        measured: None,
        id: ThingId {
            owner,
            name: name.into(),
        },
        kind: ThingKind::Output,
        about: String::new(),
        harm: Harm::Harmless,
        from: from.into(),
        room: (!room.is_empty()).then(|| room.into()),
        desired: None,
        reported,
        changed_elsewhere: None,
        is_reached: true,
        may_switch: true,
    }
}

fn contact(thing: Thing) -> Thing {
    Thing {
        kind: ThingKind::Contact,
        may_switch: false,
        ..thing
    }
}

fn about(about: &str, thing: Thing) -> Thing {
    Thing {
        about: about.into(),
        ..thing
    }
}

/// Each state that a thing can have.
fn home() -> Automation {
    let mut view = Automation::default();
    view.tick(NOW);
    view.connected();
    view.set_paired(Paired::Accepted);
    view.event(AutomationEvent::Devices(DevicesState::Active));
    let (on, off) = (Some(true), Some(false));
    let window = contact(thing("window", "Kitchen board", "Kitchen", off));
    let all = [
        about(
            "above the sink",
            thing("lamp", "Kitchen board", "Kitchen", on),
        ),
        about(
            "extractor hood",
            thing("fan", "Kitchen board", "Kitchen", off),
        ),
        about("left of the door", window),
        Thing {
            changed_elsewhere: Some(NOW - Duration::from_secs(300)),
            ..thing("garden light", "Shed", "Garden", on)
        },
        Thing {
            desired: on,
            ..about("for the pond", thing("pump", "Shed", "Garden", off))
        },
        thing("valve", "Greenhouse", "Garden", None),
        Thing {
            measured: Some(NOW - Duration::from_secs(190)),
            ..thing("sprinkler", "Office lamp north side 1", "Garden", off)
        },
        Thing {
            measured: Some(NOW - Duration::from_secs(190)),
            changed_elsewhere: Some(NOW - Duration::from_secs(900)),
            ..thing("sprinkler", "Office lamp north side 2", "Garden", on)
        },
        contact(thing("gate", "Shed", "Garden", on)),
        about(
            "under the bench",
            thing("heater", "Workshop", "Workshop", off),
        ),
        Thing {
            is_reached: false,
            ..contact(thing("water level", "Cellar", "Cellar", None))
        },
        Thing {
            is_reached: false,
            ..about(
                "beside the boiler",
                thing("drain", "Cellar", "Cellar", None),
            )
        },
        Thing {
            may_switch: false,
            ..thing("bell", "Hall", "", on)
        },
    ];
    for one in all {
        view.event(AutomationEvent::Thing(one));
    }
    view
}

/// Many things in many rooms.
fn fill(view: &mut Automation, count: usize) {
    const ROOMS: [&str; 6] = ["Office", "Hall", "Lab", "Roof", "Storage", "Meeting room"];
    const WHAT: [&str; 4] = ["ceiling light", "window", "blind", "socket"];
    for at in 0..count {
        let what = WHAT[at % WHAT.len()];
        let room = format!("{} {}", ROOMS[at / 8 % ROOMS.len()], at / 48 + 1);
        let from = format!("Board {}", at / 8 + 1);
        let reported = (at % 5 != 3).then_some(at % 3 == 0);
        let one = thing(
            &format!("{what} {}", at % 8 / 4 + 1),
            &from,
            &room,
            reported,
        );
        let one = if what == "window" { contact(one) } else { one };
        view.event(AutomationEvent::Thing(one));
    }
}

fn save(view: &mut Automation, folder: &Path, name: &str, (width, height): (i32, i32)) {
    let mut fonts = Fonts::new();
    view.view(&mut fonts, (width, height));
    let items = view.view(&mut fonts, (width, height));
    let mut picture = Picture::new(width, height);
    picture.paint(&items, Rect::new(0, 0, width, height), &mut fonts);
    let mut data = format!("P6 {width} {height} 255\n").into_bytes();
    for pixel in picture.pixels {
        data.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }
    std::fs::write(folder.join(format!("{name}.ppm")), data).expect("the picture");
}

/// Presses the switch of the thing that the search finds.
fn switch(view: &mut Automation, on: bool) -> u32 {
    // The numbers count from one.
    for number in 1..14 {
        view.act(Action::Switch(number, on));
        if let [AutomationRequest::Switch { id, .. }] = view.take_effects()[..] {
            return id;
        }
    }
    panic!("nothing can be switched");
}

/// What is said without the right to see the state, after a wish that did not work,
/// and after a no.
fn save_answers(folder: &Path) {
    let mut view = home();
    for name in ["blind", "blind too", "declined"] {
        view.event(AutomationEvent::Thing(thing(name, "Attic", "Attic", None)));
    }
    let mut fonts = Fonts::new();
    let mut wish = |name: &str| {
        // The last ones on the list have the highest numbers.
        let number = match name {
            "blind" => 14,
            "blind too" => 15,
            _ => 16,
        };
        view.act(Action::Switch(number, true));
        match view.take_effects().pop() {
            Some(AutomationRequest::Switch { id, thing, .. }) if thing.name == name => (id, thing),
            other => panic!("{other:?}"),
        }
    };
    let (first, second) = (wish("blind").0, wish("blind too").0);
    let (_, declined) = wish("declined");
    view.event(AutomationEvent::Switched {
        id: first,
        on: true,
    });
    view.event(AutomationEvent::Switched {
        id: second,
        on: false,
    });
    view.may_ask(&declined, true);
    view.end_question(&declined, false);
    // The keyboard is at a switch whose device is away now.
    view.view(&mut fonts, USUAL);
    for _ in 0..14 {
        view.move_focus(true);
        view.view(&mut fonts, USUAL);
    }
    view.event(AutomationEvent::Thing(Thing {
        is_reached: false,
        ..about(
            "extractor hood",
            thing("fan", "Kitchen board", "Kitchen", None),
        )
    }));
    save(&mut view, folder, "5-answers", TALL);
    save(&mut view, folder, "5-answers-narrow", (400, 1700));
    view.tick(NOW + Duration::from_secs(90));
    save(&mut view, folder, "5-answers-later", TALL);
}

fn save_empty(folder: &Path) {
    let mut view = Automation::default();
    save(&mut view, folder, "10-starting", USUAL);
    view.connected();
    save(&mut view, folder, "11-waiting", USUAL);
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for (name, paired) in [
        ("12-no-devices", Paired::Nothing),
        ("13-nothing-accepted", Paired::NothingAccepted),
        ("13-nothing-connected", Paired::NothingConnected),
        ("14-nothing-to-switch", Paired::Accepted),
    ] {
        view.set_paired(paired);
        save(&mut view, folder, name, USUAL);
        save(&mut view, folder, &format!("{name}-tiny"), (320, 200));
    }
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    save(&mut view, folder, "15-passive-empty", USUAL);
}

/// On an EvolOS that cannot use the devices.
fn passive() -> Automation {
    let mut view = Automation::default();
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    for (name, room) in [("lamp", "Kitchen"), ("fan", "Kitchen"), ("pump", "Garden")] {
        view.event(AutomationEvent::Thing(Thing {
            is_reached: false,
            may_switch: false,
            ..thing(name, "Board", room, None)
        }));
    }
    view
}

/// Automation runs on another EvolOS than the one with the devices.
fn save_apart(folder: &Path) {
    let mut empty = Automation::default();
    empty.connected();
    empty.event(AutomationEvent::Devices(DevicesState::Passive));
    for (name, back) in [
        ("now", Return::Now),
        ("not-yet", Return::NotYet),
        ("on-active", Return::OnActive),
    ] {
        let on = "Kitchen PC".to_string();
        let runs = Runs::Elsewhere { on, back };
        let mut view = passive();
        for view in [&mut view, &mut empty] {
            view.set_runs(runs.clone());
        }
        save(&mut view, folder, &format!("16-elsewhere-{name}"), USUAL);
        save(
            &mut view,
            folder,
            &format!("16-elsewhere-{name}-narrow"),
            (400, 700),
        );
        save(
            &mut empty,
            folder,
            &format!("17-elsewhere-empty-{name}"),
            USUAL,
        );
        save(
            &mut empty,
            folder,
            &format!("17-elsewhere-empty-{name}-tiny"),
            (320, 200),
        );
    }
    let with = |contact| Runs::With {
        manager: "The EvolOS that started the unit".into(),
        contact,
    };
    let mut view = home();
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    empty.event(AutomationEvent::Devices(DevicesState::Missing));
    for (name, contact) in [
        ("not-reached", Contact::None),
        ("not-served", Contact::Connected),
        ("not-known", Contact::Refused),
    ] {
        view.set_runs(with(contact));
        save(&mut view, folder, &format!("18-{name}"), USUAL);
        save(&mut view, folder, &format!("18-{name}-narrow"), (400, 700));
        empty.set_runs(with(contact));
        save(&mut empty, folder, &format!("19-{name}-empty"), USUAL);
    }
    empty.event(AutomationEvent::Devices(DevicesState::Active));
    save(&mut empty, folder, "20-pair-there", USUAL);
}

fn sensor(from: &str, what: &str, unit: &str, thousandths: i32) -> Sensor {
    Sensor {
        id: thing(what, from, "", None).id,
        what: what.into(),
        unit: unit.into(),
        thousandths: Some(thousandths),
        from: from.into(),
        room: None,
        is_asked: what == "temperature",
        what_for: None,
        limit: None,
        watched: Watched::Well,
        proof: None,
        is_quiet: false,
    }
}

/// From plugging a sensor in to an alert.
fn save_sensors(folder: &Path) {
    let others = [
        sensor("Small screen", "humidity", "%", 48_249),
        sensor("Small screen", "light", "lx", 312_000),
        sensor("Small screen", "pressure", "hPa", 1_013_200),
    ];
    let new = sensor("Small screen", "temperature", "°C", 21_400);
    let freezer = |value, watched, proof| Sensor {
        thousandths: Some(value),
        what_for: Some(Use::Freezer),
        limit: Some(Limit {
            side: Side::Above,
            at: -12_000,
            well: -14_000,
            lasts: 1200,
        }),
        watched,
        proof,
        ..new.clone()
    };
    let since = NOW - Duration::from_secs(1500);
    let states = [
        ("30-new", new.clone()),
        (
            "31-hold",
            freezer(
                21_400,
                Watched::Settling { since: NOW },
                Some(Proof::Waiting),
            ),
        ),
        (
            "32-proven",
            freezer(23_100, Watched::Settling { since: NOW }, Some(Proof::Works)),
        ),
        ("33-well", freezer(-18_000, Watched::Well, None)),
        ("34-alert", freezer(-9_300, Watched::Alert { since }, None)),
        (
            "35-silent",
            freezer(-18_000, Watched::Silent { since }, None),
        ),
    ];
    for (name, main) in states {
        let mut view = Automation::default();
        view.tick(NOW);
        view.connected();
        view.event(AutomationEvent::Devices(DevicesState::Active));
        for one in others.iter().cloned().chain([main.clone()]) {
            view.event(AutomationEvent::Sensor(one));
        }
        save(&mut view, folder, name, USUAL);
        save(&mut view, folder, &format!("{name}-narrow"), (400, 700));
        let mut view = home();
        view.event(AutomationEvent::Sensor(main));
        save(&mut view, folder, &format!("{name}-home"), USUAL);
    }
}

fn press(view: &mut Automation, usage: u8) {
    let key = Key {
        usage,
        ..Key::default()
    };
    let mut fonts = Fonts::new();
    view.view(&mut fonts, USUAL);
    if let Some(action) = view.key(&mut fonts, key, Layout::Us) {
        view.act(action);
    }
    view.view(&mut fonts, USUAL);
}

/// Invented automations, because only those of sensors exist so far.
fn save_net(folder: &Path) {
    let started = || {
        let mut view = Automation::default();
        view.tick(example::NOW);
        view.set_clock(Some(example::WALL));
        view
    };
    let (garden, pump) = example::garden();
    let mut view = started();
    view.show_net(garden.clone());
    save(&mut view, folder, "40-net-garden", USUAL);
    view.act(Action::Net(Step::Select(pump)));
    save(&mut view, folder, "41-net-pump", USUAL);
    save(&mut view, folder, "41-net-pump-1024", (1024, 700));
    save(&mut view, folder, "41-net-pump-wide", (1920, 1080));
    save(&mut view, folder, "41-net-pump-small", SMALL);
    save(&mut view, folder, "41-net-pump-narrow", (400, 1700));
    for _ in 0..3 {
        press(&mut view, keys::DOWN);
    }
    press(&mut view, keys::RIGHT);
    press(&mut view, keys::ENTER);
    save(&mut view, folder, "42-net-explained", USUAL);
    let mut away = garden;
    away.away.push(Away {
        system: None,
        since: Some(example::SINCE),
    });
    view.show_net(away);
    view.act(Action::Net(Step::Select(pump)));
    save(&mut view, folder, "43-net-away", USUAL);

    for count in [50, 300, 1000] {
        let mut view = started();
        let net = example::many(count);
        let begin = Instant::now();
        view.show_net(net);
        println!("net of {count} things: {:?} to arrange it", begin.elapsed());
        save(
            &mut view,
            folder,
            &format!("44-net-{count}-narrow"),
            (400, 1000),
        );
        let mut fonts = Fonts::new();
        let mut picture = Picture::new(USUAL.0, USUAL.1);
        for name in ["far", "open", "close"] {
            // The first time, the letters are drawn too.
            let items = view.view(&mut fonts, USUAL);
            picture.paint(&items, Rect::new(0, 0, USUAL.0, USUAL.1), &mut fonts);
            let begin = Instant::now();
            let items = view.view(&mut fonts, USUAL);
            let arranged = begin.elapsed();
            picture.paint(&items, Rect::new(0, 0, USUAL.0, USUAL.1), &mut fonts);
            let all = begin.elapsed();
            println!("net of {count} things, {name}: {arranged:?}, {all:?} with the pixels");
            save(&mut view, folder, &format!("45-net-{count}-{name}"), USUAL);
            match name {
                "far" => view.act(Action::Net(Step::Room(1))),
                _ => (0..3).for_each(|_| view.act(Action::Net(Step::Closer))),
            }
        }
    }
    let mut view = started();
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    save_net_of_sensors(folder, &mut view);
}

/// What exists today.
fn save_net_of_sensors(folder: &Path, view: &mut Automation) {
    let since = example::SINCE;
    let all = [
        ("Small screen", "Kitchen", -18_000, Watched::Well),
        ("Blue board", "Cellar", -9_300, Watched::Alert { since }),
        ("Old board", "Cellar", -17_500, Watched::Silent { since }),
    ];
    for (number, (from, room, value, watched)) in all.into_iter().enumerate() {
        view.event(AutomationEvent::Sensor(Sensor {
            room: Some(room.into()),
            what_for: Some(Use::Freezer),
            limit: Some(Limit {
                side: Side::Above,
                at: -12_000,
                well: -14_000,
                lasts: 1200,
            }),
            watched,
            ..sensor(from, "temperature", "°C", value)
        }));
        save(view, folder, &format!("46-net-button-{number}"), USUAL);
        view.act(Action::Net(Step::Open));
        save(view, folder, &format!("47-net-sensors-{number}"), USUAL);
        save(
            view,
            folder,
            &format!("47-net-sensors-{number}-narrow"),
            (400, 900),
        );
        view.act(Action::Net(Step::ToList));
    }
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    save_empty(&folder);
    save_sensors(&folder);
    save_net(&folder);
    groups::save_groups(&folder);
    let mut view = home();
    save(&mut view, &folder, "1-home", TALL);
    save(&mut view, &folder, "1-home-usual", USUAL);
    save(&mut view, &folder, "1-home-wide", (1920, 1080));
    save(&mut view, &folder, "1-home-800", (800, 1300));
    save(&mut view, &folder, "1-home-1024", (1024, 1300));
    save(&mut view, &folder, "1-home-small", SMALL);
    save(&mut view, &folder, "1-home-narrow", (400, 1700));

    let id = switch(&mut view, false);
    save(&mut view, &folder, "2-switching", TALL);
    view.event(AutomationEvent::Waiting { id });
    save(&mut view, &folder, "3-waits", TALL);
    let problem = ControlProblem::Unreachable;
    view.event(AutomationEvent::Failed { id, problem });
    save(&mut view, &folder, "4-problem", TALL);
    save(&mut view, &folder, "4-problem-narrow", (400, 1400));

    save_answers(&folder);
    let mut view = home();
    switch(&mut view, false);
    view.connected();
    save(&mut view, &folder, "5-lost", USUAL);
    let mut view = home();
    view.event(AutomationEvent::Devices(DevicesState::Missing));
    save(&mut view, &folder, "6-missing", USUAL);
    let mut view = passive();
    save(&mut view, &folder, "7-passive", USUAL);
    save_apart(&folder);

    let mut view = home();
    fill(&mut view, 400);
    save(&mut view, &folder, "8-many", USUAL);
    let mut fonts = Fonts::new();
    for letter in "office light".chars() {
        view.write(&mut fonts, letter);
    }
    save(&mut view, &folder, "8-search", USUAL);
    for letter in "xyz".chars() {
        view.write(&mut fonts, letter);
    }
    save(&mut view, &folder, "8-nothing-fits", USUAL);

    let mut view = home();
    fill(&mut view, 8000);
    let start = Instant::now();
    view.view(&mut fonts, USUAL);
    println!("8000 things: {:?} to sort them", start.elapsed());
    let start = Instant::now();
    for _ in 0..20 {
        view.view(&mut fonts, USUAL);
    }
    println!("8000 things: {:?} for each picture", start.elapsed() / 20);
}
