//! Pictures of the net: an invented home, what a person selects in it, and how they make an
//! automation.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use evolos_automation_view::{
    Action, Automation,
    net::{Dial, DraftStep, EditStep, Kind, Part, Step},
};
use evolos_elements::{
    font::Fonts,
    paint::{Picture, Rect},
};
use evolos_protocol::{
    AutomationEvent, ControlProblem, DevicesState, EVERY_DAY, Group, Harm, Joins, KnownGroup,
    KnownPlan, LastRun, Limit, Member, Net, NetDevice, Plan, PlanDoes, PlanStart, PlanState,
    Sensor, Side, Tag, Target, Tells, Thing, ThingId, Use, WORKDAYS, Watched, in_parts,
};

use super::{SMALL, USUAL, about, contact, save, sensor, thing};

const NOW: Duration = Duration::from_secs(400_000);
/// Tuesday, 15:20.
const WALL: u64 = 1_800_000_000 / 86_400 * 86_400_000 + (15 * 60 + 20) * 60_000;
const WIDE: (i32, i32) = (1920, 1080);

const ROOMS: [&str; 8] = [
    "Kitchen",
    "Living room",
    "Hall",
    "Bath",
    "Bedroom",
    "Office",
    "Garden",
    "Cellar",
];

pub fn board(room: &str) -> String {
    format!("{room} board")
}

fn id(name: &str, room: &str) -> ThingId {
    thing(name, &board(room), room, None).id
}

fn output(id: ThingId) -> Target {
    Target::Output(id)
}

pub struct Home {
    pub view: Automation,
    plans: u32,
}

impl Home {
    pub fn new() -> Home {
        let mut view = Automation::default();
        view.tick(NOW);
        view.set_clock(Some(WALL));
        view.connected();
        view.event(AutomationEvent::Devices(DevicesState::Active));
        let mut home = Home { view, plans: 0 };
        home.net(1, &Net::default());
        home
    }

    fn net(&mut self, number: u32, net: &Net) {
        for (data, last) in in_parts(&(number, net)) {
            self.view.event(AutomationEvent::Net { data, last });
        }
    }

    pub fn thing(&mut self, thing: Thing) {
        self.view.event(AutomationEvent::Thing(thing));
    }

    fn plan(&mut self, start: PlanStart, target: Target, does: PlanDoes) -> u32 {
        self.plan_that_is(start, target, does, PlanState::Ready, Some(Ok(())))
    }

    fn plan_that_is(
        &mut self,
        start: PlanStart,
        target: Target,
        does: PlanDoes,
        state: PlanState,
        result: Option<Result<(), ControlProblem>>,
    ) -> u32 {
        self.plans += 1;
        let plan = Plan {
            net: 1,
            start,
            between: None,
            target,
            does,
            runs: state != PlanState::Stopped,
        };
        let at = NOW - Duration::from_secs(3600 * 5);
        self.view.event(AutomationEvent::Plan(KnownPlan {
            number: self.plans,
            plan,
            state,
            last: result.map(|result| LastRun {
                at,
                result: Some(result),
            }),
        }));
        self.plans
    }

    pub fn act(&mut self, step: Step) {
        self.view.act(Action::Net(step));
    }

    /// Whatever stands there with this name, as a person finds it with the pointer.
    pub fn click(&mut self, place: (i32, i32), size: (i32, i32)) {
        let mut fonts = Fonts::new();
        self.view.view(&mut fonts, size);
        self.view.point(&mut fonts, place, false);
        self.view.point(&mut fonts, place, true);
        if let Some(action) = self.view.point(&mut fonts, place, false) {
            self.view.act(action);
        }
        self.view.point(&mut fonts, (0, size.1 - 1), false);
        self.view.view(&mut fonts, size);
    }
}

fn daily(minute: u16) -> PlanStart {
    PlanStart::At {
        minute,
        days: EVERY_DAY,
    }
}

fn goes(id: ThingId, on: bool) -> PlanStart {
    PlanStart::Contact { thing: id, on }
}

fn device(room: &str) -> NetDevice {
    let read = |text: &str| Tag::read(text).expect("a tag");
    NetDevice {
        owner: id("", room).owner,
        name: board(room),
        tags: vec![
            read(&format!("Room: {room}")),
            read(match room {
                "Garden" => "Outside",
                "Bath" | "Bedroom" | "Office" => "Floor: Upstairs",
                _ => "Floor: Ground floor",
            }),
        ],
    }
}

pub fn furnished() -> Home {
    let mut home = Home::new();
    for room in ROOMS {
        home.view.event(AutomationEvent::NetDevice(device(room)));
    }
    let lamps = [
        ("Kitchen", "Ceiling light", true),
        ("Kitchen", "Light above the sink", false),
        ("Kitchen", "Light at the table", false),
        ("Living room", "Floor lamp", true),
        ("Living room", "Reading lamp", true),
        ("Hall", "Hall light", false),
        ("Hall", "Light on the stairs", false),
        ("Bath", "Mirror light", false),
        ("Bedroom", "Bedside lamp", false),
        ("Office", "Desk lamp", true),
        ("Garden", "Garden lights", true),
        ("Garden", "Light at the gate", false),
        ("Cellar", "Cellar light", false),
    ];
    for (room, name, on) in lamps {
        home.thing(thing(name, &board(room), room, Some(on)));
    }
    for (room, name, on) in [
        ("Kitchen", "Coffee machine", false),
        ("Bath", "Bath heating", true),
        ("Office", "Office heating", false),
        ("Living room", "Living room blinds", false),
        ("Bedroom", "Bedroom blinds", false),
        ("Garden", "Pump", false),
    ] {
        home.thing(thing(name, &board(room), room, Some(on)));
    }
    home.thing(Thing {
        harm: Harm::Possible,
        ..about(
            "for the sauna",
            thing("Heater", &board("Bath"), "Bath", Some(false)),
        )
    });
    home.thing(Thing {
        may_switch: false,
        ..thing("Door opener", &board("Hall"), "Hall", Some(false))
    });
    for (room, name) in [
        ("Kitchen", "At the stove"),
        ("Kitchen", "Above the sink"),
        ("Living room", "Beside the sofa"),
        ("Hall", "At the entrance"),
        ("Hall", "Bottom of the stairs"),
        ("Bath", "At the bath mirror"),
        ("Bedroom", "Bed, left side"),
        ("Bedroom", "Bed, right side"),
        ("Office", "At the desk"),
        ("Garden", "At the gate"),
        ("Cellar", "Cellar stairs"),
    ] {
        home.thing(contact(thing(name, &board(room), room, Some(false))));
    }
    home.thing(contact(thing(
        "Kitchen window",
        &board("Kitchen"),
        "Kitchen",
        Some(false),
    )));
    home.thing(contact(thing(
        "Terrace door",
        &board("Living room"),
        "Living room",
        Some(true),
    )));
    for (room, value) in [
        ("Kitchen", 21_000),
        ("Living room", 22_300),
        ("Bath", 23_000),
        ("Office", 19_400),
        ("Garden", 4_000),
    ] {
        home.view.event(AutomationEvent::Sensor(Sensor {
            room: Some(room.into()),
            what_for: Some(Use::Room),
            ..sensor(&board(room), "temperature", "°C", value)
        }));
    }
    for (room, lamp, button) in [
        ("Kitchen", "Ceiling light", "At the stove"),
        ("Kitchen", "Light above the sink", "Above the sink"),
        ("Living room", "Floor lamp", "Beside the sofa"),
        ("Hall", "Hall light", "At the entrance"),
        ("Hall", "Light on the stairs", "Bottom of the stairs"),
        ("Bath", "Mirror light", "At the bath mirror"),
        ("Bedroom", "Bedside lamp", "Bed, left side"),
        ("Bedroom", "Bedside lamp", "Bed, right side"),
        ("Office", "Desk lamp", "At the desk"),
        ("Garden", "Light at the gate", "At the gate"),
        ("Cellar", "Cellar light", "Cellar stairs"),
    ] {
        let start = goes(id(button, room), true);
        home.plan(start, output(id(lamp, room)), PlanDoes::Turns);
    }
    let coffee = PlanStart::At {
        minute: 6 * 60 + 30,
        days: WORKDAYS,
    };
    home.plan(
        coffee,
        output(id("Coffee machine", "Kitchen")),
        PlanDoes::TurnsOn,
    );
    home.plan(
        daily(7 * 60),
        output(id("Bath heating", "Bath")),
        PlanDoes::TurnsOn,
    );
    home.plan(
        daily(7 * 60),
        output(id("Bedroom blinds", "Bedroom")),
        PlanDoes::TurnsOn,
    );
    home.plan(
        daily(11 * 60 + 37),
        output(id("Pump", "Garden")),
        PlanDoes::OnFor(600),
    );
    home.plan(
        daily(18 * 60),
        output(id("Garden lights", "Garden")),
        PlanDoes::TurnsOn,
    );
    home.plan(
        daily(22 * 60),
        output(id("Garden lights", "Garden")),
        PlanDoes::TurnsOff,
    );
    home.plan_that_is(
        daily(18 * 60),
        output(id("Living room blinds", "Living room")),
        PlanDoes::TurnsOff,
        PlanState::Stopped,
        None,
    );
    let cold = PlanStart::Value {
        sensor: id("temperature", "Office"),
        side: Side::Below,
        at: 20_000,
    };
    home.plan(
        cold,
        output(id("Office heating", "Office")),
        PlanDoes::While,
    );
    let door = goes(id("Terrace door", "Living room"), false);
    home.plan_that_is(
        door,
        output(id("Light at the gate", "Garden")),
        PlanDoes::OnFor(180),
        PlanState::TargetAway,
        Some(Err(ControlProblem::Unreachable)),
    );
    let bell = goes(id("Terrace door", "Living room"), false);
    let you = Target::You("Close the cat flap".into());
    home.plan(bell, you, PlanDoes::Tells);
    home.view.event(AutomationEvent::Sensor(Sensor {
        room: Some("Cellar".into()),
        what_for: Some(Use::Freezer),
        limit: Some(Limit {
            side: Side::Above,
            at: -12_000,
            well: -14_000,
            lasts: 1200,
        }),
        watched: Watched::Alert {
            since: NOW - Duration::from_secs(4500),
        },
        ..sensor(&board("Cellar"), "temperature", "°C", -9_300)
    }));
    let mut members: Vec<Member> = [
        id("Kitchen window", "Kitchen"),
        id("Terrace door", "Living room"),
    ]
    .map(Member::Thing)
    .into();
    members.sort();
    home.group(1, "Windows and doors", members, Some(Tells::AfterAWhile));
    let mut members: Vec<Member> = lamps
        .iter()
        .filter(|(room, ..)| *room == "Living room")
        .map(|(room, name, _)| Member::Thing(id(name, room)))
        .collect();
    members.sort();
    home.group(2, "Living room lights", members, None);
    home
}

impl Home {
    fn group(&mut self, number: u32, name: &str, members: Vec<Member>, tells: Option<Tells>) {
        let known = KnownGroup {
            number,
            group: Group {
                name: name.into(),
                members,
                tells,
                turned: Vec::new(),
            },
            watched: Watched::Well,
        };
        for (data, last) in in_parts(&known) {
            self.view.event(AutomationEvent::Group { data, last });
        }
    }
}

pub fn save_all(home: &mut Home, folder: &Path, name: &str) {
    save(&mut home.view, folder, name, USUAL);
    save(&mut home.view, folder, &format!("{name}-wide"), WIDE);
    save(&mut home.view, folder, &format!("{name}-small"), SMALL);
}

fn save_choices(folder: &Path) {
    let mut home = furnished();
    let draft = |home: &mut Home, step| home.act(Step::Draft(step));
    home.act(Step::New);
    save_all(&mut home, folder, "net-10-new");
    draft(&mut home, DraftStep::Begins(Kind::Contacts));
    save(&mut home.view, folder, "net-11-contacts", USUAL);
    draft(&mut home, DraftStep::Begins(Kind::Values));
    save(&mut home.view, folder, "net-12-values", USUAL);
    draft(&mut home, DraftStep::Begins(Kind::Times));
    draft(&mut home, DraftStep::Dial(Dial::Hour));
    save_all(&mut home, folder, "net-13-time");
    draft(&mut home, DraftStep::Open(Part::Target));
    save_all(&mut home, folder, "net-14-output");
    let number = (1..60).find(|&number| {
        let one = home.view.thing_of(number);
        one.is_some_and(|one| one.name == "Garden lights")
    });
    draft(&mut home, DraftStep::Output(number.expect("the lights")));
    save_all(&mut home, folder, "net-15-draft");
    draft(&mut home, DraftStep::Open(Part::Does));
    save(&mut home.view, folder, "net-16-does", USUAL);
    draft(&mut home, DraftStep::Does(PlanDoes::OnFor(0)));
    save(&mut home.view, folder, "net-17-for", USUAL);
    let number = (1..60).find(|&number| {
        let one = home.view.thing_of(number);
        one.is_some_and(|one| one.name == "Terrace door")
    });
    draft(&mut home, DraftStep::Contact(number.expect("the door")));
    save(&mut home.view, folder, "net-18-contact", USUAL);
    draft(&mut home, DraftStep::Open(Part::Between));
    save(&mut home.view, folder, "net-19-between", USUAL);
    draft(&mut home, DraftStep::Open(Part::On));
    save(&mut home.view, folder, "net-20-opens", USUAL);
    draft(&mut home, DraftStep::Value(1));
    save(&mut home.view, folder, "net-21-limit", USUAL);
    draft(&mut home, DraftStep::Begins(Kind::Times));
    draft(&mut home, DraftStep::You);
    save(&mut home.view, folder, "net-22-tell-me", USUAL);
    for letter in "Take the bins out".chars() {
        home.view.write(&mut Fonts::new(), letter);
    }
    save_all(&mut home, folder, "net-23-words");
    draft(&mut home, DraftStep::Done);
    save(&mut home.view, folder, "net-24-reminder", USUAL);
}

fn save_nets(folder: &Path) {
    let mut home = furnished();
    home.act(Step::NewNet);
    save_all(&mut home, folder, "net-30-new-net");
    home.act(Step::Edit(EditStep::Tagged));
    save(&mut home.view, folder, "net-31-tags", USUAL);
    home.act(Step::Edit(EditStep::Cancel));
    let garden = Net {
        name: "Garden".into(),
        joins: Joins::Tagged(vec![Tag::read("Outside").expect("a tag")]),
        with: vec![device("Hall").owner],
        without: Vec::new(),
    };
    home.net(2, &garden);
    save(&mut home.view, folder, "net-32-two-nets", USUAL);
    home.act(Step::Net(2));
    save(&mut home.view, folder, "net-33-empty-net", USUAL);
    home.act(Step::Devices);
    save(&mut home.view, folder, "net-34-devices", USUAL);
    home.act(Step::Edit(EditStep::AskToRemove(true)));
    save(&mut home.view, folder, "net-35-remove-net", USUAL);
}

/// 500 boards with a contact, a lamp and a value each, and as many automations as there
/// can be.
fn save_many(folder: &Path) {
    let mut home = Home::new();
    for at in 0..500 {
        let room = format!("Room {}", at / 25 + 1);
        let from = format!("Board {}", at + 1);
        home.thing(thing(
            &format!("Light {}", at + 1),
            &from,
            &room,
            Some(at % 3 == 0),
        ));
        let button = format!("Button {}", at + 1);
        home.thing(contact(thing(&button, &from, &room, Some(false))));
        home.view.event(AutomationEvent::Sensor(Sensor {
            room: Some(room),
            ..sensor(&from, "humidity", "%", 48_000 + at)
        }));
        if at < 200 {
            let of = |name: String| thing(&name, &from, "", None).id;
            let start = if at % 2 == 0 {
                goes(of(button), true)
            } else {
                daily((at * 7 % 1440) as u16)
            };
            let target = output(of(format!("Light {}", at + 1)));
            home.plan(start, target, PlanDoes::Turns);
        }
    }
    let mut fonts = Fonts::new();
    let mut picture = Picture::new(USUAL.0, USUAL.1);
    let mut time = |home: &mut Home, what: &str| {
        home.view.view(&mut fonts, USUAL);
        let begin = Instant::now();
        home.view
            .event(AutomationEvent::Devices(DevicesState::Active));
        let lamp = thing("Light 1", "Board 1", "Room 1", Some(true));
        home.view.event(AutomationEvent::Thing(lamp));
        let items = home.view.view(&mut fonts, USUAL);
        let after = begin.elapsed();
        let begin = Instant::now();
        home.view.view(&mut fonts, USUAL);
        let usual = begin.elapsed();
        let begin = Instant::now();
        picture.paint(&items, Rect::new(0, 0, USUAL.0, USUAL.1), &mut fonts);
        println!(
            "500 devices, {what}: {after:?} after a change, {usual:?} otherwise, {:?} for the \
             pixels",
            begin.elapsed()
        );
    };
    time(&mut home, "all");
    save_all(&mut home, folder, "net-40-500");
    home.act(Step::Now);
    time(&mut home, "now");
    save_all(&mut home, folder, "net-44-500-now");
    home.act(Step::ToNet);
    home.act(Step::Starts(Some(Kind::Contacts)));
    time(&mut home, "contacts");
    save(&mut home.view, folder, "net-41-500-contacts", USUAL);
    home.act(Step::Starts(Some(Kind::Times)));
    save(&mut home.view, folder, "net-42-500-times", USUAL);
    home.view.event(AutomationEvent::PlanGone(200));
    home.act(Step::New);
    home.act(Step::Draft(DraftStep::Begins(Kind::Contacts)));
    time(&mut home, "choice");
    save(&mut home.view, folder, "net-43-500-choice", USUAL);
}

pub fn save_net(folder: &Path) {
    let mut home = Home::new();
    home.thing(thing("lamp", "Board", "Kitchen", Some(false)));
    home.thing(contact(thing("button", "Board", "Kitchen", Some(false))));
    save(&mut home.view, folder, "net-00-first", USUAL);
    let mut home = furnished();
    save_all(&mut home, folder, "net-01-all");
    save(&mut home.view, folder, "net-01-all-800", (800, 600));
    home.act(Step::Starts(Some(Kind::Contacts)));
    save_all(&mut home, folder, "net-02-contacts");
    home.act(Step::Starts(None));
    home.click((775, 412), USUAL);
    save_all(&mut home, folder, "net-04-room");
    home.click((228, 532), USUAL);
    save(&mut home.view, folder, "net-03-one-contact", USUAL);
    let mut home = furnished();
    home.act(Step::Starts(Some(Kind::Times)));
    home.click((250, 374), USUAL);
    save(&mut home.view, folder, "net-09-several", USUAL);
    let mut home = furnished();
    home.view.propose_to_remove(17);
    save(&mut home.view, folder, "net-05-remove", USUAL);
    home.act(Step::AskToRemove(false));
    save_all(&mut home, folder, "net-06-plan");
    home.act(Step::Change);
    save(&mut home.view, folder, "net-07-change", USUAL);
    let mut home = furnished();
    home.view.propose_to_remove(20);
    home.act(Step::AskToRemove(false));
    save(&mut home.view, folder, "net-08-broken", USUAL);
    save_choices(folder);
    save_nets(folder);
    save_many(folder);
}
