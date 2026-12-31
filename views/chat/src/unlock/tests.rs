use super::*;
use crate::app::{Effect, View};
use evolos_protocol::{
    CellInfo, FromManager, KeyFileFault, KeysEvent, KeysRequest, SettingsEvent, SettingsRequest,
};
use evolos_setup::{Effect as Request, Section};
use std::vec;

const SECOND: Duration = Duration::from_secs(1);

fn started() -> App {
    let mut app = App::at_start();
    app.window(WindowEvent::Surface {
        width: 1366,
        height: 768,
    });
    app.tick(SECOND);
    app.view();
    app
}

fn tell(app: &mut App, state: KeysState) {
    app.setup.keys(KeysEvent::State(state));
    app.tick(app.now);
    app.view();
}

fn asking() -> App {
    let mut app = started();
    tell(&mut app, KeysState::Locked);
    assert_eq!(app.unlock.phase, Phase::Asking);
    app
}

fn press(app: &mut App, usage: u8) {
    app.window(WindowEvent::Key(Key {
        usage,
        ..Key::default()
    }));
    app.view();
}

fn write(app: &mut App, text: &str) {
    for letter in text.bytes() {
        press(app, keys::A + (letter - b'a'));
    }
}

fn click(app: &mut App, action: Action) {
    let hit = app.unlock.hits.iter().find(|hit| hit.1 == action);
    let area = hit.expect("shown").0;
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

/// Whoever is far away writes on the keys in front of them.
#[test]
fn the_page_names_the_keyboard_that_counts_for_each_person() {
    let mut app = asking();
    let theirs = "Whoever operates this computer from elsewhere writes with their own keyboard";
    let shown = |app: &mut App| {
        let all = crate::automation::tests::texts(app).join(" ");
        all.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert!(shown(&mut app).contains("Keyboard: US"));
    for (layout, expected) in [
        ("german", Some("German")),
        ("us", Some("US")),
        // This version does not know it, so the one here counts for both.
        ("dvorak", None),
    ] {
        let session = |end| {
            evolos_protocol::DevicesEvent::Session(evolos_protocol::RemoteSession {
                with: "Study".into(),
                what: evolos_protocol::What::Operate,
                layout: layout.into(),
                end,
            })
        };
        app.device(session(None));
        let text = shown(&mut app);
        match expected {
            Some(name) => {
                assert!(text.contains(&format!("{theirs}: {name}.")), "{text}");
                assert!(text.contains("Keyboard at this computer: US"), "{text}");
            }
            None => assert!(text.contains("Keyboard: US") && !text.contains(theirs)),
        }
        app.device(session(Some(evolos_protocol::RemoteEnd::Closed)));
        assert!(!shown(&mut app).contains(theirs));
    }
}

fn tried(app: &mut App) -> Vec<KeysRequest> {
    let effects = app.take_effects().into_iter();
    let keys = effects.filter_map(|effect| match effect {
        Effect::Setup(Request::Keys(request)) => Some(request),
        _ => None,
    });
    keys.collect()
}

fn cell(name: &str, state: CellState, restarts: u32) -> FromManager {
    FromManager::Cell {
        index: 0,
        cell: CellInfo {
            name: name.into(),
            state,
            restarts,
            rights: "none".into(),
            talks_to: "none".into(),
        },
    }
}

#[test]
fn the_passphrase_comes_before_everything_else() {
    let mut app = asking();
    write(&mut app, "secret");
    assert!(tried(&mut app).is_empty());
    press(&mut app, keys::ENTER);
    assert_eq!(tried(&mut app), [KeysRequest::Open("secret".into())]);
    // Nothing of it is left, and Enter does not send it twice.
    assert!(app.unlock.passphrase.letters().is_empty() && app.editor.letters().is_empty());
    write(&mut app, "x");
    press(&mut app, keys::ENTER);
    assert!(tried(&mut app).is_empty());

    app.setup.keys(KeysEvent::WrongPassphrase);
    tell(&mut app, KeysState::Locked);
    assert!(app.unlock.is_open() && app.setup.keys.is_wrong);
    write(&mut app, "better");
    assert!(!app.setup.keys.is_wrong);
    click(&mut app, Action::Open);
    assert_eq!(tried(&mut app), [KeysRequest::Open("better".into())]);
    tell(&mut app, KeysState::Open);
    assert!(!app.unlock.is_open());
    write(&mut app, "hi");
    assert_eq!(app.editor.text(), "hi");
}

#[test]
fn nobody_is_locked_out() {
    for opening in [false, true] {
        let mut app = asking();
        write(&mut app, "forgotten");
        if opening {
            press(&mut app, keys::ENTER);
        }
        click(&mut app, Action::Continue);
        assert!(!app.unlock.is_open() && app.unlock.passphrase.letters().is_empty());
        assert_eq!(app.view, View::Chat);
        // Neither another file nor a crash asks again.
        for state in [KeysState::Unknown, KeysState::Locked] {
            tell(&mut app, state);
            assert!(!app.unlock.is_open());
        }
    }
    let mut app = asking();
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert!(!app.unlock.is_open());
}

#[test]
fn without_keys_the_start_is_as_before() {
    let states = [
        KeysState::NoFile,
        KeysState::Open,
        KeysState::Unusable(KeyFileFault::Damaged),
    ];
    for state in states {
        let mut app = started();
        assert!(app.unlock.is_open());
        tell(&mut app, state);
        assert!(!app.unlock.is_open(), "{state:?}");
    }
    let news = [
        cell("keys", CellState::Failed, 3),
        cell("keys", CellState::NotNeeded, 0),
        // It crashed, or a newer one took over.
        cell("chat", CellState::Running, 1),
    ];
    for news in news {
        let mut app = asking();
        app.manager(news.clone());
        app.tick(SECOND);
        assert!(!app.unlock.is_open(), "{news:?}");
    }
    let mut app = asking();
    app.manager(cell("keys", CellState::Restarting, 1));
    tell(&mut app, KeysState::Unknown);
    assert!(app.unlock.is_open());
}

#[test]
fn it_does_not_wait_for_ever() {
    let mut app = started();
    assert_eq!(app.unlock.rest(app.now), Some(QUIET));
    write(&mut app, "early");
    app.tick(SECOND + QUIET);
    assert_eq!(app.unlock.rest(app.now), Some(LONGEST - QUIET));
    app.tick(SECOND + LONGEST);
    assert!(!app.unlock.is_open());
    assert_eq!(app.unlock.rest(app.now), None);
    assert!(app.editor.letters().is_empty());

    // The stick was only slow.
    tell(&mut app, KeysState::Locked);
    assert!(app.unlock.is_open());

    let mut app = started();
    app.tick(SECOND + LONGEST);
    write(&mut app, "hello");
    tell(&mut app, KeysState::Locked);
    assert!(!app.unlock.is_open());
    assert_eq!(app.editor.text(), "hello");
}

#[test]
fn setup_of_the_first_start_comes_afterwards() {
    let mut app = asking();
    app.settings(SettingsEvent::AllSent);
    app.view();
    assert!(app.unlock.is_open());
    write(&mut app, "secret");
    press(&mut app, keys::ENTER);
    tell(&mut app, KeysState::Open);
    assert_eq!(
        (app.view, app.setup.section()),
        (View::Setup, Section::Keyboard)
    );
}

#[test]
fn a_new_version_of_the_chat_waits_for_the_answer() {
    let replaces = |app: &mut App| {
        let effects = app.take_effects();
        effects.contains(&Effect::Manager(evolos_protocol::ToManager::Replace))
    };
    let mut app = asking();
    app.manager(FromManager::MayReplace { chat: true });
    assert!(!replaces(&mut app));
    app.manager(FromManager::MayReplace { chat: false });
    assert!(replaces(&mut app));
    app.manager(FromManager::MayReplace { chat: true });
    click(&mut app, Action::Continue);
    assert!(replaces(&mut app));
}

#[test]
fn the_layout_is_shown_and_can_change() {
    let mut app = asking();
    write(&mut app, "y");
    click(&mut app, Action::SwitchKeyboard);
    assert_eq!(app.setup.layout, Layout::German);
    let saved = app.take_effects();
    assert!(saved.iter().any(|effect| matches!(
        effect,
        Effect::Setup(Request::Settings(SettingsRequest::Set { .. }))
    )));
    write(&mut app, "y");
    press(&mut app, keys::ENTER);
    assert_eq!(tried(&mut app), [KeysRequest::Open("z".into())]);
}

#[test]
fn everything_can_be_reached_on_small_screens() {
    for (width, height) in [(1366, 768), (800, 600), (320, 200), (1, 1), (0, 0)] {
        let mut app = asking();
        app.window(WindowEvent::Surface { width, height });
        app.view();
        if width < 320 {
            continue;
        }
        write(&mut app, "a");
        let mut seen = vec![app.unlock.focus];
        for _ in 0..3 {
            press(&mut app, keys::TAB);
            let hits = &app.unlock.hits;
            let area = hits.iter().find(|hit| hit.1 == app.unlock.focus).unwrap().0;
            assert!(area.y >= 0 && area.bottom() <= height as i32, "{area:?}");
            seen.push(app.unlock.focus);
        }
        use Action::{Continue, Open, SwitchKeyboard, Write};
        assert_eq!(seen, [Write, Open, Continue, SwitchKeyboard]);
    }
}
