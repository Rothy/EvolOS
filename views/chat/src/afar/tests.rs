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
    Choice, Contact, DevicesEvent, FromManager, FromView, LEVEL_OF_SCREEN, ManagerInfo, PcSays,
    PcState, RemoteChoice, ToManager, UnitInfo, UpdateState, ViewKind, WindowEvent,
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
    DevicesEvent::Pc {
        key,
        says: Ok(PcSays {
            version: "0.8.0".into(),
            level: LEVEL_OF_SCREEN,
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
fn whoever_only_looks_opens_the_menu_here() {
    let (mut app, id) = looking();
    press(&mut app, keys::MENU);
    assert!(app.shown.is_some());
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
        (Choice, "Somebody at Kitchen changed what others may do"),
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

/// Nobody operates another computer from here yet.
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
