//! Pictures of groups: how a person makes one, what it says, and how it is in the net.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use evolos_automation_view::{Action, Automation, GroupStep, Pick, net::Step};
use evolos_elements::font::Fonts;
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlProblem, DevicesState, Group, KnownGroup, Member,
    Sensor, Tells, Thing, ThingId, Use, Watched, in_parts, keys,
};

use super::{NOW, SMALL, TALL, USUAL, contact, fill, home, press, save, sensor, thing};

const NARROW: (i32, i32) = (400, 700);
const TINY: (i32, i32) = (320, 200);
const ROOMS: [&str; 6] = ["Kitchen", "Bath", "Living room", "Hall", "Cellar", "Office"];

fn board(room: &str) -> usize {
    1 + ROOMS
        .iter()
        .position(|one| *one == room)
        .unwrap_or(ROOMS.len())
}

fn window(room: &str, is_open: bool) -> Thing {
    let from = format!("Board {}", board(room));
    contact(thing("window", &from, room, Some(!is_open)))
}

fn lamp(room: &str, is_on: bool) -> Thing {
    let from = format!("Board {}", board(room));
    thing("ceiling light", &from, room, Some(is_on))
}

fn warmth(room: &str, thousandths: i32) -> Sensor {
    Sensor {
        room: Some(room.into()),
        what_for: Some(Use::Room),
        ..sensor(
            &format!("Board {}", board(room)),
            "temperature",
            "°C",
            thousandths,
        )
    }
}

/// A window and a lamp in each room, and three rooms that are measured.
fn house(open: &[&str], lit: &[&str]) -> Automation {
    let mut view = Automation::default();
    view.tick(NOW);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for room in ROOMS {
        view.event(AutomationEvent::Thing(window(room, open.contains(&room))));
        view.event(AutomationEvent::Thing(lamp(room, lit.contains(&room))));
    }
    for (room, value) in [("Kitchen", 21_200), ("Bath", 23_000), ("Cellar", 17_900)] {
        view.event(AutomationEvent::Sensor(warmth(room, value)));
    }
    view
}

fn tell(view: &mut Automation, number: u32, group: &Group, watched: Watched) {
    let known = KnownGroup {
        number,
        group: group.clone(),
        watched,
    };
    for (data, last) in in_parts(&known) {
        view.event(AutomationEvent::Group { data, last });
    }
}

fn group(name: &str, ids: impl IntoIterator<Item = ThingId>, tells: Option<Tells>) -> Group {
    let mut members: Vec<Member> = ids.into_iter().map(Member::Thing).collect();
    members.sort();
    Group {
        name: name.into(),
        members,
        tells,
        turned: Vec::new(),
    }
}

fn windows(tells: Option<Tells>) -> Group {
    group("Windows", ROOMS.map(|room| window(room, false).id), tells)
}

fn lights() -> Group {
    group("Lights", ROOMS.map(|room| lamp(room, false).id), None)
}

fn warm() -> Group {
    let rooms = ["Kitchen", "Bath", "Cellar"];
    group("Temperatures", rooms.map(|room| warmth(room, 0).id), None)
}

fn step(view: &mut Automation, step: GroupStep) {
    view.act(Action::Group(step));
}

fn pick(view: &mut Automation, id: &ThingId) {
    let number = (1..100).find(|number| view.thing_of(*number) == Some(id));
    let number = number.expect("a thing");
    step(view, GroupStep::Pick(Pick::Thing(number)));
}

fn save_sizes(view: &mut Automation, folder: &Path, name: &str) {
    save(view, folder, name, USUAL);
    save(view, folder, &format!("{name}-small"), SMALL);
    save(view, folder, &format!("{name}-narrow"), NARROW);
    save(view, folder, &format!("{name}-tiny"), TINY);
}

pub fn save_groups(folder: &Path) {
    save_choices(folder);
    save_states(folder);
    save_switching(folder);
    save_in_net(folder);
    save_doubt(folder);
    save_going_on(folder);
    save_two_switches(folder);
    measure();
}

fn save_choices(folder: &Path) {
    let mut view = house(&["Kitchen", "Bath"], &["Hall"]);
    save(&mut view, folder, "50-no-group", USUAL);
    step(&mut view, GroupStep::New);
    save_sizes(&mut view, folder, "51-new");
    for room in ["Kitchen", "Bath", "Hall"] {
        pick(&mut view, &window(room, false).id);
    }
    save_sizes(&mut view, folder, "52-selected");
    let mut fonts = Fonts::new();
    for letter in "wind".chars() {
        view.write(&mut fonts, letter);
    }
    save(&mut view, folder, "53-search", USUAL);
    step(&mut view, GroupStep::Save);
    save(&mut view, folder, "54-saving", USUAL);
    let id = view.take_effects().into_iter().find_map(|one| match one {
        AutomationRequest::SaveGroup { id, .. } => Some(id),
        _ => None,
    });
    let id = id.expect("a group on its way");
    view.event(AutomationEvent::NotChosen { id });
    save(&mut view, folder, "55-not-saved", USUAL);

    // In a whole home, with something that is gone, and with the keyboard.
    let mut view = home();
    let mut old = windows(Some(Tells::AfterAWhile));
    old.name = "Windows and the gate".into();
    old.members.truncate(1);
    old.members.push(Member::Device([9; 16]));
    let gate = contact(thing("gate", "Shed", "Garden", None));
    old.members.push(Member::Thing(gate.id));
    old.members.sort();
    tell(&mut view, 1, &old, Watched::Gone);
    save(&mut view, folder, "56-missing", TALL);
    step(&mut view, GroupStep::Change(1));
    press(&mut view, keys::TAB);
    save_sizes(&mut view, folder, "57-change");
    save(&mut view, folder, "57-change-tall", TALL);
    step(&mut view, GroupStep::AskToRemove(true));
    save_sizes(&mut view, folder, "58-remove");
}

fn save_states(folder: &Path) {
    let mut view = house(&["Kitchen", "Bath"], &["Hall", "Bath", "Office"]);
    tell(&mut view, 1, &windows(None), Watched::Well);
    save_sizes(&mut view, folder, "60-question");
    tell(&mut view, 2, &lights(), Watched::Well);
    tell(&mut view, 3, &warm(), Watched::Well);
    let told = windows(Some(Tells::AfterAWhile));
    tell(&mut view, 1, &told, Watched::Well);
    save_sizes(&mut view, folder, "61-open");
    save(&mut view, folder, "61-open-1024", (1024, 700));
    step(&mut view, GroupStep::Show(1));
    save(&mut view, folder, "62-shown", TALL);
    save(&mut view, folder, "62-shown-narrow", (400, 1700));

    let since = NOW - Duration::from_secs(25 * 60);
    tell(&mut view, 1, &told, Watched::Alert { since });
    step(&mut view, GroupStep::Show(1));
    save_sizes(&mut view, folder, "63-alert");
    let alert = view.alert().expect("an alert");
    println!("alert: {} | {}", alert.title, alert.text);

    for room in ["Hall", "Cellar"] {
        view.event(AutomationEvent::Thing(Thing {
            is_reached: false,
            ..window(room, false)
        }));
    }
    tell(&mut view, 1, &told, Watched::Silent { since });
    save(&mut view, folder, "64-silent", USUAL);
    save(&mut view, folder, "64-silent-narrow", (400, 1000));
    let never = windows(Some(Tells::Never));
    tell(&mut view, 1, &never, Watched::Well);
    save(&mut view, folder, "65-never", USUAL);
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    save(&mut view, folder, "66-passive", USUAL);
}

fn save_switching(folder: &Path) {
    let mut view = house(&[], &["Hall", "Bath", "Office"]);
    tell(&mut view, 2, &lights(), Watched::Well);
    save_sizes(&mut view, folder, "70-lamps");
    for room in ROOMS {
        view.event(AutomationEvent::Thing(lamp(room, true)));
    }
    save(&mut view, folder, "71-all-on", USUAL);
    let things = view.outputs_to_switch(2, false).into_iter();
    view.switch_group(2, false, things.map(|one| (one, false)).collect());
    save(&mut view, folder, "72-switching", TALL);
    loop {
        let effects = view.take_effects();
        if effects.is_empty() {
            break;
        }
        for effect in effects {
            if let AutomationRequest::Switch { id, .. } = effect {
                let problem = ControlProblem::Unreachable;
                view.event(AutomationEvent::Failed { id, problem });
            }
        }
    }
    save(&mut view, folder, "73-failed", TALL);
    save(&mut view, folder, "73-failed-narrow", (400, 1700));
}

fn save_in_net(folder: &Path) {
    let mut view = house(&["Kitchen", "Bath"], &["Hall"]);
    let since = NOW - Duration::from_secs(25 * 60);
    let told = windows(Some(Tells::AfterAWhile));
    tell(&mut view, 1, &told, Watched::Alert { since });
    view.act(Action::Net(Step::Open));
    save(&mut view, folder, "80-net-group", USUAL);
    save(&mut view, folder, "80-net-group-narrow", (400, 1400));
    let doors = group("Doors", [window("Hall", false).id], Some(Tells::AtOnce));
    tell(&mut view, 2, &doors, Watched::Well);
    view.act(Action::Net(Step::ToWhole));
    save(&mut view, folder, "81-net-whole", USUAL);
}

fn away(view: &mut Automation, thing: Thing) {
    view.event(AutomationEvent::Thing(Thing {
        is_reached: false,
        ..thing
    }));
}

/// What nobody knows, and what is missing.
fn save_doubt(folder: &Path) {
    let mut view = house(&["Kitchen", "Bath"], &["Hall"]);
    tell(&mut view, 1, &windows(None), Watched::Well);
    step(&mut view, GroupStep::Show(1));
    save(&mut view, folder, "90-question-shown", TALL);
    step(&mut view, GroupStep::Show(1));
    let since = NOW - Duration::from_secs(25 * 60);
    let told = windows(Some(Tells::AfterAWhile));
    tell(&mut view, 1, &told, Watched::Alert { since });
    away(&mut view, window("Kitchen", true));
    tell(&mut view, 2, &lights(), Watched::Well);
    save_sizes(&mut view, folder, "91-alert-away");
    let alert = view.alert().expect("an alert");
    println!("alert: {} | {}", alert.title, alert.text);
    away(&mut view, window("Bath", true));
    let alert = view.alert().expect("an alert");
    println!("alert: {} | {}", alert.title, alert.text);

    let mut view = house(&[], &[]);
    let mut lamps = lights();
    lamps.members.push(Member::Device([9; 16]));
    lamps.members.sort();
    tell(&mut view, 2, &lamps, Watched::Well);
    save(&mut view, folder, "92-one-missing", USUAL);
}

/// The person was somewhere else.
fn save_going_on(folder: &Path) {
    let mut view = house(&["Kitchen", "Bath"], &["Hall"]);
    tell(&mut view, 2, &lights(), Watched::Well);
    step(&mut view, GroupStep::New);
    for room in ["Kitchen", "Bath", "Hall"] {
        pick(&mut view, &window(room, false).id);
    }
    view.show_alerts();
    save_sizes(&mut view, folder, "93-go-on");
    step(&mut view, GroupStep::GoOn);
    save(&mut view, folder, "94-gone-on", USUAL);
    step(&mut view, GroupStep::Cancel);

    // Automation starts again, and the group does not come back.
    step(&mut view, GroupStep::Change(2));
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    for room in ROOMS {
        view.event(AutomationEvent::Thing(lamp(room, false)));
    }
    view.tick(NOW + Duration::from_secs(61));
    save(&mut view, folder, "95-not-there", USUAL);
}

/// Two groups at the same time, and one that is stopped.
fn save_two_switches(folder: &Path) {
    let mut view = house(&[], &["Hall", "Bath", "Office"]);
    let below = |rooms: [&str; 3], name: &str| {
        let ids = rooms.map(|room| lamp(room, false).id);
        group(name, ids, None)
    };
    let groups = [
        below(["Kitchen", "Bath", "Living room"], "Lights above"),
        below(["Hall", "Cellar", "Office"], "Lights below"),
    ];
    for (number, group) in (1..).zip(&groups) {
        tell(&mut view, number, group, Watched::Well);
        let things = view.outputs_to_switch(number, true).into_iter();
        // Each of them needs a yes.
        view.switch_group(number, true, things.map(|one| (one, true)).collect());
    }
    save(&mut view, folder, "96-two-switches", USUAL);
    view.stop_group(2);
    save_sizes(&mut view, folder, "97-stopped");
}

/// As much as there can be.
fn measure() {
    let mut view = home();
    fill(&mut view, 8000);
    let ids = (1..=300).filter_map(|number| view.thing_of(number).cloned());
    let ids: Vec<ThingId> = ids.collect();
    for (number, ids) in (0..).zip(ids.chunks(6)) {
        let name = format!("Group {number}");
        let group = group(&name, ids.iter().cloned(), Some(Tells::AtOnce));
        tell(&mut view, number, &group, Watched::Well);
    }
    let mut fonts = Fonts::new();
    let mut time = |view: &mut Automation, what: &str| {
        let start = Instant::now();
        view.view(&mut fonts, USUAL);
        let first = start.elapsed();
        let start = Instant::now();
        for _ in 0..20 {
            view.view(&mut fonts, USUAL);
        }
        let each = start.elapsed() / 20;
        println!("8000 things, 50 groups, {what}: {first:?} at first, {each:?} for each picture");
    };
    time(&mut view, "list");
    step(&mut view, GroupStep::New);
    time(&mut view, "choice");
    step(&mut view, GroupStep::Cancel);
    view.act(Action::Net(Step::Open));
    time(&mut view, "net");
}
