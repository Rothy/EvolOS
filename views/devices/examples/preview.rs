//! Writes pictures of the view, to check its look without starting EvolOS:
//! `cargo run -p evolos-devices-view --example preview --target <your PC> -- <folder>`

use std::{
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

use evolos_device::{Function, Kind, PublicKey, Pull, Rights};
use evolos_devices_view::{Action, Devices, Show};
use evolos_elements::{
    font::Fonts,
    paint::{Picture, Rect},
};
use evolos_protocol::{
    DeviceInfo, DeviceKind, DeviceProblem, DevicesEvent, DevicesRequest, FunctionInfo, Harm,
    Offers, Said, read_tags,
};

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
    }
}

fn home() -> Devices {
    let mut view = Devices::default();
    view.tick(NOW);
    let control = Rights {
        observe: true,
        control: true,
        develop: false,
    };
    let workshop = vec![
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
    ];
    device(
        &mut view,
        info(1, "Workshop", Some(4), true, control),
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

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&folder).expect("the folder");
    let usual = (1366, 768);
    save(&mut Devices::default(), &folder, "0-nothing", usual);
    let mut view = home();
    fill(&mut view, 309);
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
    save(&mut view, &folder, "5-embedded", (1366, 1100));
    view.act(Action::Details(0));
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
