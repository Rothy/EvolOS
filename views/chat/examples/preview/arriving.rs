//! The card for a device that was just plugged in, from the first question to its value.

use evolos_chat::app::{Action, App, Effect};
use evolos_device::{Change, Link, NetworkProblem, NetworkStatus, PublicKey, Rights};
use evolos_protocol::{
    AutomationEvent, DeviceInfo, DeviceKind, DevicesEvent, DevicesRequest, DevicesState, KeysEvent,
    KeysRequest, KeysState, KnownWifi, Measured, Met, Offers, PairingProblem, Sensor, Standing,
    ThingId, Update, Updates, Watched, WindowEvent,
};
use evolos_setup::Effect as Request;
use std::{path::Path, time::Duration};

use crate::{Pictures, SMALL, TINY, WIDE};

const DEVICE: PublicKey = PublicKey([9; 32]);

struct Arriving {
    pictures: Pictures,
    now: Duration,
}

pub fn show(folder: &Path) {
    let mut app = App::new();
    crate::start(&mut app);
    app.setup.is_finished = true;
    let all = &mut Arriving {
        pictures: Pictures {
            app,
            folder: folder.into(),
            chat: 0,
        },
        now: Duration::from_secs(100),
    };
    wait(all, 0);
    all.pictures.app.automation_connected();
    let active = AutomationEvent::Devices(DevicesState::Active);
    all.pictures.app.automation(active);

    keys(all, &["Home"], KeysState::Open);
    plug(all, 1, false);
    save(all, "offer");
    all.pictures.app.act(Action::Agree);
    save(all, "joining");
    let id = pairs(all);
    let problem = PairingProblem::Network(NetworkProblem::NotFound);
    all.pictures
        .app
        .device(DevicesEvent::NotPaired { id, problem });
    save(all, "not-found");
    all.pictures.app.act(Action::Agree);
    let id = pairs(all);
    let problem = PairingProblem::Network(NetworkProblem::Password);
    all.pictures
        .app
        .device(DevicesEvent::NotPaired { id, problem });
    save(all, "wrong-password");
    unplug(all, 1);

    plug(all, 2, true);
    save(all, "beside-a-keyboard");
    unplug(all, 2);

    keys(all, &["Garage", "Home", "Home office"], KeysState::Open);
    plug(all, 3, false);
    save(all, "choose");
    unplug(all, 3);

    keys(all, &[], KeysState::Locked);
    plug(all, 4, false);
    save(all, "keys-closed");
    all.pictures.app.keys(KeysEvent::WrongPassphrase);
    save(all, "keys-wrong");
    unplug(all, 4);

    keys(all, &["Home"], KeysState::NoFile);
    plug(all, 5, false);
    all.pictures.app.act(Action::Agree);
    let id = pairs(all);
    all.pictures
        .app
        .device(DevicesEvent::Device(light_sensor()));
    all.pictures
        .app
        .device(DevicesEvent::Paired { id, device: DEVICE });
    save(all, "paired");
    all.pictures
        .app
        .automation(AutomationEvent::Sensor(light()));
    wait(all, 0);
    wait(all, 4000);
    save(all, "works");
}

fn save(all: &mut Arriving, name: &str) {
    for (size, end) in [(WIDE, ""), (SMALL, "-800"), (TINY, "-320")] {
        all.pictures.save(&format!("arriving-{name}{end}"), size);
    }
    // The card counts the time again on a new screen.
    wait(all, 0);
    wait(all, 1000);
}

fn wait(all: &mut Arriving, milliseconds: u64) {
    all.now += Duration::from_millis(milliseconds);
    all.pictures.app.tick(all.now);
    all.pictures.app.view();
    all.pictures.app.window(WindowEvent::Shown);
}

/// The names that the file of keys has, or that somebody typed.
fn keys(all: &mut Arriving, names: &[&str], state: KeysState) {
    let networks = names.iter().map(|name| KnownWifi {
        name: String::from(*name),
        is_own: false,
    });
    all.pictures.app.keys(KeysEvent::Networks {
        first: true,
        networks: networks.collect(),
        last: true,
    });
    all.pictures.app.keys(KeysEvent::State(state));
}

fn plug(all: &mut Arriving, port: u32, beside_input: bool) {
    let measured = |what: &str, unit: &str| Measured {
        what: what.into(),
        unit: unit.into(),
    };
    all.pictures.app.device(DevicesEvent::Met(Box::new(Met {
        port,
        number: port,
        known: None,
        measures: vec![measured("temperature", "°C"), measured("humidity", "%")],
        steers: false,
        network: NetworkStatus {
            kept: None,
            link: Link::Off,
            change: Change::None,
        },
        beside_input,
    })));
    wait(all, 0);
    wait(all, 1000);
}

fn unplug(all: &mut Arriving, port: u32) {
    all.pictures.app.device(DevicesEvent::Unplugged(port));
    wait(all, 0);
}

/// The keys let devices have the network. Returns the number of the pairing.
fn pairs(all: &mut Arriving) -> u32 {
    for effect in all.pictures.app.take_effects() {
        if let Effect::Setup(Request::Keys(KeysRequest::LetDevices { id, .. })) = effect {
            all.pictures.app.keys(KeysEvent::Let { id, is_let: true });
        }
    }
    wait(all, 1000);
    let effects = all.pictures.app.take_effects().into_iter();
    let mut numbers = effects.filter_map(|effect| match effect {
        Effect::Devices(DevicesRequest::Pair { id, .. }) => Some(id),
        _ => None,
    });
    numbers.next().expect("a pairing")
}

fn light() -> Sensor {
    Sensor {
        id: ThingId {
            owner: [9; 16],
            name: "light".into(),
        },
        what: "light".into(),
        unit: "lx".into(),
        thousandths: Some(320_000),
        from: "Light sensor".into(),
        room: None,
        is_asked: false,
        what_for: None,
        limit: None,
        watched: Watched::Well,
        proof: None,
        is_quiet: false,
    }
}

fn light_sensor() -> DeviceInfo {
    DeviceInfo {
        key: DEVICE,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        name: "Light sensor".into(),
        tags: Vec::new(),
        rights: Rights::ALL,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: Some(Duration::ZERO),
        chip: "ESP32-C3".into(),
        firmware: "0.9.1".into(),
        functions: 0,
        standing: Standing::Unknown,
        updates: Updates::Manual,
        update: Update::Nothing,
    }
}
