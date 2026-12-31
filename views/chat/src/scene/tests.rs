use super::*;
use crate::{
    app::tests::*,
    automation::{
        alert_tests::alarmed,
        tests::{asked, pass},
    },
    unlock::Unlock,
};
use core::time::Duration;
use evolos_actions::Call;
use evolos_protocol::{
    AutomationEvent, Choice, DevicesEvent, KeysEvent, KeysState, PcOrder, RemoteAway, RemoteChoice,
    RemoteQuestion, RemoteWish, Sensor, ThingId, Watched, What,
};
use evolos_setup::Section;

type Change = fn(&mut App);

fn number(app: &mut App) -> u64 {
    app.view();
    app.scene_now().number
}

fn asks_now(app: &mut App) -> bool {
    app.view();
    app.scene_now().asks
}

fn connected() -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.devices_connected();
    app
}

fn wants(app: &mut App, number: u32) {
    app.device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
        number,
        from: "Study".into(),
        wish: RemoteWish::Order(PcOrder::Restart),
        seconds: Some(60),
    })));
    pass(app, 0);
}

#[test]
fn what_nobody_could_answer_makes_no_new_scene() {
    let mut app = connected();
    let first = number(&mut app);
    assert_eq!(first, 100_000, "a chat that starts again repeats none");
    app.tick(Duration::from_secs(5000));
    write(&mut app, "hello");
    app.device(DevicesEvent::Session(evolos_protocol::RemoteSession {
        with: "Study".into(),
        what: What::See,
        layout: "us".into(),
        end: None,
    }));
    assert_eq!(number(&mut app), first, "the bar asks nothing");
    assert!(!asks_now(&mut app));
}

#[test]
fn every_view_and_every_question_is_a_scene_of_its_own() {
    let mut app = connected();
    let mut last = number(&mut app);
    let steps: [(&str, Change); 11] = [
        ("setup", |app| app.open(Section::Hardware)),
        ("question", |app| app.act(Action::Power)),
        ("no question", |app| app.act(Action::Cancel)),
        ("chat", |app| app.show(View::Chat)),
        ("devices", |app| app.act(Action::OpenDevices)),
        ("tasks", |app| app.show(View::Tasks)),
        ("chat again", |app| app.show(View::Chat)),
        ("restart", |app| wants(app, 1)),
        ("another restart", |app| wants(app, 2)),
        ("no", |app| app.act(Action::Cancel)),
        ("the same", |app| wants(app, 2)),
    ];
    for (name, step) in steps {
        step(&mut app);
        let next = number(&mut app);
        assert!(next > last, "{name}");
        assert_eq!(number(&mut app), next, "{name} stays as it is");
        last = next;
    }
}

/// A click for one state of a call must not hit the button of the next one.
#[test]
fn what_stands_in_place_of_a_view_belongs_to_the_scene() {
    let mut app = connected();
    app.device(crate::afar::tests::unit());
    app.act(Action::OpenDevices);
    let kitchen = evolos_device::PublicKey([2; 32]);
    app.show_computer(kitchen);
    let before = number(&mut app);
    app.device(DevicesEvent::Pc {
        key: kitchen,
        says: Ok(evolos_protocol::PcSays {
            version: "0.8.0".into(),
            level: evolos_protocol::LEVEL_OF_SCREEN,
            choice: RemoteChoice::new(Choice::Always, Choice::Always),
            state: None,
        }),
    });
    app.see_screen();
    let calls = number(&mut app);
    assert!(calls > before);
    let View::Made(crate::made::Origin::Remote(id)) = app.view else {
        panic!("{:?}", app.view);
    };
    let state = RemoteAway::Refused(evolos_protocol::RemoteRefusal::No);
    app.device(DevicesEvent::Away { id, state });
    assert!(number(&mut app) > calls);
    assert!(!asks_now(&mut app), "the person here wanted it");
}

#[test]
fn only_what_nobody_here_wanted_asks() {
    let mut app = connected();
    for question in [Action::Power, Action::NewChat] {
        app.act(question);
        assert!(!asks_now(&mut app), "{question:?}");
        app.act(Action::Cancel);
    }
    wants(&mut app, 1);
    assert!(asks_now(&mut app), "another computer");
    let mut app = asked();
    assert!(asks_now(&mut app), "an automation");
    let mut app = connected();
    app.device(crate::afar::tests::unit());
    app.device(DevicesEvent::Remote {
        choice: RemoteChoice::new(Choice::Always, Choice::Always),
        was_asked: true,
        can_save: true,
    });
    app.device(DevicesEvent::Session(evolos_protocol::RemoteSession {
        with: "Study".into(),
        what: What::See,
        layout: "us".into(),
        end: Some(evolos_protocol::RemoteEnd::StoppedThere),
    }));
    pass(&mut app, 0);
    assert!(asks_now(&mut app), "may it come back?");
}

#[test]
fn a_sensor_that_comes_by_itself_asks() {
    let mut app = connected();
    app.automation_connected();
    crate::automation::tests::to_things(&mut app);
    let before = number(&mut app);
    assert!(!asks_now(&mut app));
    app.automation(AutomationEvent::Sensor(Sensor {
        id: ThingId {
            owner: [9; 16],
            name: "5F:temperature".into(),
        },
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(21_000),
        from: "Board".into(),
        room: None,
        is_asked: true,
        what_for: None,
        limit: None,
        watched: Watched::Well,
        proof: None,
        is_quiet: false,
    }));
    assert!(number(&mut app) > before);
    assert!(asks_now(&mut app));
}

#[test]
fn a_call_asks_only_if_the_model_wants_it() {
    let mut app = connected();
    app.change(evolos_setup::Action::Run(Call::ShutDown));
    assert!(app.question.is_some() && !asks_now(&mut app));
    app.act(Action::Cancel);
    exchange(
        &mut app,
        "Can you reboot?",
        r#"{"name": "restart", "arguments": {}}"#,
        evolos_protocol::End::Finished,
    );
    assert!(app.question.is_some(), "the model proposes it");
    assert!(asks_now(&mut app));
}

#[test]
fn the_passphrase_is_a_question_of_its_own() {
    let mut app = connected();
    let before = number(&mut app);
    app.unlock = Unlock::waiting();
    app.setup.keys(KeysEvent::State(KeysState::Unknown));
    app.tick(app.now);
    let waits = number(&mut app);
    assert!(waits > before);
    assert!(!asks_now(&mut app), "there is nothing to answer yet");
    app.setup.keys(KeysEvent::State(KeysState::Locked));
    app.tick(app.now);
    assert!(number(&mut app) > waits);
    assert!(asks_now(&mut app));
}

#[test]
fn an_alert_asks_above_every_view() {
    let mut app = alarmed(Action::OpenChat);
    let with = number(&mut app);
    assert!(asks_now(&mut app));
    app.act(Action::SeeAlert);
    assert!(number(&mut app) > with);
    assert!(!asks_now(&mut app));
}

#[test]
fn the_display_hears_each_scene_once_and_before_its_picture() {
    let empty = Rect::new(0, 0, 0, 0);
    let part = Rect::new(5, 6, 7, 8);
    let scene = |number, asks| Scene { number, asks };
    let mut told = None;
    let first = scene(1, false);
    assert_eq!(news(first, &mut told, part), (Some(first), part));
    assert_eq!(news(first, &mut told, part), (None, part));
    assert_eq!(news(first, &mut told, empty), (None, empty));
    for next in [scene(2, false), scene(2, true)] {
        let (told_now, area) = news(next, &mut told, empty);
        assert_eq!(told_now, Some(next));
        assert!(
            !area.is_empty(),
            "nothing else changed, and it still hears it"
        );
    }
}
