use super::*;
use crate::app::tests::*;
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{
    CellInfo, FromManager, ViewsEvent, ViewsRequest, WorkshopEvent, WorkshopState,
};
use std::{vec, vec::Vec};

pub(crate) fn device(product: u16, port: u8) -> UsbDevice {
    UsbDevice {
        place: vec![1, port],
        vendor: 0x08E6,
        product,
        name: "Reader".into(),
        ..UsbDevice::default()
    }
}

/// The cells that come before those of the drivers.
const OTHERS: u8 = 3;

pub(crate) fn plug(app: &mut App, devices: &[UsbDevice]) {
    app.manager(FromManager::Unused(None));
    for device in devices {
        app.manager(FromManager::Unused(Some(device.clone())));
    }
    app.manager(FromManager::AllUnused);
}

pub(crate) fn go_to(app: &mut App, step: Step, device: &UsbDevice) {
    app.workshop(WorkshopEvent::State(WorkshopState {
        step,
        device: device.clone(),
        ..WorkshopState::default()
    }));
}

pub(crate) fn cell(app: &mut App, number: usize, state: CellState) {
    app.manager(FromManager::Cell {
        index: OTHERS + number as u8,
        cell: CellInfo {
            name: DRIVER_CELLS[number].into(),
            state,
            restarts: 0,
            rights: "none".into(),
            talks_to: "none".into(),
        },
    });
}

/// The person builds this program for the device and says that it works.
pub(crate) fn build(app: &mut App, device: &UsbDevice, program: &str) {
    app.workshop(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: program.into(),
        first: true,
    });
    go_to(app, Step::Question, device);
    app.change_workshop(Change::Yes);
    go_to(app, Step::Trying, device);
    // The driver runs only after it was started.
    app.take_effects();
    go_to(app, Step::Runs, device);
    app.change_workshop(Change::Works);
    go_to(app, Step::Works, device);
}

pub(crate) fn runs(effects: &[Effect]) -> Vec<(u8, u8, &str)> {
    let runs = effects.iter().filter_map(|effect| match effect {
        Effect::Run {
            number,
            place,
            program,
        } => Some((*number, place[1], program.as_str())),
        _ => None,
    });
    runs.collect()
}

pub(crate) fn saved(effects: Vec<Effect>) -> Vec<(u8, Vec<u8>)> {
    let saved = effects.into_iter().filter_map(|effect| match effect {
        Effect::Views(ViewsRequest::Save { place, data, last }) => {
            assert!(last);
            Some((place, data))
        }
        _ => None,
    });
    saved.collect()
}

pub(crate) fn stop(number: u8) -> Effect {
    Effect::Manager(ToManager::StopDriver { number })
}

/// With an empty stick.
pub(crate) fn ready() -> App {
    let mut app = started();
    app.views_connected();
    app.views(ViewsEvent::AllSent);
    app
}

#[test]
fn a_driver_that_works_is_kept_and_starts_with_its_device() {
    let reader = device(1, 2);
    let mut app = ready();
    plug(&mut app, std::slice::from_ref(&reader));
    build(&mut app, &reader, "first()");
    let effects = caused(&mut app);
    assert_eq!(runs(&effects), [], "it already runs on trial");
    let saved = saved(effects);
    assert_eq!(saved.len(), 1);

    // After a restart, the devices can come before or after the stick.
    for is_first in [true, false] {
        let mut app = started();
        let devices = [device(2, 1), reader.clone()];
        if is_first {
            plug(&mut app, &devices);
        }
        app.views_connected();
        for (place, data) in saved.clone() {
            let last = true;
            app.views(ViewsEvent::Content { place, data, last });
        }
        app.views(ViewsEvent::AllSent);
        if !is_first {
            assert_eq!(runs(&caused(&mut app)), []);
            plug(&mut app, &devices);
        }
        assert_eq!(runs(&caused(&mut app)), [(0, 2, "first()")]);
        cell(&mut app, 0, CellState::Running);
        plug(&mut app, &devices);
        assert_eq!(runs(&caused(&mut app)), [], "it runs already");

        cell(&mut app, 0, CellState::NotNeeded);
        plug(&mut app, &devices);
        let effects = caused(&mut app);
        assert_eq!(runs(&effects), [(0, 2, "first()")], "it was unplugged");
        cell(&mut app, 0, CellState::Running);
        plug(&mut app, &[]);
        plug(&mut app, &[device(1, 5)]);
        assert_eq!(runs(&caused(&mut app)), [(0, 5, "first()")]);
    }
}

#[test]
fn the_working_version_stays_until_a_new_one_works() {
    let reader = device(1, 2);
    let mut app = ready();
    plug(&mut app, std::slice::from_ref(&reader));
    build(&mut app, &reader, "first()");
    caused(&mut app);

    // The workshop turns to another device.
    go_to(&mut app, Step::Guessing, &device(2, 3));
    assert_eq!(runs(&caused(&mut app)), [(0, 2, "first()")]);
    cell(&mut app, 0, CellState::Running);

    app.workshop(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: "second()".into(),
        first: true,
    });
    go_to(&mut app, Step::Question, &reader);
    app.change_workshop(Change::Yes);
    go_to(&mut app, Step::Trying, &reader);
    assert_eq!(runs(&caused(&mut app)), []);
    cell(&mut app, 0, CellState::NotNeeded);
    plug(&mut app, std::slice::from_ref(&reader));
    assert_eq!(runs(&caused(&mut app)), [], "the new one has the device");
    go_to(&mut app, Step::Runs, &reader);
    app.change_workshop(Change::DoesNotWork);
    go_to(&mut app, Step::Writing, &reader);
    let effects = caused(&mut app);
    assert_eq!(runs(&effects), [(0, 2, "first()")]);
    assert_eq!(saved(effects), []);

    build(&mut app, &reader, "second()");
    let effects = caused(&mut app);
    assert_eq!(saved(effects).len(), 1);
    app.workshop_lost();
    assert_eq!(runs(&caused(&mut app)), [(0, 2, "second()")]);
}

#[test]
fn a_driver_that_crashes_waits_for_the_person() {
    let reader = device(1, 2);
    let mut app = ready();
    plug(&mut app, std::slice::from_ref(&reader));
    build(&mut app, &reader, "go()");
    app.workshop_lost();
    caused(&mut app);
    for state in [CellState::Running, CellState::Failed] {
        cell(&mut app, 0, state);
    }
    plug(&mut app, std::slice::from_ref(&reader));
    assert_eq!(runs(&caused(&mut app)), []);
    app.change_device(DeviceChange::StartAgain(0));
    assert_eq!(runs(&caused(&mut app)), [(0, 2, "go()")]);
    cell(&mut app, 0, CellState::Failed);
    assert!(
        app.restart_driver(OTHERS.into()),
        "the panel with the cells can do it too"
    );
    assert_eq!(runs(&caused(&mut app)), [(0, 2, "go()")]);
    assert!(!app.restart_driver(0));
}

#[test]
fn a_removed_driver_ends_and_leaves_the_stick() {
    let reader = device(1, 2);
    let mut app = ready();
    plug(&mut app, std::slice::from_ref(&reader));
    build(&mut app, &reader, "go()");
    caused(&mut app);
    let remove = DeviceChange::RemoveDriver(DeviceIds::usb(0x08E6, 1));
    app.change_device(remove);
    app.change_device(DeviceChange::Cancel);
    assert_eq!(caused(&mut app), []);

    // It is still in the cell of the workshop.
    app.change_device(remove);
    app.change_device(DeviceChange::Agree);
    let effects = caused(&mut app);
    assert!(effects.contains(&Effect::Manager(ToManager::EndDriver)));
    assert_eq!(
        (runs(&effects), saved(effects.clone())),
        (vec![], vec![(0, vec![])])
    );

    build(&mut app, &reader, "go()");
    app.workshop_lost();
    cell(&mut app, 0, CellState::Running);
    caused(&mut app);
    app.change_device(remove);
    app.change_device(DeviceChange::Agree);
    let effects = caused(&mut app);
    assert!(effects.contains(&stop(0)));
    assert_eq!(saved(effects), [(0, vec![])]);
    plug(&mut app, std::slice::from_ref(&reader));
    assert_eq!(runs(&caused(&mut app)), []);
}

#[test]
fn more_devices_than_cells_wait_for_their_turn() {
    let readers: Vec<UsbDevice> = (1..=5).map(|port| device(1, port)).collect();
    let mut app = ready();
    plug(&mut app, &readers);
    build(&mut app, &readers[0], "go()");
    app.workshop_lost();
    let started = |effects: &[Effect]| -> Vec<(u8, u8)> {
        let runs = runs(effects).into_iter();
        runs.map(|(number, port, _)| (number, port)).collect()
    };
    let mut all = started(&caused(&mut app));
    all.sort();
    assert_eq!(all, [(0, 2), (1, 3), (2, 4), (3, 5)]);
    let others = [0, 1, 3, 4].map(|index| readers[index].clone());
    plug(&mut app, &others);
    assert_eq!(started(&caused(&mut app)), [(1, 1)]);
}
