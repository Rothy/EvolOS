use super::*;
use crate::app::{Action, Question, tests::*};
use evolos_protocol::{
    Cloud, FromManager, ModelEvent, Paper, RemoteModel, Server, WindowEvent, WorkshopState, keys,
};
use evolos_setup::Action as SetupChange;
use std::{slice, vec};

fn device() -> UsbDevice {
    UsbDevice {
        place: vec![1, 2],
        vendor: 0x08E6,
        product: 1,
        name: "Reader".into(),
        ..UsbDevice::default()
    }
}

pub(crate) fn go_to(app: &mut App, step: Step) {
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

/// With a device that has no driver yet, and Setup open there.
fn at_hardware() -> App {
    let mut app = started();
    app.manager(FromManager::Unused(None));
    app.manager(FromManager::Unused(Some(device())));
    app.manager(FromManager::AllUnused);
    write(&mut app, "show hardware\n");
    assert!(app.is_at_hardware());
    app
}

#[test]
fn the_workshop_never_leads_around_in_circles() {
    let mut app = at_hardware();
    app.change(SetupChange::Build(0));
    app.change_workshop(Change::ChooseModel);
    app.change(SetupChange::Open(Section::Hardware));
    app.change(SetupChange::Build(0));
    app.change_workshop(Change::Close);
    assert!(app.is_at_hardware());
    app.change(SetupChange::Close);
    assert_eq!(app.view, View::Chat);

    app.change_workshop(Change::ChooseModel);
    assert_eq!(app.view, View::Setup);
    app.change(SetupChange::Close);
    assert_eq!(
        app.view,
        View::Chat,
        "Setup leads back to where it came from"
    );
}

#[test]
fn a_device_without_a_driver_leads_there_and_back() {
    let mut app = at_hardware();
    app.change(SetupChange::Build(7));
    assert_eq!(app.view, View::Setup, "there is no such device");
    app.change(SetupChange::Build(0));
    assert_eq!(app.view, View::Workshop);
    let begin = tell(WorkshopRequest::Begin(device()));
    assert!(caused(&mut app).contains(&begin));
    go_to(&mut app, Step::Stuck);
    app.window(WindowEvent::Wheel(-3));
    app.view();
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert_eq!(app.view, View::Setup, "there is no strong model yet");
    app.change(SetupChange::Close);
    assert_eq!(app.view, View::Workshop);
    press(&mut app, keys::ESCAPE);
    assert!(app.is_at_hardware());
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
fn a_program_starts_by_itself_at_the_place_of_the_device() {
    let mut app = started();
    go_to(&mut app, Step::Question);
    app.workshop(WorkshopEvent::Paper {
        paper: Paper::Program,
        text: "go()".into(),
        first: true,
    });
    let attempt = |place: u8| Effect::Try {
        place: vec![1, place],
        program: "go()".into(),
    };
    app.change_workshop(Change::Yes);
    let words = String::new();
    assert_eq!(
        caused(&mut app),
        [tell(WorkshopRequest::Build {
            words: words.clone()
        })]
    );
    go_to(&mut app, Step::Trying);
    assert_eq!(caused(&mut app), [attempt(2)]);
    go_to(&mut app, Step::Runs);
    let elsewhere = UsbDevice {
        place: vec![1, 5],
        ..device()
    };
    app.manager(FromManager::Unused(Some(elsewhere)));
    app.manager(FromManager::AllUnused);
    app.change_workshop(Change::DoesNotWork);
    assert_eq!(
        caused(&mut app),
        [tell(WorkshopRequest::DoesNotWork { words })]
    );
    let end = Effect::Manager(ToManager::EndDriver);
    go_to(&mut app, Step::Writing);
    assert_eq!(caused(&mut app), slice::from_ref(&end));
    go_to(&mut app, Step::Trying);
    assert_eq!(caused(&mut app), [attempt(5)]);
    app.workshop_lost();
    assert_eq!(caused(&mut app), [end]);
}

#[test]
fn a_person_elsewhere_hears_only_what_needs_them() {
    let mut app = started();
    for step in [Step::Guessing, Step::Writing, Step::Trying, Step::Works] {
        go_to(&mut app, step);
        assert!(!app.status().0.contains("needs you"), "{step:?}");
    }
    for step in [Step::Question, Step::Impossible, Step::Runs, Step::Stuck] {
        app.hint = None;
        go_to(&mut app, step);
        assert!(app.status().0.contains("needs you"), "{step:?}");
        app.hint = None;
        go_to(&mut app, step);
        assert!(!app.status().0.contains("needs you"), "only once");
    }
    app.view = View::Workshop;
    app.hint = None;
    go_to(&mut app, Step::Runs);
    assert!(app.hint.is_none());
}

#[test]
fn the_work_goes_on_when_a_model_is_chosen() {
    let mut app = started();
    go_to(&mut app, Step::Stuck);
    app.change_workshop(Change::ChooseModel);
    assert_eq!(app.view, View::Setup);
    assert!(!caused(&mut app).contains(&tell(WorkshopRequest::GoOn)));
    app.setup.models.restore(RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: "large".into(),
    });
    assert!(caused(&mut app).contains(&tell(WorkshopRequest::GoOn)));
}

/// The card asks, and then the same happens as with the button.
#[test]
fn a_sentence_goes_on_with_the_driver_after_a_yes() {
    let mut app = started();
    app.setup.models.restore(RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: "large".into(),
    });
    enter(&mut app, "continue driver");
    assert_eq!((app.view, app.question), (View::Chat, None));
    assert!(app.status().0.contains("no driver"), "{:?}", app.status());

    go_to(&mut app, Step::Stuck);
    caused(&mut app);
    enter(&mut app, "continue driver");
    let Some(Question::Call(call)) = app.question else {
        panic!("no card");
    };
    assert!(!caused(&mut app).contains(&tell(WorkshopRequest::GoOn)));
    click(&mut app, Action::Run(call));
    assert_eq!(app.view, View::Workshop);
    assert!(caused(&mut app).contains(&tell(WorkshopRequest::GoOn)));
}

#[test]
fn the_name_is_that_of_a_strong_model() {
    let model = |name: &str| RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: name.into(),
    };
    let mut app = started();
    app.view = View::Workshop;
    go_to(&mut app, Step::Question);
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
