use super::*;
use crate::{
    app::{Effect, View, tests::*},
    automation::{
        alert_tests::{at_rest, warms},
        group_tests,
        tests::{asked, pass, texts},
    },
    drivers::tests as drivers,
    unlock::Unlock,
    wish::tests::online,
};
use evolos_actions::Call;
use evolos_automation_view::Action as ThingChange;
use evolos_protocol::{
    Addressing, AnalysisEvent, AnalysisState, AnalysisStep, AutomationEvent, AutomationRequest,
    Choice, DeviceIds, DevicesEvent, DevicesRequest, End, ForDevices, FromView, Joining, KeysEvent,
    KeysState, NetworkCard, PcOrder, RemoteAnswer, RemoteChoice, RemoteEnd, RemoteQuestion,
    RemoteSession, RemoteWish, Safety, Sensor, SettingsEvent, Step, SystemPart, ThingId, ToManager,
    Watched, WifiEvent, WifiState,
};
use evolos_setup::{Action as SetupChange, Marked, Section};
use std::{string::String, time::Duration, vec, vec::Vec};

/// The study operates this computer, with this layout on its keyboard.
fn operates(app: &mut App, layout: &str, end: Option<RemoteEnd>) {
    app.device(DevicesEvent::Session(RemoteSession {
        with: "Study".into(),
        what: What::Operate,
        layout: layout.into(),
        end,
    }));
}

fn connected() -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.setup.network = vec![online()];
    app.devices_connected();
    app.device(crate::afar::tests::unit());
    app
}

fn operated() -> App {
    let mut app = connected();
    operates(&mut app, "us", None);
    app
}

/// The button for a new chat asks whether to forget this one.
fn with_chat() -> App {
    let mut app = operated();
    exchange(&mut app, "hello", "hi", End::Finished);
    app.take_effects();
    app
}

/// The picture is on the way to the other computer. No time passes.
fn seen(app: &mut App) -> u64 {
    app.view();
    app.scene_now().number
}

fn far(app: &mut App, scene: u64, moved: bool, hand: Hand) -> Option<Missed> {
    app.window(WindowEvent::Far {
        count: 3,
        scene,
        moved,
        hand,
    });
    let Some(WindowRequest::Took { count: 3, missed }) = app.take_took() else {
        panic!("no answer to {hand:?}");
    };
    assert_eq!(app.take_took(), None, "one answer");
    missed
}

fn point(app: &mut App, scene: u64, (x, y): (i32, i32), pressed: bool) -> Option<Missed> {
    let (x, y) = (x as u32, y as u32);
    far(app, scene, false, Hand::Pointer { x, y, pressed })
}

fn click_at(app: &mut App, scene: u64, place: (i32, i32)) -> Option<Missed> {
    let missed = point(app, scene, place, true);
    let after = point(app, scene, place, false);
    assert!(missed.is_none() || after.is_none(), "it is said once");
    missed.or(after)
}

/// In the picture that the program has now.
fn place_of(app: &mut App, action: Action) -> (i32, i32) {
    app.view();
    let hit = app.hits.iter().rfind(|hit| hit.1 == action);
    let area = hit.unwrap_or_else(|| panic!("{action:?} is not there")).0;
    (area.x + area.width / 2, area.y + area.height / 2)
}

fn click_far(app: &mut App, action: Action) -> Option<Missed> {
    let place = place_of(app, action);
    let scene = seen(app);
    click_at(app, scene, place)
}

fn key_of(usage: u8) -> Key {
    Key {
        usage,
        ..Key::default()
    }
}

fn press_far(app: &mut App, scene: u64, usage: u8) -> Option<Missed> {
    far(app, scene, false, Hand::Key(key_of(usage)))
}

fn all_text(app: &mut App) -> String {
    let all = texts(app).join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

const AIMED: [u8; 9] = [
    keys::ENTER,
    keys::KEYPAD_ENTER,
    keys::SPACE,
    keys::ESCAPE,
    keys::TAB,
    keys::LEFT,
    keys::RIGHT,
    keys::UP,
    keys::DOWN,
];

/// The person clicks everywhere and presses each key that answers something, for a picture
/// from before the question came.
#[track_caller]
fn assert_nothing_answers(app: &mut App, before: u64, name: &str) {
    let scene = seen(app);
    assert_ne!(scene, before, "{name} has no scene of its own");
    let outline = app.outline_now();
    app.take_effects();
    let mut count = 0;
    for place in app.spots().places() {
        if app.scene_seen.spot(before, place) == Some(app.spots().at(place)) {
            continue;
        }
        let missed = click_at(app, before, place);
        assert_eq!(missed, Some(Missed::Click), "{name} at {place:?}");
        count += 1;
    }
    assert!(count > 0, "{name} has no button");
    for usage in AIMED {
        // For a passphrase or in a text field, it only writes.
        if usage == keys::SPACE && app.is_space_a_letter() {
            continue;
        }
        let missed = press_far(app, before, usage);
        assert_eq!(missed, Some(Missed::Key), "{name}: {usage}");
    }
    assert_eq!(app.outline_now(), outline, "{name} is still open");
    assert_eq!(app.take_effects(), [], "{name}");
}

type Change = fn(&mut App);
/// Its name, everything before it, and what opens it.
type Way = (&'static str, fn() -> App, Change);

/// Each one once. A new question has to get a place here, and a way to open it below.
fn after(question: Option<Question>) -> Option<Question> {
    Some(match question {
        None => Question::Power,
        Some(Question::Power) => Question::NewChat,
        Some(Question::NewChat) => Question::Call(Call::ShutDown),
        Some(Question::Call(_)) => Question::Share,
        Some(Question::Share) => Question::SignIn,
        Some(Question::SignIn) => Question::Sites,
        Some(Question::Sites) => Question::Automation,
        Some(Question::Automation) => Question::Group,
        Some(Question::Group) => Question::Remote,
        Some(Question::Remote) => Question::Stopped,
        Some(Question::Stopped) => Question::Device,
        Some(Question::Device) => Question::Part(SystemPart::Music),
        Some(Question::Part(_)) => return None,
    })
}

fn with_new_view() -> App {
    let mut app = operated();
    app.sharing_connected();
    write(&mut app, "i need a flibber\n");
    let view = r#"{"plan":"p","title":"Thing","content":[{"text":"one"}]}"#;
    app.model(text(0, view));
    app.model(done(0, End::Finished, 90));
    app.view();
    app
}

fn wants(app: &mut App, number: u32, wish: RemoteWish) {
    app.device(DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
        number,
        from: "Kitchen".into(),
        wish,
        seconds: Some(60),
    })));
    app.tick(app.now);
}

/// Its two things can do harm, so switching it needs a yes.
fn at_a_group() -> App {
    let mut app = group_tests::with(&["heater", "pump"]);
    operates(&mut app, "us", None);
    app
}

/// Everything before the question, and what opens it.
fn way_to(question: Question) -> (App, Change) {
    match question {
        Question::Power => (operated(), |app| app.act(Action::Power)),
        Question::NewChat => (with_chat(), |app| app.act(Action::NewChat)),
        Question::Call(_) => (operated(), |app| {
            app.change(SetupChange::Run(Call::ShutDown));
        }),
        Question::Share => (with_new_view(), |app| app.act(Action::BackToChat)),
        Question::SignIn => {
            let mut app = with_new_view();
            app.act(Action::BackToChat);
            (app, |app| app.act(Action::Share))
        }
        Question::Sites => {
            let mut app = operated();
            app.editor.set("example.com");
            (app, |app| app.act(Action::Send))
        }
        Question::Automation => {
            let mut app = at_rest(Action::OpenAutomation);
            operates(&mut app, "us", None);
            (app, |app| {
                app.change_thing(ThingChange::Switch(1, true));
                app.take_effects();
                let thing = crate::automation::tests::question(5, "heater", true);
                app.device(DevicesEvent::Question(Some(thing)));
                app.tick(app.now);
            })
        }
        Question::Device => {
            let mut app = operated();
            crate::arriving::tests::tell_keys(&mut app, &["Home"], KeysState::Open);
            (app, |app| {
                let met = crate::arriving::tests::thermometer(1);
                app.device(DevicesEvent::Met(Box::new(met)));
                app.tick(app.now);
            })
        }
        Question::Part(_) => {
            let mut app = operated();
            app.settings(SettingsEvent::AllSent);
            app.take_effects();
            app.show(View::Chat);
            (app, |app| app.act(Action::OpenMusic))
        }
        Question::Group => (at_a_group(), |app| {
            app.change_thing(ThingChange::SwitchGroup(group_tests::GARDEN, true));
        }),
        Question::Remote => (operated(), |app| {
            wants(app, 7, RemoteWish::Order(PcOrder::Restart));
        }),
        Question::Stopped => {
            let mut app = operated();
            app.device(DevicesEvent::Remote {
                choice: RemoteChoice::new(Choice::Always, Choice::Always),
                was_asked: true,
                can_save: true,
            });
            (app, |app| {
                // Somebody here stops it, and it comes back at once.
                operates(app, "us", Some(RemoteEnd::StoppedThere));
                app.tick(app.now);
            })
        }
    }
}

#[test]
fn no_question_of_the_chat_is_answered_by_what_was_there_before() {
    let mut question = None;
    while let Some(next) = after(question) {
        let (mut app, open) = way_to(next);
        app.view();
        let before = seen(&mut app);
        open(&mut app);
        assert_eq!(app.question, Some(next));
        if next == Question::Stopped {
            // Nobody operates this computer then, so nothing from afar counts.
            app.window(WindowEvent::Far {
                count: 3,
                scene: before,
                moved: false,
                hand: Hand::Key(key_of(keys::ENTER)),
            });
            assert_eq!(app.question, Some(next));
        } else {
            assert_nothing_answers(&mut app, before, &std::format!("{next:?}"));
        }
        question = Some(next);
    }
}

#[test]
fn no_question_of_a_view_is_answered_by_what_was_there_before() {
    let ways: [Way; 8] = [
        (
            "devices, by a person",
            || at(Action::OpenDevices),
            |app| app.change_device(DeviceAction::AskAccess),
        ),
        (
            "devices, by itself",
            || {
                let mut app = connected();
                app.device(DevicesEvent::Unit(None));
                app.act(Action::OpenDevices);
                app.device(DevicesEvent::UnitFound {
                    id: [1; 16],
                    name: "Home".into(),
                });
                app.change_device(DeviceAction::FindUnits);
                app.device(DevicesEvent::UnitFound {
                    id: [1; 16],
                    name: "Home".into(),
                });
                app.change_device(DeviceAction::Join(0));
                operates(&mut app, "us", None);
                app
            },
            |app| app.device(DevicesEvent::Joining(Joining::Digits(123_456))),
        ),
        (
            "setup",
            || {
                let mut app = operated();
                app.open(Section::Network);
                app
            },
            |app| app.change(SetupChange::RemoveDriver(DeviceIds::default())),
        ),
        (
            "automation",
            || {
                let mut app = at(Action::OpenAutomation);
                crate::automation::tests::to_things(&mut app);
                app
            },
            new_sensor,
        ),
        ("workshop", in_workshop, |app| {
            drivers::go_to(app, Step::Question, &drivers::device(1, 1));
        }),
        ("analysis", in_analysis, |app| {
            analysis(app, AnalysisStep::Task);
        }),
        (
            "unlock",
            || {
                let mut app = operated();
                app.unlock = Unlock::waiting();
                app.setup.keys(KeysEvent::State(KeysState::Unknown));
                app.tick(app.now);
                app
            },
            |app| {
                app.setup.keys(KeysEvent::State(KeysState::Locked));
                app.tick(app.now);
            },
        ),
        (
            "alert",
            || {
                let mut app = at_rest(Action::OpenChat);
                operates(&mut app, "us", None);
                app
            },
            warms,
        ),
    ];
    for (name, prepare, open) in ways {
        let mut app = prepare();
        let before = seen(&mut app);
        open(&mut app);
        assert_nothing_answers(&mut app, before, name);
    }
}

fn at(view: Action) -> App {
    let mut app = operated();
    app.device(DevicesEvent::Remote {
        choice: RemoteChoice::new(Choice::Ask, Choice::Ask),
        was_asked: true,
        can_save: true,
    });
    app.automation_connected();
    app.act(view);
    app
}

fn new_sensor(app: &mut App) {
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
}

fn in_workshop() -> App {
    let mut app = operated();
    drivers::go_to(&mut app, Step::Trying, &drivers::device(1, 1));
    app.show(View::Workshop);
    app
}

fn analysis(app: &mut App, step: AnalysisStep) {
    app.analysis(AnalysisEvent::State(AnalysisState {
        step,
        name: "Gateway".into(),
        ..AnalysisState::default()
    }));
}

fn in_analysis() -> App {
    let mut app = operated();
    app.show(View::Analysis);
    analysis(&mut app, AnalysisStep::Thinking);
    app
}

/// The card is new. For somebody at another computer it is not: that one counts the time.
#[test]
fn a_card_that_the_person_has_seen_can_be_answered_at_once() {
    for (action, answer) in [
        (Action::Cancel, RemoteAnswer::No),
        (Action::Agree, RemoteAnswer::Yes),
    ] {
        let mut app = operated();
        wants(&mut app, 7, RemoteWish::Order(PcOrder::Restart));
        app.take_effects();
        assert_eq!(click_far(&mut app, action), None);
        let request = DevicesRequest::AnswerRemote { number: 7, answer };
        let is_answered = app.take_effects().contains(&Effect::Devices(request));
        assert_eq!(is_answered, action == Action::Cancel);
        assert_eq!(app.question.is_none(), action == Action::Cancel);
    }
    let mut app = asked();
    operates(&mut app, "us", None);
    assert_eq!(click_far(&mut app, Action::Agree), None);
    assert_eq!(app.question, None);
}

#[test]
fn a_click_that_opens_a_card_never_answers_it_in_the_same_round() {
    let mut app = with_chat();
    let new = place_of(&mut app, Action::NewChat);
    let before = seen(&mut app);
    // Nothing is drawn in between.
    assert_eq!(click_at(&mut app, before, new), None);
    assert_eq!(app.question, Some(Question::NewChat));
    app.take_effects();
    let place = place_of(&mut app, Action::ForgetChat);
    assert_eq!(click_at(&mut app, before, place), Some(Missed::Click));
    assert_eq!(press_far(&mut app, before, keys::ENTER), Some(Missed::Key));
    assert_eq!(app.question, Some(Question::NewChat));
    assert_eq!(app.take_effects(), []);
}

/// The yes counts for the things that the person saw, also if they are far away.
#[test]
fn a_yes_for_a_group_needs_the_card_as_it_is_now() {
    let mut app = at_a_group();
    let switch = |on| ThingChange::SwitchGroup(group_tests::GARDEN, on);
    app.change_thing(switch(true));
    let place = place_of(&mut app, Action::Agree);
    let before = seen(&mut app);
    // Somebody here wants something else meanwhile. The button is at the same place.
    app.act(Action::Cancel);
    group_tests::told_group(&mut app, &["heater", "siren"]);
    app.change_thing(switch(true));
    app.take_effects();
    assert_eq!(app.question, Some(Question::Group));
    assert_eq!(click_at(&mut app, before, place), Some(Missed::Click));
    assert_eq!(app.question, Some(Question::Group));
    assert_eq!(app.take_effects(), []);

    assert_eq!(click_far(&mut app, Action::Agree), None);
    assert_eq!(app.question, None);
    assert_eq!(group_tests::wishes(&mut app).len(), 1, "one at a time");
}

#[test]
fn a_restart_from_far_away_says_so_in_every_way() {
    let restarts = |app: &mut App| {
        let mut effects = app.take_effects();
        effects.retain(|effect| matches!(effect, Effect::Manager(_)));
        effects
    };
    let afar = [Effect::Manager(ToManager::RestartFromAfar)];
    let here = [Effect::Manager(ToManager::Restart)];
    let run = Action::Run(Call::Restart);

    // Written here, and somebody else is there too.
    let mut app = operated();
    enter(&mut app, "restart");
    click(&mut app, run);
    assert_eq!(restarts(&mut app), here);

    let mut app = operated();
    let scene = seen(&mut app);
    for letter in "restart".bytes() {
        assert_eq!(press_far(&mut app, scene, keys::A + letter - b'a'), None);
    }
    let scene = seen(&mut app);
    assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
    assert_eq!(app.question, Some(Question::Power));
    assert_eq!(click_far(&mut app, run), None);
    assert_eq!(restarts(&mut app), afar);

    // The model proposed it.
    let mut app = operated();
    let restart = r#"{"name": "restart", "arguments": {}}"#;
    exchange(&mut app, "Can you reboot?", restart, End::Finished);
    assert_eq!(app.question, Some(Question::Call(Call::Restart)));
    assert_eq!(click_far(&mut app, run), None);
    assert_eq!(restarts(&mut app), afar);

    // In Setup, and after an installation.
    let mut app = operated();
    app.open(Section::Power);
    seen(&mut app);
    app.change(SetupChange::Run(Call::Restart));
    assert_eq!(click_far(&mut app, run), None);
    assert_eq!(restarts(&mut app), afar);
}

/// Where a list had one thing, there can be another one now.
#[test]
fn a_button_for_something_else_at_the_same_place_does_nothing() {
    let mut app = operated();
    app.open(Section::Hardware);
    let scene = seen(&mut app);
    let spots = app.spots();
    let place = spots.places()[0];
    let began = app.scene_seen.spot(scene, place).expect("known");
    assert!(matches!(began, Spot::Button(_)));
    assert_eq!(app.scene_seen.spot(scene + 1000, place), None);
    assert_eq!(click_at(&mut app, scene + 1000, place), Some(Missed::Click));
    assert_eq!(app.take_took(), None);
}

#[test]
fn one_refused_press_takes_everything_until_the_button_is_up() {
    let mut app = with_chat();
    let place = place_of(&mut app, Action::NewChat);
    let scene = seen(&mut app);
    assert_eq!(point(&mut app, 0, place, true), Some(Missed::Click));
    // It comes again every half a second, now with the right scene.
    for _ in 0..3 {
        assert_eq!(point(&mut app, scene, place, true), None);
    }
    assert_eq!(point(&mut app, scene, place, false), None);
    assert_eq!(app.question, None);
    assert_eq!(click_at(&mut app, scene, place), None);
    assert_eq!(app.question, Some(Question::NewChat));
}

#[test]
fn after_letting_go_nothing_happens_until_the_button_was_up() {
    let mut app = with_chat();
    let place = place_of(&mut app, Action::NewChat);
    let scene = seen(&mut app);
    assert_eq!(point(&mut app, scene, place, true), None);
    assert_eq!(far(&mut app, scene, false, Hand::LetGo), None);
    assert_eq!(point(&mut app, scene, place, true), None);
    assert_eq!(point(&mut app, scene, place, false), None);
    assert_eq!(app.question, None);
    assert_eq!(click_at(&mut app, scene, place), None);
    assert_eq!(app.question, Some(Question::NewChat));
}

#[test]
fn a_hand_here_lets_go_of_the_other_one() {
    let mut app = with_chat();
    let place = place_of(&mut app, Action::NewChat);
    let scene = seen(&mut app);
    assert_eq!(point(&mut app, scene, place, true), None);
    app.window(WindowEvent::Pointer {
        x: place.0 as u32,
        y: place.1 as u32,
        pressed: false,
    });
    assert_eq!(app.question, None);
    assert_eq!(point(&mut app, scene, place, false), None);
    assert_eq!(app.question, None);
}

#[test]
fn a_card_that_comes_during_a_click_ends_it() {
    let mut app = with_chat();
    let place = place_of(&mut app, Action::NewChat);
    let scene = seen(&mut app);
    assert_eq!(point(&mut app, scene, place, true), None);
    wants(&mut app, 7, RemoteWish::Order(PcOrder::Restart));
    assert_eq!(point(&mut app, scene, place, false), Some(Missed::Click));
    assert_eq!(app.question, Some(Question::Remote));
}

/// The way out of the session, and the own one is no stop by somebody here.
#[test]
fn the_x_in_the_bar_closes_from_afar_without_a_stop() {
    let mut app = operated();
    let scene = seen(&mut app);
    let (area, _) = app.mark_in_bar().expect("a bar");
    let place = (area.x + 5, area.y + 5);
    app.take_effects();
    assert_eq!(click_at(&mut app, scene, place), None);
    let close = Effect::Devices(DevicesRequest::CloseFromAfar);
    assert_eq!(app.take_effects(), [close]);
}

#[test]
fn letters_always_count_and_have_the_layout_of_who_writes() {
    const Y: u8 = keys::A + 24;
    const Z: u8 = keys::A + 25;
    const TWO: u8 = keys::A + 27;
    const Q: u8 = keys::A + 16;
    const MINUS: u8 = 0x2D;
    let typed = |app: &mut App, usage, shift, alt_graph| {
        let key = Key {
            shift,
            alt_graph,
            ..key_of(usage)
        };
        assert_eq!(far(app, 0, true, Hand::Key(key)), None, "no scene matters");
    };
    for (layout, here, expected) in [
        ("german", Layout::Us, "zyß@"),
        ("us", Layout::German, "yz-q"),
        // A later version there. The one of this computer counts.
        ("dvorak", Layout::German, "zyß@"),
    ] {
        let mut app = connected();
        app.setup.layout = here;
        operates(&mut app, layout, None);
        for (usage, alt_graph) in [(Y, false), (Z, false), (MINUS, false), (Q, true)] {
            typed(&mut app, usage, false, alt_graph);
        }
        assert_eq!(app.editor.text(), expected, "{layout}");
        app.editor.set("");
        app.window(WindowEvent::Key(key_of(Y)));
        let own = match here {
            Layout::Us => "y",
            Layout::German => "z",
        };
        assert_eq!(app.editor.text(), own, "the keyboard here stays as it is");
    }
    let mut app = connected();
    operates(&mut app, "us", None);
    typed(&mut app, TWO, true, false);
    assert_eq!(app.editor.text(), "@");
}

#[test]
fn a_space_writes_while_the_picture_is_old() {
    let mut app = operated();
    for usage in [keys::A, keys::SPACE, keys::A] {
        assert_eq!(press_far(&mut app, 0, usage), None);
    }
    assert_eq!(app.editor.text(), "a a");
    app.act(Action::Power);
    seen(&mut app);
    assert_eq!(press_far(&mut app, 0, keys::SPACE), Some(Missed::Key));
}

/// The program moved the focus, so Enter would press something else than the person means.
#[test]
fn enter_needs_the_focus_that_the_person_chose() {
    let mut app = operated();
    app.act(Action::Power);
    let mut scene = seen(&mut app);
    for _ in 0..2 {
        assert_eq!(press_far(&mut app, scene, keys::TAB), None);
    }
    let chosen = app.focus;
    assert_eq!(chosen, Some(Action::Run(Call::Restart)));
    app.focus = Some(Action::Run(Call::ShutDown));
    assert_ne!(app.focus, chosen);
    app.take_effects();
    scene = seen(&mut app);
    assert_eq!(press_far(&mut app, scene, keys::ENTER), Some(Missed::Key));
    assert_eq!(app.take_effects(), []);
    // Now the person has seen where it is.
    assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
    let off = Effect::Manager(ToManager::ShutDown);
    assert!(app.take_effects().contains(&off));
}

/// Such a key moves no focus, and the person who presses it has not seen the new one.
#[test]
fn a_key_that_chooses_nothing_does_not_take_over_a_focus_that_has_moved() {
    for is_far in [true, false] {
        let mut app = operated();
        app.act(Action::Power);
        let mut scene = seen(&mut app);
        for _ in 0..2 {
            assert_eq!(press_far(&mut app, scene, keys::TAB), None);
        }
        assert_eq!(app.focus, Some(Action::Run(Call::Restart)));
        scene = seen(&mut app);
        app.focus = Some(Action::Run(Call::ShutDown));
        for usage in [keys::PAGE_DOWN, keys::A, keys::HOME] {
            if is_far {
                assert_eq!(press_far(&mut app, scene, usage), None);
            } else {
                press(&mut app, usage);
            }
        }
        app.take_effects();
        let missed = press_far(&mut app, scene, keys::ENTER);
        assert_eq!(missed, Some(Missed::Key), "{is_far}");
        assert_eq!(app.take_effects(), []);
    }
}

/// The page is done with the Tab, so it leads to the first button around it.
#[test]
fn a_tab_that_leaves_a_page_chooses_what_comes_after_it() {
    for back in [false, true] {
        let mut app = crate::web::tests::with_page();
        operates(&mut app, "us", None);
        let tab = Key {
            shift: back,
            ..key_of(keys::TAB)
        };
        let scene = seen(&mut app);
        assert_eq!(far(&mut app, scene, false, Hand::Key(tab)), None);
        assert_eq!(app.focus, None);
        app.view_event(0, FromView::Unused(tab));
        assert!(app.focus.is_some());
        let scene = seen(&mut app);
        assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
    }
}

/// The person is asked for the key once, and not once by each program.
#[test]
fn a_switch_that_turned_wants_only_one_more_key() {
    let mut app = at_rest(Action::OpenAutomation);
    operates(&mut app, "us", None);
    let switch = |on| Some(ThingChange::Switch(1, on));
    let mut scene = seen(&mut app);
    let mut presses = 0;
    while app.automation.focus() != switch(true) {
        presses += 1;
        assert!(presses < 50, "Tab never comes to the switch");
        assert_eq!(press_far(&mut app, scene, keys::TAB), None);
        scene = seen(&mut app);
    }
    // Somebody else switches it on.
    let mut heater = crate::automation::tests::thing("heater");
    heater.reported = Some(true);
    app.automation(AutomationEvent::Thing(heater));
    app.take_effects();
    let wants_off = |app: &mut App| {
        let is_off = |effect: &Effect| {
            matches!(
                effect,
                Effect::Automation(AutomationRequest::Switch { on: false, .. })
            )
        };
        app.take_effects().iter().any(is_off)
    };
    let scene = seen(&mut app);
    assert_eq!(app.automation.focus(), switch(false));
    assert_eq!(press_far(&mut app, scene, keys::ENTER), Some(Missed::Key));
    assert!(!wants_off(&mut app));
    let scene = seen(&mut app);
    assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
    assert!(wants_off(&mut app), "it was seen, and pressed again");
}

#[test]
fn only_somebody_here_lets_others_in_or_allows_more() {
    let sentence = "Only somebody who sits at this computer can agree to this.";
    let allowed = |app: &mut App| {
        let mut effects = app.take_effects();
        effects.retain(|effect| {
            matches!(
                effect,
                Effect::Devices(DevicesRequest::AllowRemote(_) | DevicesRequest::SameDigits)
            )
        });
        effects
    };
    // With the mouse and with the keyboard.
    for with_mouse in [true, false] {
        let mut app = operated();
        wants(&mut app, 7, RemoteWish::Session(What::Operate));
        app.take_effects();
        assert!(!all_text(&mut app).contains(sentence));
        if with_mouse {
            assert_eq!(click_far(&mut app, Action::Agree), None);
        } else {
            let scene = seen(&mut app);
            let mut presses = 0;
            while app.focus != Some(Action::Agree) {
                presses += 1;
                assert!(presses < 50, "Tab never comes to the button");
                assert_eq!(press_far(&mut app, scene, keys::TAB), None);
            }
            let scene = seen(&mut app);
            assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
        }
        assert_eq!(app.question, Some(Question::Remote));
        assert_eq!(app.take_effects(), []);
        assert!(all_text(&mut app).contains(sentence));
        // Somebody here agrees, after the card was there for a while.
        pass(&mut app, 0);
        pass(&mut app, 500);
        click(&mut app, Action::Agree);
        let answer = RemoteAnswer::Yes;
        let yes = DevicesRequest::AnswerRemote { number: 7, answer };
        assert!(app.take_effects().contains(&Effect::Devices(yes)));
    }

    let choose = |see, operate, is_far| {
        let mut app = at(Action::OpenDevices);
        app.change_device(DeviceAction::AskAccess);
        app.change_device(DeviceAction::Allowed(What::See, see));
        app.change_device(DeviceAction::Allowed(What::Operate, operate));
        app.take_effects();
        app.hands.is_far = is_far;
        app.change_device(DeviceAction::Save);
        app.hands.is_far = false;
        let is_said = all_text(&mut app).contains(sentence);
        (allowed(&mut app).len(), is_said)
    };
    use Choice::{Always, Ask, Never};
    assert_eq!(choose(Always, Ask, true), (0, true));
    assert_eq!(choose(Always, Ask, false), (1, false));
    assert_eq!(choose(Ask, Never, true), (1, false), "less works");

    for is_far in [true, false] {
        let mut app = operated();
        app.act(Action::OpenDevices);
        app.change_device(DeviceAction::AskAllow);
        app.hands.is_far = is_far;
        let waits = app.waits_for_a_hand(Deed::Devices(DeviceAction::SameDigits));
        app.hands.is_far = false;
        assert_eq!(waits, is_far);
        assert!(!app.needs_a_hand(Deed::Devices(DeviceAction::Cancel)));
    }
}

/// With nobody here, that would be a surprise.
#[test]
fn whoever_operates_this_computer_hears_what_ends_the_way_to_it() {
    let sizes = [(1280, 800), (400, 480), (320, 200)];
    let off = "After it is shut down, nobody can reach this computer from elsewhere";
    let away = "After a restart, nobody can reach it from elsewhere";
    let network = "If this network does not work, nobody can reach this computer";
    let address = Call::SetAddress(Addressing::Automatic);
    let all = [off, away, network];
    for (question, has_wifi, expected) in [
        (Question::Power, false, vec![off]),
        (Question::Power, true, vec![off, away]),
        (Question::Call(Call::ShutDown), true, vec![off]),
        (Question::Call(Call::Restart), true, vec![away]),
        (Question::Call(Call::Restart), false, vec![]),
        (Question::Call(address), true, vec![network]),
        (Question::NewChat, true, vec![]),
    ] {
        let mut app = operated();
        if has_wifi {
            app.setup.network[0].card = Some(NetworkCard {
                vendor: 1,
                device: 1,
                wireless: true,
                has_driver: true,
            });
            let state = WifiState::Joined {
                name: "Guests".into(),
                signal: -50,
                safety: Safety::Open,
                for_devices: ForDevices::Fits,
            };
            let looking = false;
            app.wifi(WifiEvent::State { state, looking });
        }
        app.question = Some(question);
        let shown = all_text(&mut app);
        for text in all {
            assert_eq!(shown.contains(text), expected.contains(&text), "{shown}");
        }
        for (width, height) in sizes {
            app.window(WindowEvent::Surface { width, height });
            assert!(is_shown(&mut app, Action::Cancel) || app.sharing.scroll.limit > 0);
        }
        operates(&mut app, "us", Some(RemoteEnd::Closed));
        let shown = all_text(&mut app);
        assert!(all.iter().all(|text| !shown.contains(text)), "{shown}");
    }
}

/// Somebody can come or go at the moment in which a person here wants to click. Where one
/// button was, there must not be another one that does the opposite.
#[test]
fn no_button_changes_places_when_somebody_comes_or_goes() {
    let shut_down = Action::Run(Call::ShutDown);
    let restart = Action::Run(Call::Restart);
    for (question, actions) in [
        (Question::Power, vec![shut_down, restart, Action::Cancel]),
        (
            Question::Call(Call::ShutDown),
            vec![shut_down, Action::Cancel],
        ),
    ] {
        let mut app = operated();
        app.question = Some(question);
        let while_operated: Vec<_> = actions.iter().map(|it| place_of(&mut app, *it).0).collect();
        operates(&mut app, "us", Some(RemoteEnd::Closed));
        for (action, before) in actions.iter().zip(while_operated) {
            let now = place_of(&mut app, *action).0;
            assert!(now.abs_diff(before) <= 10, "{action:?}: {before} {now}");
        }
    }
}

/// With nobody there, somebody has to be able to open the keys after a restart.
#[test]
fn the_passphrase_can_be_written_from_afar() {
    let mut app = operated();
    app.keyboard = Some(false);
    app.unlock = Unlock::waiting();
    app.setup.keys(KeysEvent::State(KeysState::Locked));
    app.tick(app.now);
    assert!(!all_text(&mut app).contains("Connect a USB keyboard"));
    let scene = seen(&mut app);
    for usage in [keys::A, keys::SPACE, keys::A] {
        assert_eq!(press_far(&mut app, scene, usage), None);
    }
    app.take_effects();
    let scene = seen(&mut app);
    assert_eq!(press_far(&mut app, scene, keys::ENTER), None);
    let effects = app.take_effects();
    let is_sent = |effect: &Effect| matches!(effect, Effect::Setup(_));
    assert!(effects.iter().any(is_sent), "{effects:?}");
}

/// Its cell draws by itself, so the display says whether the picture moved.
#[test]
fn inside_a_view_the_picture_must_not_have_moved() {
    let (mut app, _) = crate::afar::tests::looking();
    operates(&mut app, "us", None);
    let scene = seen(&mut app);
    let area = app.open.last().expect("open").content.area;
    let place = (area.x + area.width / 2, area.y + area.height / 2);
    let (x, y) = (place.0 as u32, place.1 as u32);
    let press = |pressed| Hand::Pointer { x, y, pressed };
    assert_eq!(far(&mut app, scene, true, press(true)), Some(Missed::Click));
    assert_eq!(far(&mut app, scene, true, press(false)), None);
    assert_eq!(far(&mut app, scene, false, press(true)), None);
    assert_eq!(far(&mut app, scene, true, press(false)), None);
}

/// Else its cell would draw the next picture before the display has shown this one.
#[test]
fn looking_again_says_nothing_to_a_view() {
    let mut app = crate::web::tests::with_page();
    operates(&mut app, "us", None);
    let scene = seen(&mut app);
    app.take_effects();
    crate::hosted::tests::paint(&mut app, 0);
    app.take_effects();
    let place = place_of(&mut app, Action::BackToChat);
    crate::hosted::tests::paint(&mut app, 0);
    app.take_effects();
    assert_eq!(
        press_far(&mut app, scene + 100, keys::ENTER),
        Some(Missed::Key)
    );
    let shown = crate::hosted::tests::told(&app.take_effects(), 0);
    assert_eq!(shown, []);
    app.view();
    let shown = crate::hosted::tests::told(&app.take_effects(), 0);
    assert!(!shown.is_empty(), "the real picture says it");
    let _ = place;
}

/// A page gives the key back when it is done with it, and by then a card can be open.
#[test]
fn a_key_that_comes_back_later_means_only_what_it_did() {
    for (is_far, leaves) in [(true, false), (false, true)] {
        let mut app = crate::web::tests::with_page();
        operates(&mut app, "us", None);
        let scene = seen(&mut app);
        let escape = key_of(keys::ESCAPE);
        if is_far {
            assert_eq!(far(&mut app, scene, false, Hand::Key(escape)), None);
        } else {
            app.window(WindowEvent::Key(escape));
        }
        app.line.is_open = true;
        app.view_event(0, FromView::Unused(escape));
        assert_eq!(app.view == View::Chat, leaves, "{is_far}");
    }
}

#[test]
fn each_one_gets_an_answer_and_only_once() {
    let mut app = started();
    assert_eq!(app.take_took(), None);
    // The display lets go by itself with the last number.
    for hand in [Hand::Wheel(1), Hand::LetGo] {
        app.window(WindowEvent::Far {
            count: 7,
            scene: 0,
            moved: false,
            hand,
        });
    }
    let missed = None;
    let took = WindowRequest::Took { count: 7, missed };
    assert_eq!(app.take_took(), Some(took));
    assert_eq!(app.take_took(), Some(took));
    assert_eq!(app.take_took(), None);
}

#[test]
fn nothing_of_it_is_kept_while_nobody_operates_this_computer() {
    let mut app = operated();
    let scene = seen(&mut app);
    assert!(app.scene_seen.told(scene).is_some());
    operates(&mut app, "us", Some(RemoteEnd::Closed));
    seen(&mut app);
    assert!(app.scene_seen.told(scene).is_none());
}
