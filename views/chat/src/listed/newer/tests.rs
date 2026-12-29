use super::*;
use crate::{
    app::{Effect, tests::caused},
    drivers::tests::{build, cell, device, plug, runs, saved, stop},
    listed::tests::{IDS, loading, news, offer, with},
    share::tests::shows,
};
use evolos_devices_view::Action as Change;
use evolos_protocol::{
    CellState, DriverNews, DriverProblem, DriverWish, ToManager, UpdateMode, UsbDevice,
};
use std::vec::Vec;

const START: Duration = Duration::from_secs(100);

fn newer() -> ListedDriver {
    ListedDriver {
        version: 3,
        ..offer()
    }
}

fn load() -> Effect {
    let (name, version) = ("reader".into(), 3);
    Effect::Manager(ToManager::Driver(DriverWish::Load { name, version }))
}

/// Version 2 is kept and runs, and the list has version 3 because the person
/// looked for a driver for something else.
fn offered() -> (App, UsbDevice) {
    let (mut app, reader) = loading();
    app.driver_loaded("old()");
    cell(&mut app, 0, CellState::Running);
    plug(&mut app, &[reader.clone(), device(9, 3)]);
    app.change_device(Change::LookForDriver(1));
    news(&mut app, DriverNews::Found(newer()));
    news(&mut app, DriverNews::Checked { number: 6 });
    app.take_effects();
    app.tick(START);
    (app, reader)
}

/// The person agreed, and version 3 just got its cell.
fn trying() -> (App, UsbDevice) {
    let (mut app, reader) = offered();
    app.change_device(Change::LoadDriver(0));
    assert_eq!(caused(&mut app), [], "nobody agreed yet");
    app.change_device(Change::Agree);
    assert_eq!(caused(&mut app), [load()]);
    assert!(shows(&mut app, "EvolOS loads version 3."));
    app.driver_loaded("new()");
    let effects = caused(&mut app);
    assert_eq!(runs(&effects), [(0, 2, "new()")]);
    assert_eq!(saved(effects), [], "it did not run yet");
    // The manager ends the old one first.
    cell(&mut app, 0, CellState::NotNeeded);
    assert!(shows(&mut app, "Version 3 starts."));
    (app, reader)
}

fn kept(app: &App) -> (&str, Option<u32>) {
    let program = &app.kept.driver_for(IDS).unwrap().program;
    (program, app.kept.origin_of(IDS).map(|it| it.version))
}

#[test]
fn a_newer_version_takes_the_place_once_it_has_run() {
    let (mut app, _) = trying();
    cell(&mut app, 0, CellState::Running);
    assert_eq!(app.rest_of_newer(), Some(PROOF));
    app.tick(START + PROOF - Duration::from_millis(1));
    assert_eq!(kept(&app), ("old()", Some(2)));
    assert_eq!(caused(&mut app), []);
    app.tick(START + PROOF);
    assert_eq!(kept(&app), ("new()", Some(3)));
    let effects = caused(&mut app);
    assert_eq!(runs(&effects), [], "it runs already");
    assert_eq!(saved(effects).len(), 1);
    assert_eq!(app.rest_of_newer(), None);
    assert!(shows(&mut app, "It is version 3 from EvolOS."));
    assert!(!shows(&mut app, "Load new version"));

    cell(&mut app, 0, CellState::Failed);
    assert_eq!(caused(&mut app), [], "from now on it is like any other");
    assert_eq!(kept(&app), ("new()", Some(3)));
}

#[test]
fn a_version_that_does_not_keep_running_goes_back() {
    for states in [
        &[CellState::Failed][..],
        &[CellState::Running, CellState::Failed],
        &[CellState::Running, CellState::NotNeeded],
    ] {
        let (mut app, _) = trying();
        for state in states {
            cell(&mut app, 0, *state);
        }
        let effects = caused(&mut app);
        assert_eq!(runs(&effects), [(0, 2, "old()")]);
        assert_eq!(saved(effects), []);
        cell(&mut app, 0, CellState::Running);
        app.tick(START + PROOF * 2);
        assert_eq!(kept(&app), ("old()", Some(2)));
        assert!(shows(&mut app, "Version 3 did not keep running"));
        assert!(shows(&mut app, "Load new version"), "it can be repeated");
        assert_eq!(app.hint, None);
    }

    let (mut app, _) = trying();
    app.show(View::Chat);
    cell(&mut app, 0, CellState::Failed);
    let hint = app.hint.as_ref().unwrap();
    assert!(hint.0.contains("so version 2 is back"));
}

#[test]
fn a_program_that_does_not_fit_changes_nothing() {
    let (mut app, _) = offered();
    app.change_device(Change::LoadDriver(0));
    app.change_device(Change::Agree);
    app.take_effects();
    news(&mut app, DriverNews::Failed(DriverProblem::WrongFile));
    assert!(shows(&mut app, "The driver is not what the list says"));
    app.driver_loaded("new()");
    assert_eq!(caused(&mut app), []);
    assert_eq!(kept(&app), ("old()", Some(2)));
}

#[test]
fn it_waits_for_all_devices_of_the_same_kind() {
    let (mut app, reader) = offered();
    plug(&mut app, &[reader, device(IDS.product, 4)]);
    assert_eq!(runs(&caused(&mut app)), [(1, 4, "old()")]);
    app.change_device(Change::LoadDriver(0));
    app.change_device(Change::Agree);
    app.take_effects();
    app.driver_loaded("new()");
    let effects = caused(&mut app);
    assert_eq!(runs(&effects), [(0, 2, "new()"), (1, 4, "new()")]);
    cell(&mut app, 0, CellState::Running);
    app.tick(START + PROOF);
    assert_eq!(kept(&app).0, "old()");
    cell(&mut app, 1, CellState::Running);
    app.tick(START + PROOF + PROOF);
    assert_eq!(kept(&app).0, "new()");
}

#[test]
fn a_device_that_is_gone_keeps_its_old_version() {
    let (mut app, reader) = trying();
    cell(&mut app, 0, CellState::Running);
    plug(&mut app, &[]);
    app.tick(START + PROOF);
    assert_eq!(kept(&app), ("old()", Some(2)));
    app.take_effects();
    plug(&mut app, &[reader]);
    assert_eq!(runs(&caused(&mut app)), [(0, 2, "old()")]);
}

#[test]
fn the_person_can_remove_it_meanwhile() {
    let (mut app, _) = trying();
    cell(&mut app, 0, CellState::Running);
    app.change_device(Change::RemoveDriver(IDS));
    app.change_device(Change::Agree);
    assert!(caused(&mut app).contains(&stop(0)));
    app.tick(START + PROOF);
    assert!(app.kept.driver_for(IDS).is_none());
    assert_eq!(caused(&mut app), []);
}

#[test]
fn nothing_newer_is_offered_for_an_own_driver() {
    let (mut app, reader) = offered();
    build(&mut app, &reader, "own()");
    app.show(View::Devices);
    assert!(!shows(&mut app, "Load new version"));
    app.take_effects();
    app.change_device(Change::LoadDriver(0));
    app.change_device(Change::Agree);
    assert_eq!(caused(&mut app), []);
    assert_eq!(kept(&app), ("own()", None));
}

#[test]
fn a_kept_driver_alone_never_asks_for_the_list() {
    for mode in [UpdateMode::Off, UpdateMode::Manual, UpdateMode::Automatic] {
        let (mut app, reader) = with(mode);
        let origin = Origin {
            publisher: "EvolOS".into(),
            version: 2,
        };
        let device = evolos_protocol::TriedDevice {
            vendor: IDS.vendor,
            product: IDS.product,
            ..Default::default()
        };
        let driver = SharedDriver {
            device,
            documents: String::new(),
            description: String::new(),
            guesses: String::new(),
            program: "old()".into(),
        };
        app.keep_listed(driver, origin);
        plug(&mut app, &[reader]);
        app.show(View::Devices);
        let effects = caused(&mut app);
        let is_wish = |it: &&Effect| matches!(it, Effect::Manager(ToManager::Driver(_)));
        assert_eq!(effects.iter().filter(is_wish).collect::<Vec<_>>().len(), 0);
    }
}
