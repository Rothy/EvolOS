use super::*;
use crate::{
    app::{
        Question,
        tests::{caused, click, press},
    },
    drivers::tests::{self, device, plug, ready},
    share::tests::shows,
    wish::tests::online,
};
use evolos_protocol::{
    FetchProblem, Paper, SharingEvent, SharingRequest, UsbDevice, WorkshopEvent, keys,
};
use evolos_setup::{Action as Change, Section};
use std::{vec, vec::Vec};

const IDS: DeviceIds = DeviceIds::usb(0x08E6, 1);

fn connected() -> (App, UsbDevice) {
    let mut app = ready();
    app.setup.network = vec![online()];
    app.sharing_connected();
    let reader = device(1, 2);
    plug(&mut app, std::slice::from_ref(&reader));
    (app, reader)
}

/// The person builds this program and says that it works.
fn build(app: &mut App, device: &UsbDevice, program: &str) {
    for (paper, text) in [
        (Paper::Files, "handbook.txt"),
        (Paper::Description, "Byte 0 switches it on (page 1)."),
    ] {
        app.workshop(WorkshopEvent::Paper {
            paper,
            text: text.into(),
            first: true,
        });
    }
    tests::build(app, device, program);
}

#[test]
fn the_report_names_the_version_that_it_was_tried_with() {
    let report = |app: &mut App| {
        let offer = app.driver_offer(IDS).unwrap();
        offer.files[3].text.clone()
    };
    let (mut app, reader) = connected();
    build(&mut app, &reader, "first()");
    app.setup.computer.version = "0.9.0".into();
    assert!(report(&mut app).contains("- **EvolOS:** 0.8.0\n"));

    // An older EvolOS kept the driver without one.
    app.setup.computer.version.clear();
    build(&mut app, &reader, "second()");
    app.setup.computer.version = "0.9.0".into();
    assert!(report(&mut app).contains("- **EvolOS:** 0.9.0\n"));
}

fn can_share(app: &mut App) -> bool {
    app.open(Section::Hardware);
    let is_offered = app.driver_button(IDS).is_some();
    let word = if is_offered { "Share" } else { "Remove" };
    assert!(shows(app, word), "{word}");
    is_offered
}

fn press_share(app: &mut App) {
    app.change(Change::ShareDriver(IDS));
}

/// With a driver that works and a person who did not want to share it yet.
fn declined() -> App {
    let (mut app, reader) = connected();
    build(&mut app, &reader, "first()");
    app.view();
    click(&mut app, Action::Cancel);
    app.take_effects();
    app.open(Section::Hardware);
    app
}

/// The numbers and drivers that go to the sharing cell.
fn sent(app: &mut App) -> Vec<(u32, SharedDriver)> {
    let mut drivers = vec![];
    let mut driver = SharedDriver::default();
    for effect in caused(app) {
        if let Effect::Sharing(SharingRequest::Driver { id, part, last }) = effect {
            driver.add(part).unwrap();
            if last {
                drivers.push((id, core::mem::take(&mut driver)));
            }
        }
    }
    drivers
}

#[test]
fn evolos_asks_when_a_driver_works() {
    let (mut app, reader) = connected();
    build(&mut app, &reader, "first()");
    assert_eq!(app.question, Some(Question::Share));
    assert!(shows(&mut app, "Share your driver for Reader (08e6:0001)?"));
    assert!(shows(&mut app, "never your chat"));
    assert_eq!(app.focus, Some(Action::Cancel), "Enter gives nothing away");
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
    assert!(app.sharing.driver.is_none());

    assert!(can_share(&mut app));
    press_share(&mut app);
    assert_eq!(app.question, Some(Question::Share));
    press(&mut app, keys::ESCAPE);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
}

#[test]
fn all_that_is_sent_can_be_read_before() {
    let mut app = declined();
    press_share(&mut app);
    let texts = |files: &[File]| files.iter().map(|it| it.text.clone()).collect::<Vec<_>>();
    let shown = texts(&app.sharing.driver.as_ref().unwrap().files);
    assert!(shown[1].contains("first()"));
    for (place, text) in shown.iter().enumerate() {
        click(&mut app, Action::ShowPart(0, place));
        for line in text.lines().filter(|line| line.len() < 60) {
            assert!(shows(&mut app, line.trim()), "{line}");
        }
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.focus, Some(Action::ShowPart(0, place)));
    }
    click(&mut app, Action::Share);
    let [(1, driver)] = &sent(&mut app)[..] else {
        panic!()
    };
    assert_eq!(texts(&driver.files().unwrap()), shown);
    assert_eq!(app.question, Some(Question::SignIn));
}

#[test]
fn the_device_tells_what_became_of_it() {
    let mut app = declined();
    app.setup.consents.set(Part::Driver, Consent::Ask);
    press_share(&mut app);
    click(&mut app, Action::Share);
    app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
    assert!(shows(&mut app, "WDJB-MJHT"));
    app.sharing(SharingEvent::State(SignIn::In));
    assert_eq!(app.question, None);
    assert!(shows(&mut app, "Sharing"));
    assert!(!can_share(&mut app));

    let problem = SharingProblem::Connection(FetchProblem::Broken);
    app.sharing(SharingEvent::Failed { id: 1, problem });
    assert!(shows(&mut app, "Share again"));
    press_share(&mut app);
    click(&mut app, Action::Share);
    let by = "ada".into();
    app.sharing(SharingEvent::Shared {
        id: 2,
        number: 7,
        by,
    });
    assert!(shows(&mut app, "Shared as number 7 by ada, thank you."));
    assert!(!can_share(&mut app));

    // Another version is another driver.
    build(&mut app, &device(1, 2), "second()");
    assert_eq!(app.question, Some(Question::Share));
}

#[test]
fn a_person_decides_once_for_all_drivers() {
    let set = |app: &mut App, consent| app.setup.consents.set(Part::Driver, consent);
    let (mut app, reader) = connected();
    set(&mut app, Consent::Never);
    build(&mut app, &reader, "first()");
    app.open(Section::Hardware);
    assert_eq!((app.question, sent(&mut app)), (None, vec![]));
    assert!(!can_share(&mut app));

    set(&mut app, Consent::Always);
    build(&mut app, &reader, "second()");
    let question = Some(Question::Share);
    assert_eq!(app.question, question, "not without a name at GitHub");
    press(&mut app, keys::ESCAPE);
    app.sharing(SharingEvent::State(SignIn::In));
    build(&mut app, &reader, "third()");
    assert_eq!((app.question, sent(&mut app).len()), (None, 1));
    build(&mut app, &reader, "write('ada@example.org')");
    assert_eq!((app.question, sent(&mut app)), (question, vec![]));
    assert!(shows(&mut app, PERSONAL));
}

#[test]
fn nothing_is_asked_that_cannot_be_done() {
    let (mut app, reader) = connected();
    app.setup.network = Vec::new();
    build(&mut app, &reader, "first()");
    app.open(Section::Hardware);
    assert_eq!(app.question, None);
    assert!(!can_share(&mut app));

    let (mut app, reader) = connected();
    app.sharing(SharingEvent::State(SignIn::In));
    app.setup.consents.set(Part::Driver, Consent::Always);
    let others: Vec<_> = (2..2 + MAX_SHARING as u16)
        .map(|it| device(it, it as u8))
        .collect();
    for other in &others {
        build(&mut app, other, "first()");
        assert_eq!(app.question, None);
    }
    assert_eq!(app.sending(), MAX_SHARING);
    build(&mut app, &reader, "first()");
    assert!(!can_share(&mut app), "they go first");
    app.sharing_lost();
    app.sharing_connected();
    assert!(can_share(&mut app));
}

#[test]
fn a_removed_driver_leaves_the_question() {
    let mut app = declined();
    press_share(&mut app);
    click(&mut app, Action::Share);
    app.remove_driver(IDS);
    app.sharing(SharingEvent::Shared {
        id: 1,
        number: 7,
        by: "ada".into(),
    });
    assert!(!shows(&mut app, "number 7"));
}
