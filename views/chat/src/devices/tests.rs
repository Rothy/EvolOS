use super::*;
use crate::app::{Action, Question, tests::*};
use evolos_device::{Function, Kind, PublicKey, Right};
use evolos_protocol::{
    Contact, DeskState, DeviceInfo, DeviceKind, End, FIRST_RIGHTS, FunctionInfo, ManagerInfo,
    ModelEvent, ModelRequest, Offers, RemoteModel, Said, Server, UnitInfo, keys,
};
use std::vec;

const BALCONY: PublicKey = PublicKey([1; 32]);
const CELLAR: PublicKey = PublicKey([2; 32]);
const LIGHT_ON: &str =
    r#"{"name": "switch_device", "arguments": {"function": "garden light", "state": "on"}}"#;

pub fn info(key: PublicKey, name: &str) -> DeviceInfo {
    DeviceInfo {
        key,
        kind: DeviceKind::Embedded,
        offers: Offers { functions: true },
        name: name.into(),
        tags: vec![],
        rights: FIRST_RIGHTS,
        is_connected: true,
        is_refused: false,
        address: None,
        last_contact: None,
        chip: "Fake".into(),
        firmware: "1".into(),
        functions: 0,
        standing: evolos_protocol::Standing::Unknown,
        updates: evolos_protocol::Updates::Manual,
        update: evolos_protocol::Update::Nothing,
    }
}

fn add(app: &mut App, key: PublicKey, name: &str, functions: &[(&str, Harm)]) {
    add_this(app, info(key, name), functions);
}

fn add_this(app: &mut App, info: DeviceInfo, functions: &[(&str, Harm)]) {
    let key = info.key;
    app.device(DevicesEvent::Device(DeviceInfo {
        functions: functions.len() as u8,
        ..info
    }));
    for (index, (name, harm)) in functions.iter().enumerate() {
        app.device(DevicesEvent::Function {
            device: key,
            index: index as u8,
            function: FunctionInfo {
                function: Function {
                    name: (*name).try_into().unwrap(),
                    pin: 8,
                    kind: Kind::Output {
                        active_low: false,
                        safe: false,
                    },
                },
                said: Said {
                    about: String::new(),
                    harm: *harm,
                },
                on: None,
            },
        });
    }
}

pub fn add_lamp(app: &mut App) {
    add(app, BALCONY, "Hall", &[("lamp", Harm::Harmless)]);
}

/// With a larger model on another computer.
fn at_home() -> App {
    let mut app = started();
    let garden = [
        ("garden light", Harm::Harmless),
        ("light", Harm::Harmless),
        ("heater", Harm::Possible),
        ("fan", Harm::Harmless),
    ];
    add(&mut app, BALCONY, "Balcony", &garden);
    add(&mut app, CELLAR, "Cellar", &[("fan", Harm::Harmless)]);
    use_model(&mut app);
    app.take_effects();
    app
}

fn use_model(app: &mut App) {
    app.model(ModelEvent::By(Some(RemoteModel {
        server: Server::Computer("192.168.1.30:11434".parse().unwrap()),
        name: "large".into(),
    })));
}

/// Every switching that left the chat: number, device, function, state and
/// whether a person agreed.
fn switched(app: &mut App) -> Vec<(u32, PublicKey, String, bool, bool)> {
    let of_devices = app.take_effects().into_iter().filter_map(|effect| {
        let Effect::Devices(request) = effect else {
            return None;
        };
        let DevicesRequest::Switch {
            id,
            device,
            function,
            on,
            agreed,
        } = request
        else {
            panic!("{request:?}");
        };
        Some((id, device, function, on, agreed))
    });
    of_devices.collect()
}

fn answer(app: &App) -> &str {
    &app.messages.last().unwrap().text
}

#[test]
fn a_model_switches_something_harmless_and_the_measured_state_counts() {
    let mut app = at_home();
    exchange(
        &mut app,
        "I would like the garden light on",
        LIGHT_ON,
        End::Finished,
    );
    assert_eq!(app.question, None);
    let sent = switched(&mut app);
    let [(id, BALCONY, function, true, false)] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!(function, "garden light");
    assert_eq!(answer(&app), "Switching \"garden light\" on.");
    app.device(DevicesEvent::State { id: *id, on: false });
    assert_eq!(answer(&app), "\"garden light\" is off.");
    assert!(app.did.as_ref().unwrap().contains("is off"));
    app.device(DevicesEvent::State { id: *id, on: true });
    assert_eq!(answer(&app), "\"garden light\" is off.", "answered twice");
}

#[test]
fn what_can_do_harm_needs_a_yes() {
    let mut app = at_home();
    let heat = LIGHT_ON.replace("garden light", "heater");
    exchange(&mut app, "Please start the heater", &heat, End::Finished);
    assert!(matches!(app.question, Some(Question::Call(_))));
    assert_eq!(switched(&mut app), []);
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, switched(&mut app)), (None, vec![]), "Cancel");

    enter(&mut app, "turn on the heater");
    let Some(Question::Call(call)) = app.question else {
        panic!("no card");
    };
    assert_eq!(app.hint, None);
    click(&mut app, Action::Run(call));
    let sent = switched(&mut app);
    let [(id, BALCONY, _, true, true)] = sent[..] else {
        panic!("{sent:?}");
    };
    let problem = DeviceProblem::Missing(Right::Control);
    app.device(DevicesEvent::Failed { id, problem });
    assert!(app.status().1 && app.status().0.contains("Control"));
}

#[test]
fn the_small_model_never_switches_by_itself() {
    let mut app = at_home();
    app.model(ModelEvent::By(None));
    exchange(
        &mut app,
        "I want the garden light on",
        LIGHT_ON,
        End::Finished,
    );
    assert!(matches!(app.question, Some(Question::Call(_))));
    assert_eq!(switched(&mut app), []);
}

#[test]
fn a_model_cannot_choose_what_nobody_wrote() {
    for (question, problem) in [
        ("Make it nice outside", "write the name"),
        ("Is the garden light or the heater on?", ""),
        ("Compare the heater and the light", "only one thing"),
        ("I want the fan on", "Several devices"),
    ] {
        let mut app = at_home();
        exchange(&mut app, question, LIGHT_ON, End::Finished);
        let is_named = question.contains("garden light");
        assert_eq!(
            switched(&mut app).len(),
            usize::from(is_named),
            "{question}"
        );
        assert!(answer(&app).contains(problem), "{}", answer(&app));
    }
    // The name in the message counts, not the one that the model wrote.
    let mut app = at_home();
    let fan = LIGHT_ON.replace("garden light", "heater");
    exchange(
        &mut app,
        "I want the fan in the cellar on",
        &fan,
        End::Finished,
    );
    let sent = switched(&mut app);
    assert!(matches!(&sent[..], [(_, CELLAR, name, true, false)] if name == "fan"));
    // "Garden light" is not the light.
    let light = LIGHT_ON.replace("garden light", "light");
    exchange(
        &mut app,
        "I want the garden light on",
        &light,
        End::Finished,
    );
    assert_eq!(switched(&mut app)[0].2, "garden light");
}

#[test]
fn plain_orders_need_no_model() {
    let mut app = at_home();
    app.model(ModelEvent::Unavailable("no file".into()));
    enter(&mut app, "turn off the fan");
    assert!(app.status().0.contains("Balcony, Cellar") && app.status().1);
    assert_eq!(switched(&mut app), []);
    app.editor.clear();
    enter(&mut app, "turn off the fan at my balcony");
    let sent = switched(&mut app);
    let [(id, BALCONY, _, false, false)] = sent[..] else {
        panic!("{sent:?}");
    };
    app.device(DevicesEvent::State { id, on: false });
    assert_eq!(app.status(), ("\"fan\" is off.".into(), false));
    assert!(app.messages.is_empty());
}

#[test]
fn nobody_claims_to_know_what_became_of_a_lost_order() {
    let mut app = at_home();
    exchange(
        &mut app,
        "I want the garden light on",
        LIGHT_ON,
        End::Finished,
    );
    assert_eq!(switched(&mut app).len(), 1);
    app.devices_lost();
    assert!(answer(&app).contains("not known"), "{}", answer(&app));
    assert_eq!(switched(&mut app), [], "nothing is repeated");

    // In a new chat, the result has no message any more.
    let mut app = at_home();
    exchange(
        &mut app,
        "I want the garden light on",
        LIGHT_ON,
        End::Finished,
    );
    let id = switched(&mut app)[0].0;
    app.act(Action::ForgetChat);
    app.device(DevicesEvent::State { id, on: true });
    assert_eq!(app.status().0, "\"garden light\" is on.");
}

/// Another computer keeps the list, and the order went there or not.
#[test]
fn an_order_without_an_answer_is_never_called_done() {
    let ended = "The connection to the computer that keeps your list ended before the answer, so \
                 nobody knows whether this was done. You see it here once it answers.";
    let silent = "The computer that keeps your list does not answer at the moment, so this was \
                  not changed. Try again.";
    let done = "\"garden light\" is on";
    for (problem, text) in [
        (DeviceProblem::LineEnded, Some(ended)),
        (DeviceProblem::NotReached, Some(silent)),
        (DeviceProblem::ChangedMeanwhile, None),
        (DeviceProblem::Busy, None),
        (DeviceProblem::Passive, None),
    ] {
        let expected = text.map_or_else(|| explain(&problem), String::from);
        // With a model, and without one.
        let mut app = at_home();
        let wish = "I want the garden light on";
        exchange(&mut app, wish, LIGHT_ON, End::Finished);
        let id = switched(&mut app)[0].0;
        let problem = || problem.clone();
        app.device(DevicesEvent::Failed {
            id,
            problem: problem(),
        });
        assert_eq!(answer(&app), expected);
        assert!(!app.did.as_ref().unwrap().contains(done));

        enter(&mut app, "turn on the garden light");
        let id = switched(&mut app)[0].0;
        app.device(DevicesEvent::Failed {
            id,
            problem: problem(),
        });
        assert_eq!(app.status(), (expected, true));
        // What comes later belongs to nothing any more.
        app.device(DevicesEvent::State { id, on: true });
        assert!(!app.status().0.contains(done));
    }
}

/// It answers, and only an update helps. The reason stands on no page that is open now.
#[test]
fn an_order_says_what_helps_if_the_computers_do_not_fit() {
    let older = "The computer that keeps your list has an older version. Update it to change \
                 devices here.";
    let newer = "This computer has an older version. Update it to change devices here.";
    let not_read = "The computer that keeps your list does not answer at the moment. Try again.";
    let away = explain(&DeviceProblem::NotReached);
    for (desk, on, text) in [
        (DeskState::Older, Some(true), older),
        (DeskState::Newer, Some(true), newer),
        (DeskState::Older, None, older),
        (DeskState::Newer, None, newer),
        (DeskState::Away, Some(true), away.as_str()),
        (DeskState::Away, None, not_read),
    ] {
        let mut app = at_home();
        app.device(DevicesEvent::Desk(desk));
        let name = FunctionName::new("garden light").unwrap();
        let device = Some(BALCONY);
        app.order(DeviceFunction { device, name }, on, true);
        let id = app.ordered[0].id;
        let problem = DeviceProblem::NotReached;
        app.device(DevicesEvent::Failed { id, problem });
        assert_eq!(app.status(), (text.into(), true), "{desk:?}, {on:?}");
    }
}

/// What the model reads before the question.
fn facts(app: &mut App, question: &str) -> String {
    enter(app, question);
    let facts = app
        .take_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Model(ModelRequest::Facts { text, .. }) => Some(text),
            _ => None,
        });
    let facts = facts.collect();
    app.model(done(0, End::Finished, 90));
    facts
}

#[test]
fn a_model_learns_of_devices_only_when_it_needs_them() {
    let mut app = started();
    assert_eq!(facts(&mut app, "is the heater on"), "", "no device");
    let mut app = at_home();
    let large = facts(&mut app, "tell me a joke");
    assert!(large.contains("switch_device") && large.contains("\"garden light\""));
    app.model(ModelEvent::By(None));
    assert_eq!(facts(&mut app, "tell me a joke"), "");
    let small = facts(&mut app, "is the heater on");
    assert!(small.contains("read_device") && small.contains("\"heater\""));
    assert!(!small.contains("garden light"), "only what the user named");
}

#[test]
fn the_list_opens_by_an_order_and_leads_back() {
    let mut app = started();
    enter(&mut app, "show devices");
    assert_eq!(app.view, View::Setup, "the parts of this PC");
    let mut app = at_home();
    enter(&mut app, "show devices");
    assert_eq!(app.view, View::Devices);
    press(&mut app, keys::A);
    assert!(app.editor.is_blank(), "it searches in the list");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);

    let show = r#"{"name": "show_devices", "arguments": {}}"#;
    exchange(&mut app, "Open the cellar", show, End::Finished);
    assert_eq!(app.view, View::Devices);
    app.act(Action::Open(evolos_setup::Section::Network));
    app.show_devices("");
    app.change_device(Change::Close);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn a_sentence_starts_a_unit() {
    for text in ["Start a unit", "start a new unit.", "show my unit"] {
        let mut app = started();
        enter(&mut app, text);
        assert_eq!(app.view, View::Devices, "{text}");
    }
    assert_eq!(evolos_actions::job_wish("start a unit test"), None);
}

/// Whoever wrote a sentence was on no button, so the Tab key begins with the list afterwards.
#[test]
fn the_keyboard_begins_anew_after_a_unit_was_started() {
    let mut app = started();
    app.devices_connected();
    enter(&mut app, "start a unit");
    write(&mut app, "home");
    press(&mut app, keys::ENTER);
    let start = Effect::Devices(DevicesRequest::StartUnit("home".into()));
    assert!(app.take_effects().contains(&start));
    let me = ManagerInfo {
        key: PublicKey([9; 32]),
        name: "".into(),
        is_active: true,
        is_me: true,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: true,
        can_run_automation: false,
    };
    app.device(DevicesEvent::Unit(Some(UnitInfo {
        name: "home".into(),
        managers: vec![me],
    })));
    let is_open =
        |app: &mut App| crate::arriving::tests::texts(app).contains("Let another EvolOS join");
    assert!(!is_open(&mut app), "the name is saved");
    for _ in ["Wi-Fi", "The unit"] {
        press(&mut app, keys::TAB);
    }
    press(&mut app, keys::ENTER);
    assert!(is_open(&mut app));
}

#[test]
fn a_sentence_looks_for_units_to_join() {
    for text in ["Join a unit", "find units."] {
        let mut app = started();
        enter(&mut app, text);
        assert_eq!(app.view, View::Devices, "{text}");
        assert_eq!(app.devices.take_effects(), [DevicesRequest::FindUnits]);
    }
}

#[test]
fn a_sentence_asks_to_take_over() {
    for text in ["Take over the devices", "take over the unit."] {
        let mut app = started();
        enter(&mut app, text);
        assert_eq!(app.view, View::Devices, "{text}");
        assert_eq!(app.devices.take_effects(), [], "only a person can agree");
    }
}

#[test]
fn a_sentence_opens_the_page_for_new_firmware() {
    let app = at_home();
    let name = app.devices.functions().next().unwrap().device_name;
    let texts = [
        format!("Update {name}"),
        format!("install firmware on {name}"),
    ];
    for text in texts {
        let mut app = at_home();
        enter(&mut app, &text);
        assert_eq!(app.view, View::Devices, "{text}");
        app.devices.set_shown(true);
        let effects = app.devices.take_effects();
        let is_only_open = matches!(effects[..], [DevicesRequest::Watch(Some(_))]);
        assert!(is_only_open, "a person has to agree: {effects:?}");
    }
    assert!(!app.asks_to_update("update my text"));
}

/// Only its dialog opens, and a person changes or removes it there.
#[test]
fn a_connection_opens_by_its_own_name() {
    let mut app = at_home();
    let mut called = |name: &str| {
        let answer = format!(
            r#"{{"name": "choose", "arguments": {{"what": "change_connection", "name": "{name}"}}}}"#
        );
        app.show(View::Chat);
        exchange(&mut app, "Please do that", &answer, End::Finished);
        let changes =
            |one: &Effect| matches!(one, Effect::Devices(DevicesRequest::Describe { .. }));
        assert!(!app.take_effects().iter().any(changes));
        (app.view, self::answer(&app).to_string())
    };
    let (view, said) = called("heater");
    assert_eq!(
        (view, &*said),
        (View::Devices, "Here you change or remove Balcony: heater.")
    );
    let (view, said) = called("fan");
    assert!(
        view == View::Chat && said.contains("Balcony: fan, Cellar: fan"),
        "{said}"
    );
}

/// A model can take the sensor for the whole device. The words of the person decide.
#[test]
fn who_removes_a_switch_does_not_lose_the_device() {
    for (asked, said) in [
        (
            "Remove the heater from the balcony device",
            "change or remove Balcony: heater.",
        ),
        (
            "Remove the garden light of the balcony",
            "change or remove Balcony: garden light.",
        ),
        (
            "Remove the balcony device",
            "asks you before it removes Balcony.",
        ),
    ] {
        let mut app = at_home();
        let call =
            r#"{"name": "choose", "arguments": {"what": "remove_device", "name": "balcony"}}"#;
        exchange(&mut app, asked, call, End::Finished);
        assert!(answer(&app).contains(said), "{asked}: {}", answer(&app));
    }
}

/// The balcony is also "outside".
fn outside() -> App {
    let mut app = at_home();
    let tags = evolos_protocol::read_tags("Also: outside").unwrap();
    let info = DeviceInfo {
        tags,
        ..info(BALCONY, "Balcony")
    };
    add_this(&mut app, info, &[("fan", Harm::Harmless)]);
    app.take_effects();
    app
}

#[test]
fn a_second_name_says_which_device() {
    let mut app = outside();
    app.editor.set("Turn on the fan outside");
    app.act(Action::Send);
    let sent = switched(&mut app);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].1, &*sent[0].2, sent[0].3), (BALCONY, "fan", true));
    assert!(app.hint.as_ref().is_none_or(|hint| !hint.1));
}

#[test]
fn a_sentence_opens_the_tags_with_the_second_name() {
    let mut app = at_home();
    app.editor.set("When I say downstairs, I mean the cellar");
    app.act(Action::Send);
    assert!(app.view == View::Devices);
    assert!(app.editor.text().is_empty());
    app.devices.act(Change::SaveTags);
    let wishes = app.devices.take_effects();
    let tags = evolos_protocol::read_tags("Also: downstairs").unwrap();
    let device = CELLAR;
    assert!(wishes.contains(&DevicesRequest::Tag { device, tags }));

    // A name that is taken already stays in the line, so that somebody can change it.
    let mut app = outside();
    app.editor.set("When I say outside, I mean the cellar");
    app.act(Action::Send);
    let (hint, is_warning) = app.hint.clone().unwrap();
    assert!(
        is_warning && hint.contains("already means Balcony"),
        "{hint}"
    );
    assert!(!app.editor.text().is_empty());
}
