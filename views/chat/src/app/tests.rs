use super::*;
use crate::wish::tests::{online, time};
use evolos_actions::RemoteComputer;
use evolos_elements::paint::{Item, damage};
use evolos_protocol::{
    Addressing, Cloud, InstallProblem, Key, KeysEvent, KeysRequest, KeysState, ModelEvent,
    ModelsEvent, ModelsRequest, NetworkRequest, RemoteModel, Saving, SettingsRequest, SystemPart,
    WindowEvent, keys,
};
use evolos_setup::{clock, network};
use std::vec;

pub fn press(app: &mut App, usage: u8) {
    app.window(WindowEvent::Key(Key {
        usage,
        ..Key::default()
    }));
    app.view();
    for (at, stop) in app.stops.iter().enumerate() {
        let is_twice = app.stops[..at].iter().any(|one| one.action == stop.action);
        assert!(!is_twice, "the focus gets lost at {:?}", stop.action);
    }
}

pub fn write(app: &mut App, text: &str) {
    for letter in text.chars() {
        press(
            app,
            match letter {
                ' ' => keys::SPACE,
                '\n' => keys::ENTER,
                '0' => keys::A + 35,
                '1'..='9' => keys::A + 26 + (letter as u8 - b'1'),
                letter => keys::A + (letter as u8 - b'a'),
            },
        );
    }
}

pub fn click(app: &mut App, action: Action) {
    app.view();
    let area = app
        .hits
        .iter()
        .find(|hit| hit.1 == action)
        .expect("shown")
        .0;
    let (x, y) = (area.x + area.width / 2, area.y + area.height / 2);
    for pressed in [false, true, false] {
        app.window(WindowEvent::Pointer {
            x: x as u32,
            y: y as u32,
            pressed,
        });
    }
    app.view();
}

/// Everything but the requests to save, which have their own test.
pub fn caused(app: &mut App) -> Vec<Effect> {
    let mut effects = app.take_effects();
    effects.retain(|effect| !matches!(effect, Effect::Setup(Request::Settings(_))));
    effects
}

pub fn is_shown(app: &mut App, action: Action) -> bool {
    app.view();
    app.hits.iter().any(|hit| hit.1 == action)
}

pub(super) fn cell(name: &str, talks_to: &str) -> CellInfo {
    CellInfo {
        name: name.into(),
        state: CellState::Running,
        restarts: 0,
        rights: "none".into(),
        talks_to: talks_to.into(),
    }
}

pub fn ready(chat: u32) -> ModelEvent {
    ModelEvent::Ready {
        name: "Test".into(),
        chat,
        left: 100,
    }
}

pub fn text(chat: u32, text: &str) -> ModelEvent {
    ModelEvent::Text {
        chat,
        text: text.into(),
    }
}

pub fn done(chat: u32, end: End, left: u8) -> ModelEvent {
    ModelEvent::Done {
        chat,
        end,
        left,
        speed: Speed::default(),
    }
}

pub fn started() -> App {
    let mut app = App::new();
    app.window(WindowEvent::Surface {
        width: 1280,
        height: 800,
    });
    let cells = [
        cell("display", "chat"),
        cell("chat", "display, model"),
        cell("model", "chat"),
    ];
    for (index, cell) in cells.into_iter().enumerate() {
        let index = index as u8;
        app.manager(FromManager::Cell { index, cell });
    }
    app.model_connected();
    app.model(ready(0));
    app.view();
    app
}

pub fn say(chat: u32, text: &str) -> Effect {
    Effect::Model(ModelRequest::Say {
        chat,
        text: text.into(),
        last: true,
    })
}

#[test]
fn the_hardware_is_shown() {
    let mut app = started();
    write(&mut app, "show hardware\n");
    assert!(is_open(&app, Section::Hardware));
    assert_eq!(app.take_effects(), []);
    let empty = app.view();
    for part in [
        "EvolOS hardware report 1\n\nNo dri",
        "ver yet\nSound: Intel\n",
    ] {
        app.manager(FromManager::Hardware {
            text: part.into(),
            last: part.starts_with("ver"),
        });
    }
    assert_ne!(damage(&empty, &app.view()), Rect::default());
    app.settings(SettingsEvent::ReportSaved(true));
    assert!(!app.status().1);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn a_wish_for_wifi_opens_the_networks() {
    for text in ["wifi", "show wifi", "wlan"] {
        let mut app = started();
        write(&mut app, text);
        press(&mut app, keys::ENTER);
        assert!(is_open(&app, Section::Network), "{text}");
        assert_eq!(app.take_effects(), []);
    }
}

pub(super) fn is_open(app: &App, section: Section) -> bool {
    app.view == View::Setup && app.setup.section() == section
}

pub fn enter(app: &mut App, text: &str) {
    text.chars().for_each(|letter| app.editor.insert(letter));
    press(app, keys::ENTER);
}

pub(super) fn usual() -> Addressing {
    match network::wish(network::EXAMPLE) {
        Some(network::Wish::Use(addressing)) => addressing,
        other => panic!("{other:?}"),
    }
}

pub(super) const AUTOMATIC: Call = Call::SetAddress(Addressing::Automatic);

pub(super) fn set(addressing: Addressing) -> Effect {
    Effect::Setup(Request::Network(NetworkRequest::Set {
        addressing,
        card: None,
    }))
}

/// The user asks and the model answers.
pub(crate) fn exchange(app: &mut App, question: &str, answer: &str, end: End) {
    enter(app, question);
    app.take_effects();
    app.model(text(0, answer));
    app.view();
    app.model(done(0, end, 90));
    app.view();
}

pub(crate) const SERVER: &str = "192.168.1.30:11434";

pub(crate) fn model(server: &str, name: &str) -> RemoteModel {
    RemoteModel {
        server: Server::Computer(server.parse().unwrap()),
        name: name.into(),
    }
}

pub(crate) fn flash() -> RemoteModel {
    RemoteModel {
        server: Server::Cloud(Cloud::Mistral),
        name: "flash".into(),
    }
}

pub(super) fn allow() -> Effect {
    Effect::Setup(Request::Network(NetworkRequest::Allow(
        SERVER.parse().unwrap(),
    )))
}

pub(super) fn search() -> Effect {
    Effect::Setup(Request::Network(NetworkRequest::Search))
}

pub(super) fn with_models() -> App {
    let mut app = started();
    app.setup.network = vec![online()];
    app.setup.models_connected();
    write(&mut app, "find models\n");
    assert_eq!(app.take_effects(), [search()], "a person asked");
    assert!(is_open(&app, Section::Model));
    for name in ["gemma3:4b", "qwen3:30b"] {
        app.setup.models(ModelsEvent::Found(model(SERVER, name)));
    }
    app.setup.models(ModelsEvent::Searched);
    app
}

#[test]
fn another_model_answers_only_after_a_question() {
    let mut app = with_models();
    app.change(Change::UseModel(0));
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), [], "holding Enter must not confirm");
    assert_eq!(app.view, View::Setup);
    app.change(Change::UseModel(0));
    app.change(Change::Agree);
    let using = ModelsRequest::Use(vec![model(SERVER, "gemma3:4b")]);
    let using = Effect::Setup(Request::Models(using));
    assert_eq!(caused(&mut app), [allow(), using]);
    app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
    assert!(app.status().0.contains("192.168.1.30"));
    app.model(ModelEvent::By(None));
    assert_eq!(app.status().0, "The model runs on this PC.");
}

#[test]
fn a_model_in_the_cloud_never_answers_unnoticed() {
    let mut app = started();
    assert!(!is_shown(&mut app, Action::OpenKeys));
    app.setup.keys(KeysEvent::Models(vec![flash()]));
    app.setup.keys(KeysEvent::State(KeysState::Open));
    assert_eq!(caused(&mut app), [], "a key alone sends nothing");
    app.open(Section::Model);
    app.change(Change::UseModel(0));
    assert_eq!(caused(&mut app), [], "a person has to agree");
    app.change(Change::Agree);
    let using = ModelsRequest::Use(vec![flash()]);
    let using = Effect::Setup(Request::Models(using));
    assert_eq!(caused(&mut app), [using]);
    app.show(View::Chat);
    assert_eq!(app.status().0, "The model runs on this PC.", "not yet");
    app.model(ModelEvent::By(Some(flash())));
    assert!(app.status().0.contains("over the internet to Mistral"));
    write(&mut app, "hello\n");
    let writer = app.messages.last().unwrap().writer.clone();
    assert_eq!(writer.unwrap(), "flash from Mistral");
}

#[test]
fn a_cloud_behind_a_model_at_home_is_named() {
    let mut app = with_models();
    app.change(Change::UseModel(0));
    app.change(Change::Agree);
    let home = model(SERVER, "gemma3:4b");
    app.model(ModelEvent::By(Some(home.clone())));
    assert_eq!(
        app.status().0,
        "What you write goes to 192.168.1.30 in your network."
    );
    app.setup.keys(KeysEvent::Models(vec![flash()]));
    app.setup.keys(KeysEvent::State(KeysState::Open));
    for index in [2, 0] {
        app.change(Change::UseModel(index));
        app.change(Change::Agree);
    }
    assert_eq!(app.setup.models.list(), [home, flash()]);
    assert_eq!(
        app.status().0,
        "What you write goes to 192.168.1.30 in your network, or over the internet to Mistral."
    );
}

#[test]
fn after_a_start_the_keys_are_one_click_away() {
    let mut app = started();
    app.setup.settings(SettingsEvent::Value {
        name: "model.1".into(),
        value: "mistral flash".into(),
    });
    app.setup.keys(KeysEvent::Models(vec![]));
    app.setup.keys(KeysEvent::State(KeysState::Locked));
    caused(&mut app);
    click(&mut app, Action::OpenKeys);
    assert!(is_open(&app, Section::Model));
    write(&mut app, "secret\n");
    let open = KeysRequest::Open("secret".into());
    assert_eq!(caused(&mut app), [Effect::Setup(Request::Keys(open))]);
    app.setup.keys(KeysEvent::Models(vec![flash()]));
    app.setup.keys(KeysEvent::State(KeysState::Open));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    assert!(!is_shown(&mut app, Action::OpenKeys));
}

fn first_start(app: &mut App) {
    app.tick(Duration::from_secs(5));
    app.settings(SettingsEvent::AllSent);
}

#[test]
fn setup_opens_at_the_first_start() {
    let mut app = started();
    first_start(&mut app);
    assert!(is_open(&app, Section::Keyboard));
    press(&mut app, keys::ESCAPE);
    let without_music = Effect::Setup(Request::Part(SystemPart::Music, false));
    assert_eq!(app.view, View::Chat);
    assert_eq!(app.take_effects(), core::slice::from_ref(&without_music));
    app.settings(SettingsEvent::AllSent);
    assert_eq!(app.view, View::Chat, "only once");
    assert_eq!(app.take_effects(), []);

    let mut app = started();
    first_start(&mut app);
    app.view();
    press(&mut app, keys::ENTER);
    assert_eq!(app.view, View::Chat, "Enter is enough");
    let finished = Effect::Setup(Request::Settings(SettingsRequest::Set {
        name: "setup".into(),
        value: "finished".into(),
    }));
    assert_eq!(app.take_effects(), [finished, without_music]);
    write(&mut app, "hello");
    assert_eq!(app.editor.text(), "hello");
}

#[test]
fn setup_never_disturbs() {
    let disturbed: [fn(&mut App); 5] = [
        |app| {
            app.settings(SettingsEvent::Value {
                name: "setup".into(),
                value: "finished".into(),
            });
            assert_eq!(app.view, View::Chat);
        },
        |app| write(app, "h"),
        |app| write(app, "hello\n"),
        |app| click(app, Action::ToggleCells),
        |app| {
            let mut cell = cell("chat", "display");
            cell.restarts = 1;
            app.manager(FromManager::Cell { index: 1, cell });
        },
    ];
    for (number, disturb) in disturbed.iter().enumerate() {
        let mut app = started();
        app.tick(Duration::ZERO);
        disturb(&mut app);
        app.settings(SettingsEvent::AllSent);
        assert_eq!(app.view, View::Chat, "{number}");
    }
    let mut app = started();
    app.tick(Duration::ZERO);
    app.tick(Duration::from_secs(60));
    assert_eq!(app.view, View::Chat, "nobody knows the settings yet");
    app.settings(SettingsEvent::AllSent);
    assert!(is_open(&app, Section::Keyboard), "a slow stick");
}

#[test]
fn a_stick_that_cannot_save_is_named_once() {
    let mut app = started();
    app.settings(SettingsEvent::Saving(Saving::Done));
    assert!(!app.status().1);
    app.settings(SettingsEvent::Saving(Saving::Fails));
    assert!(app.status().1);
    write(&mut app, "x");
    app.settings(SettingsEvent::Saving(Saving::Fails));
    assert!(!app.status().1);

    let mut app = started();
    app.act(Action::Open(Section::Keyboard));
    app.settings(SettingsEvent::Saving(Saving::Fails));
    press(&mut app, keys::ESCAPE);
    assert!(!app.status().1, "Setup said it");
}

/// What changes on the screen when the time is known.
fn replaces(app: &mut App) -> bool {
    app.take_effects();
    app.take_effects()
        .contains(&Effect::Manager(ToManager::Replace))
}

#[test]
fn a_new_version_takes_over_when_nobody_loses_anything() {
    let mut app = started();
    assert!(!replaces(&mut app), "nobody asked");
    app.manager(FromManager::MayReplace { chat: true });
    write(&mut app, "hello");
    assert!(!replaces(&mut app), "the text would be gone");
    press(&mut app, keys::ENTER);
    app.model(text(0, "Hi"));
    assert!(!replaces(&mut app));
    app.model(done(0, End::Finished, 90));
    assert!(!replaces(&mut app), "the conversation would be gone");
    app.manager(FromManager::MayReplace { chat: false });
    let expected = Effect::Manager(ToManager::Replace);
    assert!(app.take_effects().contains(&expected), "the chat stays");
    assert!(!replaces(&mut app), "once is enough");
}

#[test]
fn a_new_version_does_not_close_what_is_open() {
    let mut app = started();
    app.open(Section::Updates);
    app.manager(FromManager::MayReplace { chat: true });
    assert!(!replaces(&mut app));
    press(&mut app, keys::ESCAPE);
    let effects = app.take_effects();
    let again = app.take_effects();
    let expected = Effect::Manager(ToManager::Replace);
    assert!(effects.iter().chain(&again).any(|one| *one == expected));
}

fn clock_area(app: &mut App) -> Rect {
    app.setup.clock = clock::Clock::default();
    app.view();
    let before: Vec<Item> = app.view();
    app.setup.clock.event(time());
    damage(&before, &app.view())
}

#[test]
fn the_clock_covers_nothing() {
    for size in [
        (1920, 1080),
        (1366, 768),
        (1280, 800),
        (1024, 768),
        (800, 600),
    ] {
        let mut app = started();
        let (width, height) = size;
        app.window(WindowEvent::Surface { width, height });
        app.hint = Some(("long text ".repeat(30), false));
        write(&mut app, "hello\n");
        app.model(text(0, &"many words ".repeat(500)));
        for has_panel in [false, true] {
            app.shown = has_panel.then_some(1);
            let area = clock_area(&mut app);
            assert_eq!(area.is_empty(), app.is_covered(), "{size:?}");
            let screen = Rect::new(0, 0, width as i32, height as i32);
            assert_eq!(area.intersection(screen), area, "{size:?}");
            if area.is_empty() {
                continue;
            }
            let (field, _) = app
                .hits
                .iter()
                .find(|(_, action)| *action == Action::Write)
                .unwrap();
            let is_beside = area.x > field.right();
            assert!(is_beside || area.y >= field.bottom(), "{size:?}");
            let has_room = width == 1920 || !has_panel && width > 1000;
            assert_eq!(is_beside, has_room, "{size:?}");
        }
    }
}

#[test]
fn a_new_minute_changes_only_the_clock() {
    let mut app = started();
    app.tick(Duration::ZERO);
    assert_eq!(app.rest(), None, "nobody knows the time");
    app.setup.clock.event(time());
    assert_eq!(app.rest(), Some(Duration::from_secs(60)));
    let area = clock_area(&mut app);
    let before = app.view();
    app.tick(Duration::from_secs(59));
    assert!(damage(&before, &app.view()).is_empty());
    app.tick(Duration::from_secs(60));
    let changed = damage(&before, &app.view());
    assert!(!changed.is_empty());
    assert_eq!(changed.intersection(area), changed);
}

#[test]
fn any_screen_and_any_message_is_fine() {
    const FIND_THERE: Call = Call::FindModels(Some(RemoteComputer {
        ip: core::net::Ipv4Addr::new(192, 168, 1, 30),
        port: Some(11434),
    }));
    let mut app = started();
    app.model(ModelEvent::Text {
        chat: 0,
        text: "nobody asked".into(),
    });
    assert!(app.messages.is_empty());
    write(&mut app, "x\n");
    app.model(text(0, &"unbreakable".repeat(200)));
    app.setup.network = vec![online()];
    app.setup.clock.event(time());
    for number in 0..200 {
        let name = "long name ".repeat(number % 11);
        app.setup
            .models(ModelsEvent::Found(model("10.0.0.1:1", &name)));
    }
    app.change(Change::UseModel(9));
    app.change(Change::Agree);
    app.model(ModelEvent::By(Some(model("10.0.0.1:1", &"w".repeat(100)))));
    for (width, height) in [(0, 0), (1, 1), (320, 200), (640, 480), (5000, 300)] {
        app.window(WindowEvent::Surface { width, height });
        for question in [
            None,
            Some(Question::Power),
            Some(Question::NewChat),
            Some(Question::Call(Call::SetAddress(usual()))),
            Some(Question::Call(Call::Restart)),
            Some(Question::Call(FIND_THERE)),
        ] {
            app.question = question;
            for shown in [None, Some(1), Some(99)] {
                app.view = View::Chat;
                app.shown = shown;
                app.view();
            }
            for section in Section::ALL {
                app.setup.open(section);
                app.view = View::Setup;
                app.view();
            }
        }
    }
}

#[test]
fn installing_begins_in_setup_and_its_end_is_told_everywhere() {
    let mut app = App::new();
    write(
        &mut app,
        "install evolos
",
    );
    assert!(app.view == View::Setup);
    assert_eq!(caused(&mut app), [], "only the page opens");
    assert!(!app.setup.is_installing());

    let ended = FromManager::Cell {
        index: 0,
        cell: CellInfo {
            name: INSTALLER.into(),
            state: CellState::Failed,
            restarts: 0,
            rights: String::new(),
            talks_to: String::new(),
        },
    };
    for (view, is_told) in [(View::Setup, false), (View::Chat, true)] {
        for (is_done, end) in [(true, 0), (false, 1), (false, 2), (false, 3)] {
            app.setup.install_connected();
            app.installer(InstallEvent::Progress { percent: 50 });
            app.view = view;
            app.hint = None;
            match end {
                0 => app.installer(InstallEvent::Done),
                1 => app.installer(InstallEvent::Failed(InstallProblem::Disk)),
                2 => app.installer_lost(),
                _ => app.manager(ended.clone()),
            }
            app.installer_lost();
            assert_eq!(app.setup.is_installed(), is_done);
            let is_error = app.hint.as_ref().map(|hint| hint.1);
            assert_eq!(is_error, is_told.then_some(!is_done));
        }
    }
}
