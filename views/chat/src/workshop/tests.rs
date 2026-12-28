use super::*;
use crate::app::{Action, tests::*};
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{
    Cloud, FromManager, ModelEvent, Paper, RemoteModel, Server, WindowEvent, WorkshopState, keys,
};
use std::vec;

fn device() -> UsbDevice {
    UsbDevice {
        place: vec![1, 2],
        vendor: 0x08E6,
        product: 1,
        name: "Reader".into(),
        ..UsbDevice::default()
    }
}

fn go_to(app: &mut App, step: Step) {
    app.workshop(WorkshopEvent::State(WorkshopState {
        step,
        device: device(),
        source: 9,
        corrections: 3,
    }));
}

fn question(app: &mut App, text: &str, last: bool) {
    let text = text.into();
    app.workshop(WorkshopEvent::Ask { text, last });
}

fn asked(text: &str, last: bool) -> Effect {
    Effect::Model(ModelRequest::Ask {
        chat: 0,
        text: text.into(),
        last,
    })
}

fn tell(request: WorkshopRequest) -> Effect {
    Effect::Workshop(request)
}

fn answered(end: End) -> Effect {
    tell(WorkshopRequest::Answered(end))
}

#[test]
fn setup_leads_there_too() {
    let mut app = started();
    app.manager(FromManager::Unused(None));
    app.manager(FromManager::Unused(Some(device())));
    app.manager(FromManager::AllUnused);
    app.act(Action::Open(evolos_setup::Section::Hardware));
    app.change(evolos_setup::Action::Driver(1));
    assert_eq!(app.view, View::Setup, "there is no such device");
    app.change(evolos_setup::Action::Driver(0));
    assert_eq!(app.view, View::Workshop);
    let begin = tell(WorkshopRequest::Begin(device()));
    assert!(caused(&mut app).contains(&begin));
    app.change_workshop(Change::Close);
    assert_eq!(app.view, View::Devices);
    app.change_device(DeviceChange::Close);
    assert_eq!(app.view, View::Chat, "Setup would lead around in circles");
}

#[test]
fn a_device_without_a_driver_leads_there_and_back() {
    let mut app = started();
    app.manager(FromManager::Unused(None));
    app.manager(FromManager::Unused(Some(device())));
    app.manager(FromManager::AllUnused);
    write(&mut app, "show devices\n");
    app.change_device(DeviceChange::Build(7));
    assert_eq!(app.view, View::Devices);
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert_eq!(app.view, View::Workshop);
    let begin = tell(WorkshopRequest::Begin(device()));
    assert!(caused(&mut app).contains(&begin));
    go_to(&mut app, Step::Source);
    app.window(WindowEvent::Wheel(-3));
    app.view();
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert_eq!(app.view, View::Setup, "there is no strong model yet");
    app.change(evolos_setup::Action::Close);
    assert_eq!(app.view, View::Workshop);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Devices);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn a_question_goes_to_the_model_and_its_answer_back() {
    let mut app = started();
    let long = "x".repeat(801);
    question(&mut app, &long, false);
    assert_eq!(caused(&mut app), []);
    question(&mut app, "end", true);
    let parts = [asked(&long[..800], false), asked("xend", true)];
    assert_eq!(caused(&mut app), parts);

    write(&mut app, "wait for me\n");
    assert!(!app.can_ask());
    assert_eq!(caused(&mut app), []);
    app.model(text(0, "0x65"));
    app.model(done(0, End::Finished, 0));
    assert!(app.messages.iter().all(|message| message.text != "0x65"));
    let effects = caused(&mut app);
    let answer = tell(WorkshopRequest::Answer("0x65".into()));
    assert_eq!(effects[..2], [answer, answered(End::Finished)]);
    assert!(effects.contains(&say(0, "wait for me")));
    assert!(!app.is_full(), "the conversation is as long as before");
}

#[test]
fn a_question_waits_until_the_model_is_free() {
    let mut app = started();
    write(&mut app, "hello\n");
    caused(&mut app);
    question(&mut app, "how", true);
    app.model(text(0, "Hi."));
    assert_eq!(caused(&mut app), []);
    app.model(done(0, End::Finished, 50));
    assert_eq!(caused(&mut app), [asked("how", true)]);
    assert_eq!(app.messages.last().unwrap().text, "Hi.");
}

#[test]
fn every_question_ends() {
    let mut app = started();
    go_to(&mut app, Step::Finding);
    question(&mut app, "one", true);
    caused(&mut app);
    app.change_workshop(Change::Stop);
    assert_eq!(caused(&mut app), [Effect::Model(ModelRequest::Stop)]);
    app.model(done(0, End::Stopped, 0));
    assert_eq!(caused(&mut app), [answered(End::Stopped)]);

    question(&mut app, "two", true);
    caused(&mut app);
    app.act(Action::ForgetChat);
    let effects = caused(&mut app);
    assert!(effects.contains(&answered(End::Interrupted)));

    question(&mut app, "three", true);
    app.change_workshop(Change::Stop);
    assert_eq!(caused(&mut app), [answered(End::Stopped)]);

    app.model(ModelEvent::Unavailable("gone".into()));
    question(&mut app, "four", true);
    assert_eq!(caused(&mut app), [answered(End::Unable)]);

    app.model(ready(1));
    question(&mut app, "five", true);
    caused(&mut app);
    app.model_lost();
    assert_eq!(caused(&mut app), [answered(End::Interrupted)]);

    question(&mut app, "six", true);
    app.model_connected();
    app.model(ready(1));
    caused(&mut app);
    app.workshop_lost();
    assert_eq!(caused(&mut app), [Effect::Model(ModelRequest::Stop)]);
}

#[test]
fn a_program_gets_the_place_of_the_device() {
    let mut app = started();
    go_to(&mut app, Step::Program);
    app.workshop(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: "go()".into(),
        first: true,
    });
    let attempt = |place: u8| Effect::Try {
        place: vec![1, place],
        program: "go()".into(),
    };
    app.change_workshop(Change::Try);
    let try_it = tell(WorkshopRequest::Try);
    assert_eq!(caused(&mut app), [try_it.clone(), attempt(2)]);
    let elsewhere = UsbDevice {
        place: vec![1, 5],
        ..device()
    };
    app.manager(FromManager::Unused(Some(elsewhere)));
    app.manager(FromManager::AllUnused);
    app.change_workshop(Change::Try);
    assert_eq!(caused(&mut app), [try_it, attempt(5)]);
    go_to(&mut app, Step::Trying);
    app.workshop_lost();
    let end = Effect::Manager(ToManager::EndDriver);
    assert_eq!(caused(&mut app), [end]);
}

#[test]
fn the_name_is_that_of_a_strong_model() {
    let model = |name: &str| RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: name.into(),
    };
    let mut app = started();
    app.view = View::Workshop;
    go_to(&mut app, Step::Source);
    for name in ["tiny-3b", "large"] {
        app.setup.models.restore(model(name));
    }
    let is_named = |app: &mut App, name: &str| {
        let items = std::format!("{:?}", app.view());
        items.contains(name)
    };
    assert!(is_named(&mut app, "large from"));
    assert!(!is_named(&mut app, "tiny-3b"));
    question(&mut app, "how", true);
    app.model(ModelEvent::By(Some(model("second"))));
    assert!(is_named(&mut app, "second from"));
}
