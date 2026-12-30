use super::*;
use crate::{
    app::{Question, tests::*},
    automation::tests::texts,
    hosted::{
        Order,
        tests::{closed, opened, paint, told},
    },
    web::tests::with_page,
};
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{
    Choice, Contact, DevicesEvent, FromManager, FromView, LEVEL_OF_HANDS, LEVEL_OF_SCREEN,
    ManagerInfo, PcSays, PcState, RemoteChoice, ToManager, UnitInfo, UpdateState, ViewKind,
    WindowEvent,
};
use std::{vec, vec::Vec};

const FIRST: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);
const STUDY: PublicKey = PublicKey([3; 32]);

/// The first one has no name. This is the study.
pub(crate) fn unit() -> DevicesEvent {
    let managers = [(FIRST, ""), (KITCHEN, "Kitchen"), (STUDY, "Study")];
    let managers = managers.map(|(key, name)| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == FIRST,
        is_me: key == STUDY,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == FIRST,
        can_run_automation: false,
    });
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: managers.into(),
    }))
}

fn says(key: PublicKey) -> DevicesEvent {
    says_with(key, LEVEL_OF_SCREEN)
}

fn says_with(key: PublicKey, level: u8) -> DevicesEvent {
    DevicesEvent::Pc {
        key,
        says: Ok(PcSays {
            version: "0.8.0".into(),
            level,
            choice: RemoteChoice::new(Choice::Always, Choice::Always),
            state: Some(PcState {
                update: UpdateState::Newest,
                failed: vec![],
                seconds: 60,
                comes_back: true,
            }),
        }),
    }
}

/// The page of this computer is open.
fn page_of(key: PublicKey) -> App {
    let mut app = started();
    app.tick(Duration::from_secs(100));
    app.devices_connected();
    app.device(unit());
    app.act(Action::OpenDevices);
    app.show_computer(key);
    app.device(says(key));
    app.view();
    app.take_effects();
    app
}

/// Its number, once the person wants to see the screen.
fn calls(app: &mut App) -> u32 {
    app.change_device(DeviceChange::SeeScreen);
    id_of(app)
}

fn id_of(app: &App) -> u32 {
    match app.view {
        View::Made(Origin::Remote(id)) => id,
        other => panic!("{other:?}"),
    }
}

/// The screen of the kitchen is open here, with a picture.
pub(crate) fn looking() -> (App, u32) {
    let mut app = page_of(KITCHEN);
    let id = calls(&mut app);
    app.view();
    app.take_effects();
    is(&mut app, id, RemoteAway::Open(What::See));
    paint(&mut app, 0);
    app.view();
    app.take_effects();
    (app, id)
}

/// This is the study, and a person here operates another computer.
fn operating(key: PublicKey) -> (App, u32) {
    let mut app = page_of(key);
    app.device(says_with(key, LEVEL_OF_HANDS));
    app.view();
    app.change_device(DeviceChange::Operate);
    let id = id_of(&app);
    app.view();
    let all = wishes(&app.take_effects());
    let is_right = |wish: &DevicesRequest| {
        let what = What::Operate;
        matches!(wish, DevicesRequest::OpenRemote { what: one, .. } if *one == what)
    };
    assert!(all.iter().any(is_right), "{all:?}");
    is(&mut app, id, RemoteAway::Open(What::Operate));
    paint(&mut app, 0);
    app.view();
    app.take_effects();
    (app, id)
}

/// The keys that went to the other computer.
fn sent(app: &mut App) -> Vec<Key> {
    let told = told(&app.take_effects(), 0).into_iter();
    let keys = told.filter_map(|one| match one {
        ToView::Key { key, letter } => {
            assert_eq!(letter, None, "that computer knows the letters");
            Some(key)
        }
        _ => None,
    });
    keys.collect()
}

fn is(app: &mut App, id: u32, state: RemoteAway) {
    app.device(DevicesEvent::Away { id, state });
}

fn all_text(app: &mut App) -> String {
    let all = texts(app).join(" ");
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn assert_sees(app: &mut App, expected: &str) {
    let text = all_text(app);
    assert!(text.contains(expected), "{expected:?} is not in {text:?}");
}

fn wishes(effects: &[Effect]) -> Vec<DevicesRequest> {
    let wishes = effects.iter().filter_map(|effect| match effect {
        Effect::Devices(
            wish @ (DevicesRequest::OpenRemote { .. } | DevicesRequest::CloseRemote(_)),
        ) => Some(wish.clone()),
        _ => None,
    });
    wishes.collect()
}

fn goodbye() -> Vec<DevicesRequest> {
    vec![DevicesRequest::CloseRemote(RemoteSide::Looker)]
}

fn press_with_control(app: &mut App, usage: u8) {
    app.window(WindowEvent::Key(Key {
        usage,
        control: true,
        ..Key::default()
    }));
}

#[test]
fn the_key_for_the_menu_belongs_to_the_computer_that_is_operated() {
    let (mut app, _) = operating(KITCHEN);
    press(&mut app, keys::MENU);
    let keys: Vec<_> = sent(&mut app).iter().map(|key| key.usage).collect();
    assert_eq!((keys, app.shown), (vec![keys::MENU], None));
}

#[test]
fn whoever_only_looks_opens_the_menu_here() {
    let (mut app, id) = looking();
    press(&mut app, keys::MENU);
    assert!(app.shown.is_some());
    assert_eq!(sent(&mut app), []);
    press(&mut app, keys::MENU);
    assert_eq!(
        (app.shown, app.view),
        (None, View::Made(Origin::Remote(id)))
    );
}

#[test]
fn the_cell_of_the_view_comes_before_the_session() {
    let mut app = page_of(KITCHEN);
    let id = calls(&mut app);
    let effects = app.take_effects();
    let place = |wanted: fn(&Effect) -> bool| effects.iter().position(wanted);
    let cell = place(|effect| {
        matches!(
            effect,
            Effect::Cells(Order::Open {
                kind: ViewKind::Remote,
                ..
            })
        )
    });
    let wish = place(|effect| matches!(effect, Effect::Devices(DevicesRequest::OpenRemote { .. })));
    assert!(cell.is_some() && cell < wish, "{effects:?}");
    let expected = DevicesRequest::OpenRemote {
        id,
        to: KITCHEN,
        what: What::See,
        layout: "us".into(),
        instead: false,
    };
    assert_eq!(wishes(&effects), [expected]);
    assert_eq!(wishes(&app.take_effects()), [], "only once");
}

#[test]
fn the_keyboard_here_goes_with_the_wish() {
    let mut app = page_of(KITCHEN);
    app.setup.layout = Layout::German;
    calls(&mut app);
    let wishes = wishes(&app.take_effects());
    let Some(DevicesRequest::OpenRemote { layout, .. }) = wishes.first() else {
        panic!("{wishes:?}");
    };
    assert_eq!(layout, "german");
    for layout in [Layout::Us, Layout::German] {
        assert!(layout_name(layout).len() <= evolos_protocol::MAX_LAYOUT);
    }
}

#[test]
fn a_person_reads_how_far_it_is() {
    for (key, texts) in [
        (
            KITCHEN,
            [
                "Calling Kitchen",
                "Somebody at Kitchen has to agree",
                "Opening the screen of Kitchen",
            ],
        ),
        (
            FIRST,
            [
                "Calling the EvolOS that started the unit",
                "Somebody there has to agree",
                "Opening the screen of the EvolOS that started the unit",
            ],
        ),
    ] {
        let mut app = page_of(key);
        let id = calls(&mut app);
        assert_sees(&mut app, texts[0]);
        app.take_effects();
        is(&mut app, id, RemoteAway::Asks);
        assert_sees(&mut app, texts[1]);
        is(&mut app, id, RemoteAway::Open(What::See));
        assert_sees(&mut app, texts[2]);
        paint(&mut app, 0);
        assert_sees(
            &mut app,
            "You see this screen. Control + Escape leads back.",
        );
        assert!(!all_text(&mut app).contains(texts[2]));
    }
}

#[test]
fn every_way_out_ends_it() {
    let leave: [fn(&mut App); 7] = [
        |app| click(app, Action::BackToChat),
        |app| press(app, keys::ESCAPE),
        |app| press_with_control(app, keys::ESCAPE),
        |app| app.act(Action::OpenDevices),
        |app| app.open(evolos_setup::Section::Hardware),
        |app| app.act(Action::OpenTasks),
        |app| app.show(View::Chat),
    ];
    for (way, leave) in leave.into_iter().enumerate() {
        let (mut app, id) = looking();
        leave(&mut app);
        assert!(!app.is_afar(), "way {way}");
        let effects = app.take_effects();
        assert_eq!(wishes(&effects), goodbye(), "way {way}");
        assert!(closed(&effects).is_empty(), "the other side hears it first");
        is(&mut app, id, RemoteAway::Ended(RemoteEnd::Closed));
        assert_eq!(closed(&app.take_effects()), [0]);
        assert!(app.open.is_empty());
    }
}

#[test]
fn the_way_back_leads_to_the_page_of_that_computer() {
    let (mut app, _) = looking();
    click(&mut app, Action::BackToChat);
    assert_eq!(app.view, View::Devices);
    assert_eq!(app.devices.screen_to_see(), Some((KITCHEN, "Kitchen")));
    app.change_device(DeviceChange::Cancel);
    app.change_device(DeviceChange::Cancel);
    app.change_device(DeviceChange::Close);
    assert_eq!(app.view, View::Chat, "nothing leads back to the screen");
}

/// Control and Escape would first stop the other session, which the bar says.
#[test]
fn whoever_is_seen_as_well_reads_another_way_back() {
    let (mut app, _) = looking();
    let seen = |end| {
        DevicesEvent::Session(evolos_protocol::RemoteSession {
            with: "Attic".into(),
            what: What::See,
            layout: "us".into(),
            end,
        })
    };
    let says = |app: &mut App, text| all_text(app).contains(text);
    app.device(seen(None));
    assert_sees(&mut app, "You see this screen. The arrow leads back.");
    assert!(!says(&mut app, "Control + Escape leads back."));
    assert_sees(&mut app, "or press Control + Escape to stop.");
    app.device(seen(Some(RemoteEnd::Closed)));
    assert_sees(
        &mut app,
        "You see this screen. Control + Escape leads back.",
    );
    app.device(seen(None));
    click(&mut app, Action::BackToChat);
    assert!(!app.is_afar());
    calls(&mut app);
    assert_sees(&mut app, "The arrow leads back.");
    assert!(!says(&mut app, "Control + Escape leads back."));
}

#[test]
fn what_says_goodbye_is_not_in_the_way() {
    let mut app = with_page();
    app.devices_connected();
    app.device(unit());
    let page = app.view;
    let its_number = app.open.last().unwrap().content.serial;
    app.act(Action::OpenDevices);
    app.show_computer(KITCHEN);
    app.device(says(KITCHEN));
    let id = calls(&mut app);
    app.view();
    app.take_effects();
    press_with_control(&mut app, keys::ESCAPE);
    assert_eq!(wishes(&app.take_effects()), goodbye());
    app.lead_back(page);
    assert_eq!(app.open.len(), 2, "the goodbye is still on its way");
    assert_eq!(app.open.last().unwrap().content.serial, its_number);
    assert!(!all_text(&mut app).contains("Kitchen"));
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Closed));
    assert_eq!(app.open.len(), 1);
}

#[test]
fn nobody_waits_for_ever_for_a_goodbye() {
    let (mut app, _) = looking();
    app.act(Action::BackToChat);
    app.take_effects();
    let rest = app.rest().expect("it ends soon");
    assert!(rest <= GOODBYE);
    app.tick(app.now + GOODBYE);
    assert_eq!(closed(&app.take_effects()), [0]);
    assert!(app.open.is_empty());
}

#[test]
fn what_nobody_asked_for_yet_needs_no_goodbye() {
    let mut app = page_of(KITCHEN);
    calls(&mut app);
    app.act(Action::BackToChat);
    let effects = app.take_effects();
    assert_eq!((wishes(&effects), opened(&effects)), (vec![], vec![]));
    assert!(app.open.is_empty());
}

#[test]
fn a_refusal_says_why_and_ends_the_cell() {
    use RemoteRefusal::*;
    for (refusal, title, button) in [
        (Never, "Kitchen does not show its screen", "Try again"),
        (No, "Somebody at Kitchen said no", "Try again"),
        (NoAnswer, "Nobody answered at Kitchen", "Try again"),
        (
            Busy("Attic".into()),
            "Attic is connected there already",
            "Take it over",
        ),
        (
            Busy("".into()),
            "The EvolOS that started the unit is connected there already",
            "Take it over",
        ),
        (
            Elsewhere("Attic".into()),
            "Somebody there looks at Attic now",
            "Take it over",
        ),
        (TooOld, "Kitchen needs a newer version of EvolOS", ""),
        (TooLarge, "The screen of Kitchen is too large", ""),
        (NotNow, "Kitchen has something else to do now", "Try again"),
        (Unreachable, "Kitchen does not answer", "Try again"),
    ] {
        let takes_over = matches!(refusal, Busy(_) | Elsewhere(_));
        let mut app = page_of(KITCHEN);
        let id = calls(&mut app);
        app.take_effects();
        is(&mut app, id, RemoteAway::Refused(refusal));
        assert_eq!(closed(&app.take_effects()), [0]);
        assert_sees(&mut app, title);
        assert_eq!(is_shown(&mut app, Action::OpenAgain), !button.is_empty());
        assert_sees(&mut app, button);
        if button.is_empty() {
            continue;
        }
        click(&mut app, Action::OpenAgain);
        let effects = app.take_effects();
        assert_eq!(opened(&effects).len(), 1);
        let all = wishes(&effects);
        let [
            DevicesRequest::OpenRemote {
                id: again,
                to,
                instead,
                ..
            },
        ] = &all[..]
        else {
            panic!("{all:?}");
        };
        assert_eq!((*to, *instead), (KITCHEN, takes_over));
        assert_ne!(*again, id);
        assert_eq!(app.open.len(), 1);
        assert_sees(&mut app, "Calling Kitchen");
    }
}

/// The names come from another computer.
#[test]
fn long_names_do_not_fill_the_screen() {
    let mut app = page_of(KITCHEN);
    let id = calls(&mut app);
    let refusal = RemoteRefusal::Busy("long ".repeat(10_000));
    is(&mut app, id, RemoteAway::Refused(refusal));
    assert!(all_text(&mut app).len() < 2000);
}

#[test]
fn the_last_picture_stays_with_a_card() {
    use RemoteEnd::*;
    for (end, title) in [
        (Closed, "The connection is closed"),
        (StoppedThere, "Somebody at Kitchen stopped it"),
        (Replaced("Attic".into()), "Attic took over"),
        // It can also have been the person here.
        (Choice, "What others may do at Kitchen has changed"),
        (Unit, "Kitchen is not in your unit any more"),
        (Line, "The connection ended"),
        (Fault, "Something did not work, so the connection ended"),
    ] {
        let can_return = end != Unit;
        let (mut app, id) = looking();
        is(&mut app, id, RemoteAway::Ended(end));
        assert_sees(&mut app, title);
        assert_sees(&mut app, LAST_PICTURE);
        assert!(app.open[0].content.has_picture());
        assert_eq!(is_shown(&mut app, Action::OpenAgain), can_return);
        if can_return {
            click(&mut app, Action::OpenAgain);
            let effects = app.take_effects();
            let all = wishes(&effects);
            let is_new = matches!(
                &all[..],
                [DevicesRequest::OpenRemote { instead: false, .. }]
            );
            assert!(is_new, "{all:?}");
            assert_eq!(app.open.len(), 1, "the old picture is gone");
        } else {
            app.act(Action::BackToChat);
            let effects = app.take_effects();
            assert_eq!(wishes(&effects), [], "it is over already");
            assert_eq!(closed(&effects), [0]);
        }
    }
}

#[test]
fn an_end_without_a_picture_is_said_too() {
    let mut app = page_of(FIRST);
    let id = calls(&mut app);
    app.take_effects();
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Line));
    assert_sees(&mut app, "The connection ended");
    assert!(!all_text(&mut app).contains(LAST_PICTURE));
    assert!(is_shown(&mut app, Action::OpenAgain));
}

#[test]
fn news_of_another_session_change_nothing() {
    let (mut app, id) = looking();
    let before = all_text(&mut app);
    is(&mut app, id + 1, RemoteAway::Ended(RemoteEnd::Line));
    is(&mut app, 0, RemoteAway::Refused(RemoteRefusal::No));
    assert_eq!(all_text(&mut app), before);
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Line));
    is(&mut app, id, RemoteAway::Open(What::See));
    assert_sees(&mut app, "The connection ended");
}

#[test]
fn whatever_falls_over_here_ends_it() {
    let (mut app, _) = looking();
    app.view_lost(0);
    app.tick(app.now);
    assert_eq!(wishes(&app.take_effects()), goodbye());
    assert_sees(&mut app, "Something did not work, so the connection ended");
    assert!(is_shown(&mut app, Action::OpenAgain));

    let (mut app, _) = looking();
    app.devices_lost();
    app.tick(app.now);
    assert_eq!(
        wishes(&app.take_effects()),
        [],
        "nobody is there to hear it"
    );
    assert_sees(&mut app, "Something did not work, so the connection ended");
}

/// Whoever only looks changes nothing there.
#[test]
fn no_key_goes_into_the_view() {
    let (mut app, _) = looking();
    for usage in [keys::TAB, keys::ENTER, keys::SPACE, keys::A] {
        press(&mut app, usage);
        let told = told(&app.take_effects(), 0);
        let has_key = told.iter().any(|one| matches!(one, ToView::Key { .. }));
        assert!(!has_key, "{told:?}");
    }
}

#[test]
fn control_and_escape_leave_a_question_alone() {
    let (mut app, _) = looking();
    app.act(Action::Power);
    assert_eq!(app.question, Some(Question::Power));
    press_with_control(&mut app, keys::ESCAPE);
    assert!(app.is_afar(), "the question has to be answered first");
}

#[test]
fn a_question_covers_the_screen_and_no_picture_comes() {
    let (mut app, _) = looking();
    app.act(Action::Power);
    app.view();
    let hears = told(&app.take_effects(), 0);
    assert!(hears.contains(&ToView::Visible(false)), "{hears:?}");
    app.act(Action::Cancel);
    app.view();
    let hears = told(&app.take_effects(), 0);
    assert!(hears.contains(&ToView::Visible(true)), "{hears:?}");
}

#[test]
fn a_large_screen_can_be_seen_in_real_size() {
    let (mut app, id) = looking();
    assert!(!is_shown(&mut app, Action::ToggleRealSize), "it fits");
    for is_real in [false, true] {
        app.view_event(0, FromView::RealSize(Some(is_real)));
        click(&mut app, Action::ToggleRealSize);
        let hears = told(&app.take_effects(), 0);
        assert!(hears.contains(&ToView::RealSize(!is_real)), "{hears:?}");
    }
    app.view_event(0, FromView::RealSize(None));
    assert!(!is_shown(&mut app, Action::ToggleRealSize));
    app.view_event(0, FromView::RealSize(Some(true)));
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Line));
    assert!(!is_shown(&mut app, Action::ToggleRealSize), "it is over");
}

#[test]
fn a_sentence_leads_to_the_page_and_starts_nothing() {
    for text in ["show the screen of the kitchen", "operate kitchen"] {
        let mut app = started();
        app.devices_connected();
        app.device(unit());
        enter(&mut app, text);
        assert_eq!(app.view, View::Devices, "{text}");
        assert!(app.editor.is_blank());
        app.device(says(KITCHEN));
        assert_eq!(app.devices.screen_to_see(), Some((KITCHEN, "Kitchen")));
        assert_eq!(wishes(&app.take_effects()), []);
    }
    let mut app = started();
    app.devices_connected();
    app.device(unit());
    for text in [
        "what is on the screen of the kitchen",
        "show the screen of the attic",
        "the kitchen is cold",
    ] {
        assert_eq!(app.asks_for_screen(text), None, "{text}");
    }
}

#[test]
fn a_new_version_waits_until_nobody_looks() {
    let replaces = |app: &mut App| {
        let wanted = Effect::Manager(ToManager::Replace);
        let mut effects = app.take_effects();
        effects.extend(app.take_effects());
        effects.contains(&wanted)
    };
    let (mut app, _) = looking();
    app.manager(FromManager::MayReplace { chat: false });
    assert!(!replaces(&mut app));
    app.show(View::Chat);
    assert!(replaces(&mut app));
}

#[test]
fn it_fits_on_every_screen() {
    for (width, height) in [(1366, 768), (800, 600), (400, 480), (320, 200)] {
        let (mut app, id) = looking();
        app.window(WindowEvent::Surface { width, height });
        app.view_event(0, FromView::RealSize(Some(false)));
        for state in [
            RemoteAway::Open(What::See),
            RemoteAway::Ended(RemoteEnd::StoppedThere),
        ] {
            is(&mut app, id, state);
            app.view();
            for (area, action) in &app.hits {
                let fits = area.x >= 0 && area.right() <= width as i32;
                assert!(fits, "{action:?} on {width}");
            }
            assert!(is_shown(&mut app, Action::BackToChat), "{width}");
        }
        assert!(is_shown(&mut app, Action::OpenAgain), "{width}");
    }
}

#[test]
fn every_key_goes_there_and_only_one_leads_back() {
    let (mut app, _) = operating(KITCHEN);
    let plain = |usage| Key {
        usage,
        ..Key::default()
    };
    const K: u8 = keys::A + 10;
    let with_control = |usage| Key {
        control: true,
        ..plain(usage)
    };
    let all = [
        plain(keys::A),
        plain(keys::A + 24),
        plain(keys::SPACE),
        plain(keys::ENTER),
        plain(keys::TAB),
        Key {
            shift: true,
            ..plain(keys::TAB)
        },
        plain(keys::ESCAPE),
        plain(keys::PAGE_DOWN),
        plain(keys::F11),
        with_control(K),
        with_control(keys::A),
        Key {
            alt: true,
            ..plain(keys::LEFT)
        },
        Key {
            alt_graph: true,
            ..plain(keys::A + 16)
        },
    ];
    for key in all {
        app.window(WindowEvent::Key(key));
        assert_eq!(sent(&mut app), [key]);
        app.view();
        assert!(app.is_afar() && app.focus.is_none(), "{key:?}");
        assert!(!app.line.is_full);
    }
    press_with_control(&mut app, keys::ESCAPE);
    assert_eq!(sent(&mut app), [], "it never goes there");
    assert!(!app.is_afar());
}

/// The other computer has only one keyboard to follow.
#[test]
fn the_text_field_and_a_question_here_keep_their_keys() {
    let (mut app, id) = operating(KITCHEN);
    click(&mut app, Action::Write);
    app.take_effects();
    write(&mut app, "hi");
    assert_eq!((app.editor.text(), sent(&mut app)), ("hi".into(), vec![]));
    press(&mut app, keys::ESCAPE);
    assert!(app.is_afar(), "it only leaves the field");
    press(&mut app, keys::A);
    assert_eq!(sent(&mut app).len(), 1);

    app.act(Action::Power);
    for usage in [keys::A, keys::TAB, keys::ESCAPE] {
        press(&mut app, usage);
        assert_eq!(sent(&mut app), []);
    }
    assert_eq!(app.question, None);
    assert!(app.is_afar());
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Line));
    press(&mut app, keys::A);
    assert_eq!(sent(&mut app), [], "nobody is there any more");
}

#[test]
fn before_the_first_picture_no_key_goes_there() {
    let mut app = page_of(KITCHEN);
    app.device(says_with(KITCHEN, LEVEL_OF_HANDS));
    app.change_device(DeviceChange::Operate);
    let id = id_of(&app);
    app.view();
    for state in [RemoteAway::Asks, RemoteAway::Open(What::Operate)] {
        is(&mut app, id, state);
        app.view();
        app.take_effects();
        press(&mut app, keys::ENTER);
        assert_eq!(sent(&mut app), []);
    }
}

#[test]
fn the_line_above_says_how_mouse_and_keyboard_get_on() {
    for (key, somebody, operates) in [
        (
            KITCHEN,
            "Somebody at Kitchen is using it.",
            "You operate Kitchen.",
        ),
        (
            FIRST,
            "Somebody there is using it.",
            "You operate this computer.",
        ),
    ] {
        let (mut app, _) = operating(key);
        assert_sees(&mut app, operates);
        assert_sees(&mut app, "Control + Escape leads back.");
        for (hands, text) in [
            (Hands::Slow, "The connection is slow."),
            (Hands::HandThere, somebody),
            (
                Hands::MissedClick,
                "Your last click did not count. Please click again. Until then, nothing you \
                 type arrives.",
            ),
            (
                Hands::MissedKey,
                "A key did not count. Please click where to go on. Until then, nothing you type \
                 arrives.",
            ),
            (
                Hands::MissedPart,
                "Please click where to go on. Until then, nothing you type arrives.",
            ),
        ] {
            app.view_event(0, FromView::Hands(hands));
            assert_sees(&mut app, text);
            assert!(!all_text(&mut app).contains(operates));
            // Nothing is cut off, wherever there is no room for it in the header.
            app.view_event(0, FromView::RealSize(Some(false)));
            for width in [999, 1000, 1024, 1100, 1200, 1280] {
                app.window(WindowEvent::Surface { width, height: 800 });
                assert_sees(&mut app, text);
            }
            // Without a header, too.
            app.toggle_full();
            assert_sees(&mut app, text);
            app.toggle_full();
            // In a small window, the whole sentence is above the picture.
            for (width, height) in [(800, 600), (400, 480), (320, 200)] {
                app.window(WindowEvent::Surface { width, height });
                assert_sees(&mut app, text);
            }
            app.window(WindowEvent::Surface {
                width: 1280,
                height: 800,
            });
            app.view_event(0, FromView::Hands(Hands::Fine));
            assert_sees(&mut app, operates);
        }
        app.toggle_full();
        assert!(!all_text(&mut app).contains(operates));
    }
}

/// The place is still the right one, so nobody has to click again.
#[test]
fn letters_that_a_slow_connection_has_dropped_are_named_so() {
    let (mut app, _) = operating(KITCHEN);
    let letters = "Not everything that you typed arrived. Please check the text there.";
    let somewhere = "Please click where to go on.";
    // The answer was only late.
    for hands in [Hands::Slow, Hands::Fine, Hands::MissedPart] {
        app.view_event(0, FromView::Hands(hands));
    }
    assert_sees(&mut app, somewhere);
    app.view_event(0, FromView::Hands(Hands::Slow));
    assert_sees(&mut app, "The connection is slow.");
    for (text, other) in [(letters, somewhere), (somewhere, letters)] {
        app.view_event(0, FromView::Hands(Hands::MissedPart));
        assert_sees(&mut app, text);
        assert!(!all_text(&mut app).contains(other));
    }
}

#[test]
fn whoever_only_looks_reads_nothing_about_mouse_and_keyboard() {
    let (mut app, _) = looking();
    app.view_event(0, FromView::Hands(Hands::HandThere));
    assert_sees(&mut app, "You see this screen.");
}

#[test]
fn trying_again_wants_the_same() {
    let (mut app, id) = operating(KITCHEN);
    is(&mut app, id, RemoteAway::Ended(RemoteEnd::Line));
    click(&mut app, Action::OpenAgain);
    let all = wishes(&app.take_effects());
    let what_of = |wish: &DevicesRequest| match wish {
        DevicesRequest::OpenRemote { what, instead, .. } => Some((*what, *instead)),
        _ => None,
    };
    let last = all.iter().find_map(what_of);
    assert_eq!(last, Some((What::Operate, false)));
    let id = id_of(&app);
    let refusal = RemoteRefusal::Busy("Attic".into());
    is(&mut app, id, RemoteAway::Refused(refusal));
    click(&mut app, Action::OpenAgain);
    let all = wishes(&app.take_effects());
    let last = all.iter().find_map(what_of);
    assert_eq!(last, Some((What::Operate, true)));
    let id = id_of(&app);
    is(&mut app, id, RemoteAway::Refused(RemoteRefusal::Never));
    assert_sees(&mut app, "Kitchen cannot be operated from other computers");
}

/// While this computer is operated itself, whoever does it has the letters on their keys.
#[test]
fn the_layout_travels_on_to_the_next_computer() {
    let mut app = page_of(KITCHEN);
    app.device(says_with(KITCHEN, LEVEL_OF_HANDS));
    app.device(DevicesEvent::Session(evolos_protocol::RemoteSession {
        with: "Attic".into(),
        what: What::Operate,
        layout: "german".into(),
        end: None,
    }));
    app.hands.is_far = true;
    app.change_device(DeviceChange::Operate);
    app.hands.is_far = false;
    let all = wishes(&app.take_effects());
    let is_german = |wish: &DevicesRequest| matches!(wish, DevicesRequest::OpenRemote { layout, .. } if layout == "german");
    assert!(all.iter().any(is_german), "{all:?}");
}

/// Neither the picture nor the way to it is for a model.
#[test]
fn no_model_operates_another_computer() {
    let (mut app, _) = operating(KITCHEN);
    app.view_event(0, FromView::Hands(Hands::HandThere));
    let sight = app.look_at_view(false);
    let expected = "The screen of another computer. Only the person sees it.\n";
    assert_eq!(sight, expected);
    app.take_effects();
    for call in [
        evolos_actions::Call::UseView,
        evolos_actions::Call::ChangeView,
    ] {
        app.act_in_view(call, r#"{"steps":[{"use":"OK","value":"x"}]}"#);
        let told = told(&app.take_effects(), 0);
        let is_used = |one: &ToView| {
            matches!(
                one,
                ToView::Use { .. } | ToView::Value(_) | ToView::Read | ToView::Key { .. }
            )
        };
        assert!(!told.iter().any(is_used), "{told:?}");
    }
    // The question of the person is about the page, and a model reads none of it.
    app.act(Action::BackToChat);
    let sight = app.look_at_view(false);
    assert!(!sight.contains("Kitchen"), "{sight}");
}
