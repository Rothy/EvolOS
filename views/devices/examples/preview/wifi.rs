//! The page "Wi-Fi" and its dialogs, on a large, a usual and a very small screen.

use std::path::Path;
use std::time::Duration;

use evolos_device::{NetworkProblem, PublicKey, Rights};
use evolos_devices_view::{Action, Devices, Field, Networks, WifiAct};
use evolos_protocol::{
    DeskState, DeviceInfo, DeviceWifi, DevicesEvent, KeysState, MoveEnd, MoveState, MoveStep,
    Moving, Tag, WifiName, WifiRule, read_tags,
};

use crate::{at_the_second, device, info, save};

const SIZES: [(&str, (i32, i32)); 3] = [
    ("1920", (1920, 1080)),
    ("800", (800, 600)),
    ("320", (320, 480)),
];
const NAMES: [&str; 9] = [
    "Desk lamp",
    "Hall light",
    "Porch",
    "Radiator",
    "Thermometer",
    "Doorbell",
    "Washing machine",
    "Balcony",
    "Aquarium",
];

fn in_all_sizes(view: &mut Devices, folder: &Path, name: &str) {
    for (width, size) in SIZES {
        save(view, folder, &format!("wifi-{name}-{width}"), size);
    }
}

fn add(view: &mut Devices, key: u8, name: &str, tags: &str, has: &str) {
    let one = info(key, name, Some(4), true, Rights::ALL);
    let one = DeviceInfo {
        tags: read_tags(tags).expect("tags"),
        firmware: "0.9.1".into(),
        ..one
    };
    device(view, one, Vec::new());
    is_in(view, key, has, MoveState::Still);
}

fn is_in(view: &mut Devices, key: u8, has: &str, state: MoveState) {
    view.event(DevicesEvent::DeviceWifi(DeviceWifi {
        device: PublicKey([key; 32]),
        has: Some(WifiName(has.into())),
        state,
    }));
}

fn rules(view: &mut Devices, groups: &[(&str, &str)]) {
    let mut rules = vec![WifiRule {
        place: None,
        network: WifiName("Home".into()),
    }];
    rules.extend(groups.iter().map(|(value, network)| WifiRule {
        place: Some(Tag {
            group: Some("Room".into()),
            value: String::from(*value),
        }),
        network: WifiName(String::from(*network)),
    }));
    view.event(DevicesEvent::WifiRules {
        first: true,
        rules,
        last: true,
    });
}

fn moving(view: &mut Devices, done: u16, step: MoveStep) {
    view.event(DevicesEvent::Moving(Moving {
        network: WifiName("Home".into()),
        done,
        all: 40,
        step,
    }));
}

fn house() -> Devices {
    let mut view = Devices::default();
    view.tick(Duration::from_secs(4000));
    for number in 1..=40 {
        let name = match NAMES.get(usize::from(number) - 1) {
            Some(name) => String::from(*name),
            None => format!("Sensor {number}"),
        };
        let has = if number % 13 == 3 {
            "Old router"
        } else {
            "Home"
        };
        add(&mut view, number, &name, "Room: Study", has);
    }
    for (number, name) in [(41, "Gate"), (42, "Garage light"), (43, "Workbench")] {
        add(&mut view, number, name, "Room: Garage", "Garage");
    }
    rules(&mut view, &[("Garage", "Garage")]);
    keys(&mut view, KeysState::Open);
    view
}

fn keys(view: &mut Devices, keys: KeysState) {
    let usable = match keys {
        KeysState::Open => vec!["Home".into(), "Garage".into(), "Harbour".into()],
        _ => Vec::new(),
    };
    view.set_networks(Networks {
        usable,
        mine: Some("Home".into()),
        keys,
        ..Networks::default()
    });
}

fn act(view: &mut Devices, act: WifiAct) {
    view.act(Action::Wifi(act));
}

pub fn save_all(folder: &Path) {
    let mut view = Devices::default();
    act(&mut view, WifiAct::Open);
    in_all_sizes(&mut view, folder, "unknown");
    view.event(DevicesEvent::WifiRules {
        first: true,
        rules: Vec::new(),
        last: true,
    });
    in_all_sizes(&mut view, folder, "nothing");

    let mut view = house();
    in_all_sizes(&mut view, folder, "list");
    act(&mut view, WifiAct::Open);
    in_all_sizes(&mut view, folder, "page");
    act(&mut view, WifiAct::Filter(None, false));
    in_all_sizes(&mut view, folder, "filter");
    act(&mut view, WifiAct::Open);

    act(&mut view, WifiAct::Move(None));
    in_all_sizes(&mut view, folder, "agree-few");
    view.act(Action::Cancel);
    act(&mut view, WifiAct::Change(None));
    in_all_sizes(&mut view, folder, "choose");
    act(&mut view, WifiAct::Choose(2));
    in_all_sizes(&mut view, folder, "agree-all");
    view.act(Action::Cancel);
    act(&mut view, WifiAct::AskGroup);
    in_all_sizes(&mut view, folder, "groups");
    view.act(Action::Cancel);

    keys(&mut view, KeysState::Locked);
    act(&mut view, WifiAct::Move(None));
    in_all_sizes(&mut view, folder, "unlock");
    view.act(Action::Cancel);
    keys(&mut view, KeysState::NoFile);
    act(&mut view, WifiAct::Change(None));
    view.act(Action::Write(Field::Network));
    in_all_sizes(&mut view, folder, "type");
    view.act(Action::Save);
    in_all_sizes(&mut view, folder, "type-wrong");
    view.act(Action::Cancel);
    keys(&mut view, KeysState::Open);

    moving(&mut view, 6, MoveStep::At(PublicKey([3; 32])));
    view.tick(Duration::from_secs(4060));
    moving(&mut view, 7, MoveStep::At(PublicKey([3; 32])));
    is_in(&mut view, 3, "Old router", MoveState::Tries);
    in_all_sizes(&mut view, folder, "moving");
    let wrong = MoveState::Failed(NetworkProblem::Password);
    is_in(&mut view, 3, "Old router", wrong);
    let first = MoveEnd::First(PublicKey([3; 32]));
    moving(&mut view, 7, MoveStep::Over(first));
    in_all_sizes(&mut view, folder, "failed");

    is_in(&mut view, 3, "Old router", MoveState::Still);
    moving(&mut view, 7, MoveStep::Over(MoveEnd::Unreachable));
    for number in [1, 2] {
        let one = info(
            number,
            NAMES[usize::from(number) - 1],
            Some(4),
            false,
            Rights::ALL,
        );
        device(&mut view, one, Vec::new());
        is_in(&mut view, number, "Home", MoveState::Still);
    }
    in_all_sizes(&mut view, folder, "nobody-reached");

    at_the_second(&mut view);
    for number in 1..=43 {
        let has = match number {
            3 => "Old router",
            41.. => "Garage",
            _ => "Home",
        };
        is_in(&mut view, number, has, MoveState::Still);
    }
    in_all_sizes(&mut view, folder, "second");
    act(&mut view, WifiAct::Change(None));
    in_all_sizes(&mut view, folder, "second-choose");
    act(&mut view, WifiAct::Choose(2));
    in_all_sizes(&mut view, folder, "second-agree");
    view.act(Action::Cancel);
    view.event(DevicesEvent::Desk(DeskState::Away));
    in_all_sizes(&mut view, folder, "second-away");
}
