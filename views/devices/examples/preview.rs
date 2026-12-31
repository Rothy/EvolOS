//! Writes pictures of the view, to check its look without starting EvolOS:
//! `cargo run -p evolos-devices-view --example preview --target <your PC> -- <folder>`

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use evolos_device::{
    Addresses, Change, Function, Kind, Link, NetworkStatus, Part, PublicKey, Pull, Reply, Request,
    Rights, Start, Value,
};
use evolos_devices_view::{Action, Devices, Show};
use evolos_elements::{
    font::Fonts,
    paint::{Picture, Rect},
};
use evolos_fake_device::{FakeDevice, LIGHT_SENSOR, SCREEN};
use evolos_protocol::{
    ChangeProblem, Changing, Choice, Contact, DeskState, DeviceDetails, DeviceInfo, DeviceKind,
    DeviceProblem, DevicesEvent, DevicesRequest, FunctionInfo, Harm, Introduction,
    IntroductionInfo, IntroductionState, JoinProblem, Joining, ManagerInfo, Offers, PartInfo,
    PcOrder, PcSays, PcState, Plugged, PluggedState, RemoteChoice, RemoteRefusal, Said, UnitInfo,
    Update, UpdateState, UpdateWait, Updates, What, read_tags,
};

#[path = "preview/managers.rs"]
mod managers;
#[path = "preview/wifi.rs"]
mod wifi;

const NOW: Duration = Duration::from_secs(4000);
const SAFE_OFF: Kind = Kind::Output {
    active_low: true,
    safe: false,
};
const PULLED: Kind = Kind::Input {
    active_low: true,
    pull: Pull::Up,
};

fn function(
    name: &str,
    pin: u8,
    kind: Kind,
    on: Option<bool>,
    about: &str,
    harm: Harm,
) -> FunctionInfo {
    FunctionInfo {
        function: Function {
            name: name.try_into().expect("a short name"),
            pin,
            kind,
        },
        said: Said {
            about: about.into(),
            harm,
        },
        on,
    }
}

fn device(view: &mut Devices, info: DeviceInfo, functions: Vec<FunctionInfo>) {
    let device = info.key;
    view.event(DevicesEvent::Device(DeviceInfo {
        functions: functions.len() as u8,
        standing: evolos_protocol::Standing::Fine,
        updates: Updates::Manual,
        update: Update::Nothing,
        ..info
    }));
    for (index, function) in functions.into_iter().enumerate() {
        view.event(DevicesEvent::Function {
            device,
            index: index as u8,
            function,
        });
    }
}

fn info(
    key: u8,
    name: &str,
    contact: Option<u64>,
    is_connected: bool,
    rights: Rights,
) -> DeviceInfo {
    DeviceInfo {
        key: PublicKey([key; 32]),
        kind: DeviceKind::Embedded,
        name: name.into(),
        offers: Offers { functions: true },
        tags: Vec::new(),
        rights,
        is_connected,
        is_refused: false,
        address: contact.map(|_| SocketAddr::from(([192, 0, 2, key], 48630))),
        last_contact: contact.map(|ago| NOW - Duration::from_secs(ago)),
        chip: contact.map_or("", |_| "ESP32-C3").into(),
        firmware: contact.map_or("", |_| "0.2.0").into(),
        functions: 0,
        standing: evolos_protocol::Standing::Fine,
        updates: Updates::Manual,
        update: Update::Nothing,
    }
}

fn at_the_workshop() -> Vec<FunctionInfo> {
    vec![
        function(
            "garden light",
            8,
            SAFE_OFF,
            Some(true),
            "lamp at the gate",
            Harm::Harmless,
        ),
        function("door", 9, PULLED, Some(false), "", Harm::Unknown),
        function(
            "heater",
            5,
            SAFE_OFF,
            Some(false),
            "under the bench",
            Harm::Possible,
        ),
        function(
            "climate",
            6,
            Kind::Bus { clock: 7 },
            None,
            "",
            Harm::Unknown,
        ),
    ]
}

fn home() -> Devices {
    let mut view = Devices::default();
    view.tick(NOW);
    let control = Rights {
        observe: true,
        control: true,
        develop: false,
    };
    let workshop = at_the_workshop();
    device(
        &mut view,
        info(1, "Workshop", Some(4), true, Rights::ALL),
        workshop,
    );
    let observe = Rights {
        control: false,
        ..control
    };
    let cellar = vec![function("pump", 4, SAFE_OFF, None, "", Harm::Unknown)];
    device(&mut view, info(2, "Cellar", None, false, observe), cellar);
    device(
        &mut view,
        info(3, "Balcony", Some(130), true, observe),
        Vec::new(),
    );
    let key = PublicKey([3; 32]);
    let functions = vec![
        function("lantern", 6, SAFE_OFF, None, "", Harm::Unknown).function,
        function("window", 7, PULLED, None, "", Harm::Unknown).function,
    ];
    view.event(DevicesEvent::Changed {
        device: key,
        functions,
    });
    view
}

fn save(view: &mut Devices, folder: &std::path::Path, name: &str, (width, height): (i32, i32)) {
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

/// More than anybody wants to look through. Computers with EvolOS are examples:
/// they cannot be paired yet.
fn fill(view: &mut Devices, count: u16) {
    const PLACES: [&str; 8] = [
        "Office",
        "Hall",
        "Storage",
        "Lab",
        "Kitchen",
        "Roof",
        "Gate",
        "Meeting room",
    ];
    for index in 0..count {
        let is_computer = index % 4 == 0;
        let mut key = [9; 32];
        key[..2].copy_from_slice(&index.to_le_bytes());
        let place = PLACES[usize::from(index) % PLACES.len()];
        let what = if is_computer { "PC" } else { "sensor" };
        let site = ["Berlin", "Hamburg", "Cologne"][usize::from(index / 8) % 3];
        let more = if index % 9 == 0 { ", important" } else { "" };
        let tags = format!("Place: {site}, Room: {place}{more}");
        let is_connected = index % 13 != 5;
        let ago = if is_connected {
            3
        } else {
            60 * u64::from(index % 55 + 2)
        };
        view.event(DevicesEvent::Device(DeviceInfo {
            key: PublicKey(key),
            kind: if is_computer {
                DeviceKind::Computer
            } else {
                DeviceKind::Embedded
            },
            offers: Offers {
                functions: !is_computer,
            },
            tags: read_tags(&tags).expect("tags"),
            chip: if is_computer { "" } else { "ESP32-C3" }.into(),
            firmware: if index % 7 == 2 { "0.1.0" } else { "0.2.0" }.into(),
            ..info(
                (index % 250) as u8 + 4,
                &format!("{place} {what} {}", index / 8 + 1),
                Some(ago),
                is_connected,
                Rights::ALL,
            )
        }));
    }
}

fn plug(view: &mut Devices) {
    let embedded = PluggedState::Embedded {
        name: String::new(),
        chip: "ESP32-C3".into(),
        firmware: "0.4.0".into(),
        id: [1; 6],
    };
    let states = [
        ("USB JTAG/serial debug unit", embedded),
        ("CP2102N USB to UART Bridge", PluggedState::Waiting),
        ("USB Serial", PluggedState::Silent),
    ];
    for (port, (name, state)) in (1..).zip(states) {
        let name = name.into();
        view.event(DevicesEvent::Plugged(Plugged { port, name, state }));
    }
}

/// What a device says about itself while its page is open.
fn equip(view: &mut Devices) {
    let device = PublicKey([1; 32]);
    let part = |name: &str, address, certain, works, values: &[(&str, &str, i32)]| PartInfo {
        part: Part {
            address,
            name: name.try_into().expect("a name"),
            certain,
            works,
        },
        values: values
            .iter()
            .map(|&(what, unit, thousandths)| Value {
                what: what.try_into().expect("a name"),
                unit: unit.try_into().expect("a unit"),
                thousandths,
            })
            .collect(),
    };
    let climate = [("temperature", "°C", 21_430), ("humidity", "%", 48_200)];
    let parts = [
        part("HTS221", 0x5F, true, true, &climate),
        part("BH1750", 0x23, false, true, &[("light", "lx", 312_000)]),
        part("MAG3110", 0x0E, true, false, &[]),
        part("SSD1306", 0x3C, false, true, &[]),
    ];
    view.event(DevicesEvent::Details {
        device,
        details: Box::new(DeviceDetails {
            own_name: "Tester".into(),
            id: [0x02, 0, 0, 0, 0, 1],
            uptime_seconds: 3 * 86_400,
            free_memory: 143_000,
            start: Start::Power,
            network: Some(NetworkStatus {
                kept: None,
                link: Link::Connected {
                    name: "Workshop".try_into().expect("a name"),
                    addresses: Addresses::new(),
                    signal: -58,
                },
                change: Change::None,
            }),
            parts: parts.len() as u8,
        }),
    });
    // The code of the device draws what its screen shows.
    let mut screen = FakeDevice::new(&[Function {
        name: "climate".try_into().expect("a name"),
        pin: 6,
        kind: Kind::Bus { clock: 7 },
    }]);
    screen.board.plug(LIGHT_SENSOR);
    screen.board.plug(SCREEN);
    (0..3).for_each(|_| screen.node.work());
    for start in [0, 512] {
        let Reply::Picture(part) = screen.over_cable(Request::Picture { start }) else {
            panic!("no picture");
        };
        view.event(DevicesEvent::Picture {
            device,
            width: part.width,
            height: part.height,
            start,
            dots: part.dots.to_vec(),
        });
    }
    for (index, part) in parts.into_iter().enumerate() {
        view.event(DevicesEvent::Part {
            device,
            index: index as u8,
            part,
        });
    }
}

/// Three computers. This one keeps the list, or it is the second one.
fn unit(is_second: bool) -> DevicesEvent {
    let manager = |number: u8, name: &str, contact| ManagerInfo {
        key: PublicKey([number; 32]),
        name: name.into(),
        is_active: number == 1,
        is_me: number == 1 + u8::from(is_second),
        contact,
        has_all: true,
        cannot_save: false,
        known: Some(4 - u16::from(number)),
        runs_automation: number == 1,
        can_run_automation: !is_second && number == 2,
    };
    let managers = Vec::from([
        manager(1, "", Contact::Connected),
        manager(2, "Kitchen PC", Contact::Connected),
        manager(3, "Workshop", Contact::Lost(Duration::from_secs(60))),
    ]);
    let name = "Zuhause bei Jörg".into();
    DevicesEvent::Unit(Some(UnitInfo { name, managers }))
}

/// Automation runs on the second one.
fn apart(is_second: bool) -> DevicesEvent {
    let mut unit = unit(is_second);
    if let DevicesEvent::Unit(Some(unit)) = &mut unit {
        for (one, runs) in unit.managers.iter_mut().zip([false, true, false]) {
            one.runs_automation = runs;
            one.can_run_automation = !is_second && one.is_me;
        }
    }
    unit
}

/// Another computer keeps the list and answers.
fn at_the_second(view: &mut Devices) {
    view.event(unit(true));
    view.event(DevicesEvent::Desk(DeskState::Open));
}

/// Automation runs on another EvolOS than the one with the devices.
fn save_apart(folder: &Path) {
    let usual = (1366, 768);
    let small = (400, 480);
    let kitchen = PublicKey([2; 32]);
    let mut view = home();
    view.event(unit(false));
    view.act(Action::AskManager(kitchen));
    save(&mut view, folder, "66-run-there-small", small);
    view.act(Action::AskRunThere(kitchen));
    save(&mut view, folder, "67-run-there-question", usual);
    save(&mut view, folder, "67-run-there-question-small", small);
    let mut away = unit(false);
    if let DevicesEvent::Unit(Some(unit)) = &mut away {
        unit.managers[1].contact = Contact::Lost(Duration::from_secs(60));
        unit.managers[1].can_run_automation = false;
    }
    view.event(away);
    save(&mut view, folder, "68-run-there-away", usual);
    let mut old = unit(false);
    if let DevicesEvent::Unit(Some(unit)) = &mut old {
        unit.managers[1].can_run_automation = false;
    }
    view.event(old);
    save(&mut view, folder, "68-run-there-not-now", usual);
    save(&mut view, folder, "68-run-there-not-now-small", small);
    view.act(Action::AskManager(kitchen));
    save(&mut view, folder, "69-run-there-old", usual);
    view.event(apart(false));
    save(&mut view, folder, "70-runs-there", usual);
    save(&mut view, folder, "70-runs-there-small", (400, 700));
    view.act(Action::AskRemoveManager(kitchen));
    save(&mut view, folder, "71-remove", usual);
    view.act(Action::AskUnit);
    save(&mut view, folder, "72-unit-apart", usual);
    let mut view = home();
    view.event(apart(true));
    view.event(DevicesEvent::Desk(DeskState::Open));
    view.act(Action::AskUnit);
    save(&mut view, folder, "73-unit-apart-second", usual);
}

fn save_joining(folder: &Path) {
    let usual = (1366, 768);
    let mut view = Devices::default();
    view.act(Action::FindUnits);
    save(&mut view, folder, "32-looks-for-units", usual);
    for (id, name) in [([1; 16], "Zuhause bei Jörg"), ([2; 16], "Office")] {
        let name = name.into();
        view.event(DevicesEvent::UnitFound { id, name });
    }
    view.event(DevicesEvent::UnitsSearched);
    save(&mut view, folder, "33-units", usual);
    view.act(Action::Join(0));
    view.event(DevicesEvent::Joining(Joining::Digits(42_317)));
    save(&mut view, folder, "34-digits", usual);
    let failed = Joining::Failed(JoinProblem::NotAllowed);
    view.event(DevicesEvent::Joining(failed));
    save(&mut view, folder, "35-not-allowed", usual);

    let mut view = home();
    view.tick(Duration::from_secs(4000));
    view.event(unit(false));
    view.act(Action::AskAllow);
    save(&mut view, folder, "36-allow", usual);
    let mut view = home();
    at_the_second(&mut view);
    save(&mut view, folder, "37-second-list", usual);
    view.act(Action::AskUnit);
    save(&mut view, folder, "38-second-unit", usual);
    view.act(Action::AskTakeOver);
    save(&mut view, folder, "40-take-over", usual);
    let mut gone = unit(true);
    if let DevicesEvent::Unit(Some(unit)) = &mut gone {
        unit.managers[0].contact = Contact::Lost(Duration::from_secs(60));
    }
    view.event(gone);
    save(&mut view, folder, "41-take-over-alone", usual);
    view.act(Action::ChangeActive);
    save(&mut view, folder, "42-changing", usual);
    let failed = Changing::Failed(ChangeProblem::NoAnswer);
    view.event(DevicesEvent::Changing(failed));
    save(&mut view, folder, "43-not-changed", usual);
    let lost = ["Garage", "Shed"].map(String::from).into();
    view.event(DevicesEvent::Overruled { lost, more: 0 });
    save(&mut view, folder, "44-overruled", usual);
    view.act(Action::Cancel);
    view.act(Action::Open(PublicKey([1; 32])));
    save(&mut view, folder, "39-second-device", usual);
    let mut view = home();
    view.event(unit(false));
    view.act(Action::AskManager(PublicKey([2; 32])));
    save(&mut view, folder, "45-manager", usual);
}

fn save_firmware(folder: &Path) {
    let version = || "0.8.0".to_string();
    let ready = |waits| Update::Ready {
        version: version(),
        waits,
    };
    let (sent, back) = (version(), version());
    let all = [
        ("46-new-firmware", Updates::Manual, ready(None)),
        (
            "47-firmware-waits",
            Updates::Automatic,
            ready(Some(UpdateWait::Proven)),
        ),
        (
            "48-sends-firmware",
            Updates::Manual,
            Update::Sending {
                version: sent,
                percent: 45,
            },
        ),
        (
            "49-went-back",
            Updates::Automatic,
            Update::WentBack { version: back },
        ),
    ];
    for (name, updates, update) in all {
        let mut view = home();
        let mut info = info(1, "Workshop", Some(4), true, Rights::ALL);
        (info.updates, info.update) = (updates, update);
        view.event(DevicesEvent::Device(info));
        if name.starts_with("49") {
            save(&mut view, folder, "50-went-back-list", (1366, 768));
        }
        view.act(Action::Open(PublicKey([1; 32])));
        save(&mut view, folder, name, (1366, 1000));
    }
}

/// Device 1 can use an output of others, and one of them uses its heater.
fn introduce(view: &mut Devices, states: [IntroductionState; 3]) {
    let one = |asks, name: &str, acts, function: &str| Introduction {
        asks: PublicKey([asks; 32]),
        name: name.into(),
        acts: PublicKey([acts; 32]),
        function: function.into(),
    };
    let all = [
        one(1, "ceiling lamp", 4, "ceiling lamp"),
        one(1, "far pump", 5, "pump"),
        one(4, "warm", 1, "heater"),
    ];
    for (introduction, state) in all.into_iter().zip(states) {
        view.event(DevicesEvent::Introduced(IntroductionInfo {
            introduction,
            state,
        }));
    }
}

/// Devices that can work together, one for each reason why some cannot.
fn neighbors() -> Devices {
    let mut view = home();
    let new = |info: DeviceInfo| DeviceInfo {
        firmware: "0.8.0".into(),
        ..info
    };
    let output = |name, about, harm| function(name, 4, SAFE_OFF, Some(false), about, harm);
    let mut workshop = at_the_workshop();
    workshop.truncate(3);
    let one = new(info(1, "Workshop", Some(4), true, Rights::ALL));
    device(&mut view, one, workshop);
    let hall = vec![
        output("ceiling lamp", "lamp above the stairs", Harm::Harmless),
        output("door opener", "lock of the front door", Harm::Possible),
        output("spare", "", Harm::Unknown),
    ];
    let one = new(info(4, "Hall", Some(4), true, Rights::ALL));
    device(&mut view, one, hall);
    let pump = vec![output("pump", "rain water", Harm::Possible)];
    let one = new(info(5, "Garden", Some(900), false, Rights::ALL));
    device(&mut view, one, pump);
    let fan = vec![output("fan", "", Harm::Harmless)];
    let one = info(6, "Attic", Some(4), true, Rights::ALL);
    device(&mut view, one, fan);
    view
}

fn save_together(folder: &Path) {
    use IntroductionState::{Beginning, Ending, Known, Lost};
    const PAGE: (i32, i32) = (1366, 1300);
    const NARROW: (i32, i32) = (420, 2300);
    const PHONE: (i32, i32) = (420, 768);
    let usual = (1366, 768);
    let key = PublicKey([1; 32]);
    let both = |view: &mut Devices, name: &str, wide| {
        save(view, folder, name, wide);
        let narrow = if wide == PAGE { NARROW } else { PHONE };
        save(view, folder, &format!("{name}-small"), narrow);
    };
    let mut view = neighbors();
    view.act(Action::Open(key));
    both(&mut view, "51-together-nothing", PAGE);
    view.act(Action::AskUse);
    both(&mut view, "52-together-device", usual);
    view.act(Action::UseDevice(PublicKey([4; 32])));
    both(&mut view, "53-together-output", usual);
    for (place, name) in ["harmless", "harmful", "unknown"].iter().enumerate() {
        view.act(Action::UseOutput(place));
        both(&mut view, &format!("54-together-{name}"), usual);
        view.act(Action::StepBack);
    }
    view.act(Action::UseOutput(1));
    view.act(Action::Agree);
    both(&mut view, "55-together-waits", usual);
    let Some(&DevicesRequest::Introduce { id, .. }) = view.take_effects().last() else {
        panic!("no wish");
    };
    view.event(DevicesEvent::NotIntroduced {
        id,
        device: Some(PublicKey([4; 32])),
        problem: DeviceProblem::Unreachable,
    });
    both(&mut view, "56-together-not-reached", usual);
    view.act(Action::Cancel);
    let ending = Ending {
        asks: false,
        acts: true,
    };
    introduce(&mut view, [Known, ending, Lost]);
    both(&mut view, "57-together-some", PAGE);
    view.act(Action::AskUse);
    view.act(Action::UseDevice(PublicKey([4; 32])));
    both(&mut view, "57-together-used", usual);
    view.act(Action::Cancel);
    view.act(Action::EndUse(0));
    both(&mut view, "58-together-end", usual);
    view.act(Action::RepairUse(2));
    both(&mut view, "59-together-again", usual);
    view.act(Action::Remove);
    both(&mut view, "60-together-remove", usual);
    view.act(Action::Cancel);
    let first = Ending {
        asks: true,
        acts: false,
    };
    introduce(&mut view, [first, Beginning, ending]);
    view.event(DevicesEvent::Removed(PublicKey([4; 32])));
    both(&mut view, "61-together-removed", PAGE);
    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    let one = info(1, "Workshop", Some(4), true, rights);
    device(&mut view, one, at_the_workshop());
    both(&mut view, "62-together-no-right", PAGE);
    at_the_second(&mut view);
    view.event(DevicesEvent::Desk(DeskState::Away));
    both(&mut view, "63-together-away", usual);

    let mut view = neighbors();
    for number in 1..60 {
        let name = format!("Office lamp {number}");
        let one = DeviceInfo {
            firmware: "0.8.0".into(),
            ..info(number + 10, &name, Some(4), number % 9 != 0, Rights::ALL)
        };
        let lamp = function("light", 4, SAFE_OFF, Some(false), "", Harm::Harmless);
        device(&mut view, one, vec![lamp]);
    }
    view.act(Action::Open(key));
    view.act(Action::AskUse);
    both(&mut view, "64-together-many", usual);
    for letter in "lamp 12".chars() {
        view.write(&mut Fonts::new(), letter);
    }
    both(&mut view, "65-together-found", usual);
}

/// What the others may do here, and the page of another computer.
fn save_computers(folder: &Path) {
    let both = |view: &mut Devices, name: &str| {
        save(view, folder, name, (1366, 768));
        save(view, folder, &format!("{name}-small"), (400, 480));
    };
    let remote = |choice, was_asked, can_save| DevicesEvent::Remote {
        choice,
        was_asked,
        can_save,
    };
    for (name, is_second, can_save) in [
        ("74-access-joined", true, true),
        ("75-access-not-saved", false, false),
    ] {
        let mut view = home();
        view.act(Action::AskAllow);
        for letter in "Kitchen PC".chars() {
            view.write(&mut Fonts::new(), letter);
        }
        view.act(Action::Save);
        view.event(unit(is_second));
        view.event(remote(RemoteChoice::default(), false, can_save));
        view.event(DevicesEvent::Joining(Joining::Joined));
        both(&mut view, name);
        if can_save {
            view.act(Action::Allowed(What::Operate, Choice::Ask));
            view.act(Action::Save);
            both(&mut view, "76-access-unit");
            view.act(Action::AskAccess);
            both(&mut view, "77-access-change");
        }
    }

    let available = UpdateState::Available {
        version: "0.8.0".into(),
        bytes: 12_000_000,
    };
    let state = |update, comes_back, failed: &[&str]| PcState {
        update,
        failed: failed.iter().map(|&name| name.into()).collect(),
        seconds: 3 * 86_400,
        comes_back,
    };
    let kitchen = PublicKey([2; 32]);
    let says = |operate, state| DevicesEvent::Pc {
        key: kitchen,
        says: Ok(PcSays {
            version: "0.7.0".into(),
            level: 1,
            choice: RemoteChoice::new(operate, operate),
            state: Some(state),
        }),
    };
    let refuses = |refusal| DevicesEvent::Pc {
        key: kitchen,
        says: Err(refusal),
    };
    let ordered = |order, result| DevicesEvent::Ordered {
        to: kitchen,
        order,
        result,
    };
    let page = |event| {
        let mut view = home();
        view.event(unit(false));
        view.act(Action::AskManager(kitchen));
        view.event(event);
        view
    };
    let fine = || state(available.clone(), true, &[]);
    let mut view = page(says(Choice::Always, fine()));
    both(&mut view, "78-computer");
    view.act(Action::Order(PcOrder::Restart));
    both(&mut view, "79-computer-order");
    view.event(ordered(PcOrder::Restart, Ok(())));
    view.event(refuses(RemoteRefusal::Unreachable));
    both(&mut view, "80-computer-restarts");
    let mut view = page(says(
        Choice::Ask,
        state(available.clone(), false, &["model"]),
    ));
    both(&mut view, "81-computer-asks");
    view.act(Action::Order(PcOrder::Install));
    both(&mut view, "82-computer-agree");
    view.event(ordered(PcOrder::Install, Err(RemoteRefusal::NoAnswer)));
    both(&mut view, "83-computer-no-answer");
    let ready = UpdateState::NextStart {
        version: "0.8.0".into(),
    };
    let mut view = page(says(Choice::Always, state(ready, true, &[])));
    both(&mut view, "84-computer-ready");
    let mut view = page(says(Choice::Never, fine()));
    both(&mut view, "85-computer-never");
    let mut view = page(refuses(RemoteRefusal::Unreachable));
    both(&mut view, "86-computer-away");
    let mut view = page(refuses(RemoteRefusal::TooOld));
    both(&mut view, "87-computer-old");

    let mut view = home();
    at_the_second(&mut view);
    let first = PublicKey([1; 32]);
    view.act(Action::AskManager(first));
    both(&mut view, "88-first-computer-asked");
    let DevicesEvent::Pc { says, .. } = says(Choice::Always, fine()) else {
        unreachable!();
    };
    view.event(DevicesEvent::Pc { key: first, says });
    both(&mut view, "89-first-computer");
}

fn save_unit(folder: &Path) {
    let usual = (1366, 768);
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    save(&mut view, folder, "28-start-unit", usual);
    let mut view = home();
    save(&mut view, folder, "29-without-unit", usual);
    view.event(unit(false));
    save(&mut view, folder, "30-with-unit", usual);
    view.act(Action::AskUnit);
    save(&mut view, folder, "31-unit", usual);
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    let usual = (1366, 768);
    save(&mut Devices::default(), &folder, "0-nothing", usual);
    save_unit(&folder);
    save_joining(&folder);
    save_apart(&folder);
    save_computers(&folder);
    managers::save_all(&folder);
    wifi::save_all(&folder);
    let mut first = Devices::default();
    plug(&mut first);
    save(&mut first, &folder, "19-only-usb", usual);
    first.act(Action::AskPair(1));
    save(&mut first, &folder, "20-pair", usual);
    let mut view = home();
    fill(&mut view, 309);
    plug(&mut view);
    save(&mut view, &folder, "21-usb-and-list", usual);
    view.event(DevicesEvent::Unplugged(1));
    view.event(DevicesEvent::Unplugged(2));
    view.event(DevicesEvent::Unplugged(3));
    save(&mut view, &folder, "1-list", usual);
    save(&mut view, &folder, "2-list-wide", (1920, 1080));
    save(&mut view, &folder, "3-list-small", (640, 480));
    let mut fonts = Fonts::new();
    for letter in "office".chars() {
        view.write(&mut fonts, letter);
    }
    view.act(Action::Kind(Some(DeviceKind::Computer)));
    save(&mut view, &folder, "4-filtered", usual);
    let mut sorted = home();
    fill(&mut sorted, 309);
    sorted.show_folders(&["Place", "Room"]);
    save(&mut sorted, &folder, "10-folders", usual);
    sorted.open_folder("Berlin");
    save(&mut sorted, &folder, "11-in-a-folder", usual);
    sorted.open_folder("Office");
    save(&mut sorted, &folder, "12-in-a-room", usual);
    sorted.act(Action::AskFolders);
    save(&mut sorted, &folder, "13-choose-folders", usual);
    sorted.act(Action::Cancel);
    sorted.act(Action::AskTags);
    save(&mut sorted, &folder, "14-choose-tags", usual);
    sorted.act(Action::Cancel);
    sorted.act(Action::AskMore);
    save(&mut sorted, &folder, "15-tag-many", usual);
    view.act(Action::Open(PublicKey([1; 32])));
    equip(&mut view);
    save(&mut view, &folder, "5-embedded", (1366, 1200));
    save(&mut view, &folder, "5-embedded-small", (640, 1900));
    view.act(Action::Details(0));
    save(&mut view, &folder, "16-connection", usual);
    view.act(Action::AskNetwork);
    save(&mut view, &folder, "17-network-old", usual);
    let mut newer = info(1, "Workshop", Some(4), true, Rights::ALL);
    newer.firmware = "0.9.1".into();
    let mut other = Devices::default();
    device(&mut other, newer, at_the_workshop());
    other.act(Action::Open(PublicKey([1; 32])));
    other.act(Action::AskNetwork);
    save(&mut other, &folder, "17-network", usual);
    view.act(Action::AskName);
    save(&mut view, &folder, "18-name", usual);
    view.act(Action::Cancel);
    view.act(Action::Switch(2, true));
    save(&mut view, &folder, "6-question", usual);
    view.act(Action::Agree);
    let effects = view.take_effects();
    let Some(&DevicesRequest::Switch { id, .. }) = effects.last() else {
        panic!("{effects:?}");
    };
    let problem = DeviceProblem::Unconfirmed;
    view.event(DevicesEvent::Failed { id, problem });
    save(&mut view, &folder, "7-problem", usual);
    view.act(Action::Open(PublicKey([3; 32])));
    save(&mut view, &folder, "8-changed", usual);
    let mut key = [9; 32];
    key[..2].copy_from_slice(&[0, 0]);
    view.act(Action::Open(PublicKey(key)));
    save(&mut view, &folder, "9-computer", usual);
    save_firmware(&folder);
    save_together(&folder);

    let mut view = Devices::default();
    fill(&mut view, 500);
    view.act(Action::Show(Show::All));
    view.view(&mut fonts, usual);
    let start = Instant::now();
    for _ in 0..20 {
        view.view(&mut fonts, usual);
    }
    println!("500 devices: {:?} for each picture", start.elapsed() / 20);
}
