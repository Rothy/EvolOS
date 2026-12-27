mod menu;
mod parts;

use super::{open::MOST_OPEN, *};
use alloc::{format, string::ToString};
use core::time::Duration;
use evolos_elements::paint::{Item, Shape};
use evolos_protocol::{Key, ModelEvent, TimeEvent, TimeSource, WindowEvent, keys};
use evolos_setup::{Action as Change, Section};

use crate::{
    app::{
        Effect, Model,
        tests::{click, done, is_shown, press, ready, say, started, text, write},
    },
    view::HEADER,
};

const VIEW: &str = r#"{"title":"Thing","values":{"a":1},"content":[{"text":"= {a}"},{"button":"B","do":"a += 1"}]}"#;
const COUNTS: &str = r#"{"title":"Seconds","values":{"a":0},"content":[{"text":"= {a}"},{"button":"B","do":"a = 0"}],"every second":"a += 1"}"#;
const EVERY_ELEMENT: &str = include_str!("../../../made/examples/every-element.json");
const WISH: &str = "i need a flibber";

fn has_focus(app: &App) -> bool {
    match &app.open.last().unwrap().content {
        Content::Here(screen) => screen.has_focus(),
        Content::Cell(_) => false,
    }
}

fn texts(app: &mut App) -> Vec<String> {
    let shown = app.view().into_iter().filter_map(|item| match item.shape {
        Shape::Text { text, .. } => Some(text),
        _ => None,
    });
    shown.collect()
}

fn shows(app: &mut App, text: &str) -> bool {
    texts(app).join(" ").contains(text)
}

/// The model answers the last question with this.
fn answer(app: &mut App, description: &str, end: End) {
    app.model(text(0, description));
    app.model(done(0, end, 90));
    app.view();
}

fn with_view(description: &str) -> App {
    let mut app = started();
    write(&mut app, WISH);
    press(&mut app, keys::ENTER);
    answer(&mut app, description, End::Finished);
    app.take_effects();
    app
}

fn change(app: &mut App, text: &str) {
    click(app, Action::OpenChange);
    write(app, text);
    press(app, keys::ENTER);
}

fn view(chat: u32) -> Effect {
    Effect::Model(ModelRequest::View { chat })
}

/// Without the ready-made views, which have their own tests.
fn asked(app: &mut App) -> Vec<Effect> {
    let mut effects = app.take_effects();
    effects.retain(|effect| !matches!(effect, Effect::Model(ModelRequest::Form { .. })));
    effects
}

#[test]
fn a_wish_grows_into_a_view_and_opens() {
    let mut app = started();
    write(&mut app, WISH);
    press(&mut app, keys::ENTER);
    assert_eq!(asked(&mut app), [view(0), say(0, WISH)]);
    assert!(shows(&mut app, "Building. Reading your message."));
    assert!(is_shown(&mut app, Action::Stop));
    for letter in VIEW.chars() {
        app.model(text(0, &letter.to_string()));
        let shown = texts(&mut app);
        assert!(
            !shown.iter().any(|text| text.contains(['{', '"', ':'])),
            "{shown:?}"
        );
    }
    assert!(shows(&mut app, "Thing") && shows(&mut app, "Building. 2 parts so far."));
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.view, View::Made(Origin::Message(1)));
    assert!(shows(&mut app, "A view you asked for") && shows(&mut app, "= 1"));
    assert!(is_shown(&mut app, Action::ToggleCells), "the header stays");

    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 2"));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    assert!(shows(&mut app, "Thing") && !shows(&mut app, "beginning"));
    click(&mut app, Action::OpenView(1));
    assert!(shows(&mut app, "= 2"), "it keeps its values");
    click(&mut app, Action::BackToChat);
    write(&mut app, "hello");
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), [say(0, "hello")]);
    assert!(app.messages[3].view.is_none());
}

#[test]
fn a_button_turns_the_next_message_into_a_wish() {
    let mut app = started();
    click(&mut app, Action::Build);
    assert!(shows(&mut app, "What do you need?"));
    press(&mut app, keys::ESCAPE);
    assert!(shows(&mut app, "Write a message"));
    click(&mut app, Action::Build);
    click(&mut app, Action::Build);
    assert!(!app.builds);
    click(&mut app, Action::Build);
    write(&mut app, "network");
    press(&mut app, keys::ENTER);
    assert_eq!(asked(&mut app), [view(0), say(0, "network")]);
    assert!(!app.builds, "only for one message");
    write(&mut app, "next");
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), []);
    app.model(ModelEvent::Unavailable("it is gone".into()));
    assert!(!is_shown(&mut app, Action::Build));
}

#[test]
fn a_view_waits_for_a_user_who_does_something_else() {
    type Other = fn(&mut App);
    let others: [(Other, View); 4] = [
        (|app| write(app, "next"), View::Chat),
        (|app| app.act(Action::Power), View::Chat),
        (|app| app.act(Action::ToggleCells), View::Chat),
        (|app| app.act(Action::Open(Section::Zone)), View::Setup),
    ];
    for (other, view) in others {
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        other(&mut app);
        answer(&mut app, VIEW, End::Finished);
        assert_eq!(app.view, view);
        app.act(Action::OpenView(1));
        assert!(shows(&mut app, "= 1"));
    }
}

#[test]
fn setup_leads_back_to_the_open_view() {
    let mut app = with_view(VIEW);
    click(&mut app, Action::Open(Section::Keyboard));
    assert_eq!(app.view, View::Setup);
    app.change(Change::Close);
    assert_eq!(app.view, View::Made(Origin::Message(1)));
    app.view();
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 2"));
}

#[test]
fn a_failed_view_can_be_tried_again() {
    let half = &VIEW[..60];
    for (description, end, reason) in [
        (
            "no",
            End::Finished,
            "The model did not write a complete view.",
        ),
        (
            r#"{"title":"T","plan":".","values":{},"computed":{},"content":[{"big":""}]}"#,
            End::Finished,
            "The model ended before the view had content.",
        ),
        (half, End::Stopped, "Stopped before the view was complete."),
        (half, End::TooLong, "The view became too long."),
    ] {
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        answer(&mut app, description, end);
        assert_eq!(app.view, View::Chat);
        assert!(!shows(&mut app, "{") && shows(&mut app, reason));
        app.take_effects();
        click(&mut app, Action::TryAgain);
        assert_eq!(asked(&mut app), [view(0), say(0, WISH)]);
        assert_eq!(app.messages.len(), 2);
        answer(&mut app, VIEW, End::Finished);
        assert_eq!(app.view, View::Made(Origin::Message(1)));
    }
    let mut app = started();
    app.ask_view(WISH.into(), None, false);
    answer(&mut app, "", End::Full);
    assert!(shows(&mut app, "no room") && !is_shown(&mut app, Action::TryAgain));
    app.model(ModelEvent::Loading(3));
    assert!(!is_shown(&mut app, Action::TryAgain));
}

#[test]
fn a_view_without_room_leaves_room_for_questions() {
    let mut app = started();
    app.ask_view(WISH.into(), None, false);
    answer(&mut app, "", End::Full);
    assert!(!app.status().1 && !app.is_full());
    app.take_effects();
    write(&mut app, "hello");
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), [say(0, "hello")]);
    answer(&mut app, "", End::Full);
    assert!(app.is_full(), "this was a question");
}

fn asked_in_words() -> [Effect; 3] {
    let text = "Answer in words. I do not want a tool.
My question: "
        .into();
    let facts = Effect::Model(ModelRequest::Facts { chat: 0, text });
    let words = Effect::Model(ModelRequest::Words { chat: 0 });
    [words, facts, say(0, WISH)]
}

#[test]
fn a_wish_can_become_a_question_while_the_view_is_built() {
    for (description, end, stays) in [
        ("", End::Stopped, false),
        (&VIEW[..40], End::Stopped, false),
        // The model was faster than the button.
        (VIEW, End::Finished, true),
    ] {
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        app.take_effects();
        click(&mut app, Action::AnswerInstead);
        let stop = Effect::Model(ModelRequest::Stop);
        assert_eq!(app.take_effects(), [stop]);
        assert!(!is_shown(&mut app, Action::AnswerInstead));
        assert!(shows(&mut app, "Stopping. The answer comes next."));
        answer(&mut app, description, end);
        assert_eq!(app.take_effects(), asked_in_words());
        assert_eq!(app.view, View::Chat);
        assert_eq!(app.messages.len(), if stays { 4 } else { 2 });
        assert!(app.is_answering() && app.messages.last().unwrap().view.is_none());
        answer(&mut app, "Hi", End::Finished);
        assert!(shows(&mut app, "Hi") && app.take_effects().is_empty());
    }
    let mut app = started();
    app.ask_view(WISH.into(), None, false);
    click(&mut app, Action::AnswerInstead);
    app.model(ModelEvent::Loading(3));
    assert!(!is_shown(&mut app, Action::AnswerInstead));
    app.model(ready(0));
    app.take_effects();
    click(&mut app, Action::AnswerInstead);
    assert_eq!(app.take_effects(), asked_in_words());
}

#[test]
fn a_wish_can_become_a_question_afterwards() {
    for end in [End::Stopped, End::Finished, End::Full, End::TooLong] {
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        answer(&mut app, "", end);
        app.take_effects();
        click(&mut app, Action::AnswerInstead);
        assert_eq!(app.take_effects(), asked_in_words());
        assert_eq!(app.messages.len(), 2);
        assert!(app.messages[1].view.is_none());
    }
    let mut app = with_view(VIEW);
    press(&mut app, keys::ESCAPE);
    click(&mut app, Action::AnswerInstead);
    assert_eq!(app.take_effects(), asked_in_words());
    assert!(app.messages.len() == 4 && is_shown(&mut app, Action::OpenView(1)));
    assert!(!is_shown(&mut app, Action::AnswerInstead));
    app.act(Action::AnswerInstead);
    assert_eq!(app.take_effects(), []);

    let mut app = with_view(VIEW);
    change(&mut app, "more");
    app.act(Action::BackToChat);
    assert!(!is_shown(&mut app, Action::AnswerInstead), "it is a change");
    app.model(done(0, End::Stopped, 90));
    assert!(!is_shown(&mut app, Action::AnswerInstead));
}

#[test]
fn a_change_leaves_the_old_view_until_the_new_one_is_ready() {
    let mut app = with_view(VIEW);
    press(&mut app, keys::ENTER);
    change(&mut app, "more");
    let effects = app.take_effects();
    assert_eq!(
        (&effects[0], &effects[2..]),
        (&view(0), &[say(0, "more")][..])
    );
    let open = ModelRequest::Open {
        chat: 0,
        text: VIEW.into(),
    };
    assert_eq!(effects[1], Effect::Model(open));
    app.model(text(0, "{\"title\": \"Oth"));
    assert!(shows(&mut app, "Building the new view."));
    press(&mut app, keys::ESCAPE);
    app.act(Action::OpenView(1));
    app.view();
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 3"), "the old view can be used");
    click(&mut app, Action::Stop);
    app.model(done(0, End::Stopped, 90));
    assert_eq!(app.view, View::Made(Origin::Message(1)));
    assert!(shows(&mut app, "Stopped before the view was complete."));

    click(&mut app, Action::TryAgain);
    assert_eq!(app.messages.len(), 4);
    answer(&mut app, &VIEW.replace("Thing", "Other"), End::Finished);
    assert_eq!(app.view, View::Made(Origin::Message(3)));
    assert!(shows(&mut app, "Other") && shows(&mut app, "= 1"));
    app.act(Action::OpenView(1));
    assert!(shows(&mut app, "Thing") && shows(&mut app, "= 3"));

    change(&mut app, "again");
    click(&mut app, Action::OpenChange);
    write(&mut app, "and");
    answer(&mut app, VIEW, End::Finished);
    assert_eq!(
        app.view,
        View::Made(Origin::Message(1)),
        "the user writes something"
    );
    click(&mut app, Action::OpenView(5));
    assert_eq!(app.view, View::Made(Origin::Message(5)));
}

#[test]
fn a_change_starts_from_the_tidied_view() {
    let useless = r#"{"button":"Useless","do":"b = 1"},{"text":"= {a}"}"#;
    let untidy = VIEW.replace(r#"{"text":"= {a}"}"#, useless);
    let untidy = untidy.replace(r#""a":1"#, r#""a":1,"b":0"#);
    let mut app = with_view(&untidy);
    assert!(shows(&mut app, "= 1") && !shows(&mut app, "Useless"));
    assert_eq!(app.messages[1].text, tidy(&untidy).unwrap());
    change(&mut app, "more");
    let is_untidy = |effect: &Effect| format!("{effect:?}").contains("Useless");
    assert!(!app.take_effects().iter().any(is_untidy));

    let mut again = App::new();
    again.model_connected();
    for (user, text) in [(true, WISH), (false, &untidy)] {
        again.model(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: !user,
        });
    }
    assert_eq!(again.messages[1].text, app.messages[1].text);
}

#[test]
fn only_the_last_views_keep_their_values() {
    let mut app = started();
    for _ in 0..=MOST_OPEN {
        app.ask_view(WISH.into(), None, false);
        answer(&mut app, VIEW, End::Finished);
        press(&mut app, keys::ENTER);
        app.act(Action::BackToChat);
    }
    assert_eq!(app.open.len(), MOST_OPEN);
    app.act(Action::OpenView(3));
    assert!(shows(&mut app, "= 2"));
    app.act(Action::BackToChat);
    let card = app.card(1).unwrap();
    assert_eq!(card.note, "It starts from the beginning");
    app.act(Action::OpenView(1));
    assert!(shows(&mut app, "= 1"));
    app.act(Action::ForgetChat);
    assert!(app.open.is_empty() && app.view == View::Chat);
    app.act(Action::OpenView(1));
    app.view();
}

#[test]
fn a_new_program_shows_views_and_no_descriptions() {
    let mut app = App::new();
    let (width, height) = (800, 600);
    app.window(WindowEvent::Surface { width, height });
    app.model_connected();
    let fenced = format!("```json\n{VIEW}\n```");
    for (text, last, end, view) in [
        (WISH, true, End::Finished, false),
        (&VIEW[..1], false, End::Finished, true),
        (&VIEW[1..], true, End::Finished, true),
        (&VIEW[..70], true, End::Interrupted, true),
        (&fenced, true, End::Finished, true),
        ("Text", true, End::Finished, false),
        ("", true, End::Stopped, true),
    ] {
        app.model(ModelEvent::History {
            user: text == WISH,
            text: text.into(),
            last,
            end,
            view,
        });
    }
    app.model(ready(0));
    assert!(!shows(&mut app, "{") && shows(&mut app, "Interrupted before"));
    assert!(shows(&mut app, "Stopped before") && shows(&mut app, "Text"));
    assert_eq!(app.view, View::Chat, "nothing opens by itself");
    app.act(Action::OpenView(1));
    assert!(shows(&mut app, "= 1"));
    app.act(Action::OpenView(3));
    assert!(shows(&mut app, "= 1") && shows(&mut app, "Thing"));
}

#[test]
fn an_answer_that_only_looks_like_a_view_stays_text() {
    for answer in [r#"{"title": "A", "year": 1999}"#, r#"{"title": "#, VIEW] {
        let mut app = App::new();
        let (width, height) = (800, 600);
        app.window(WindowEvent::Surface { width, height });
        app.model_connected();
        for (user, text) in [(true, "write some json"), (false, answer)] {
            app.model(ModelEvent::History {
                user,
                text: text.into(),
                last: true,
                end: End::Finished,
                view: false,
            });
        }
        app.model(ready(0));
        assert_eq!(app.messages[1].text, answer);
        assert!(app.messages[1].view.is_none() && shows(&mut app, "{"));
    }
}

#[test]
fn a_view_counts_seconds_with_and_without_a_known_time() {
    let mut app = with_view(COUNTS);
    assert_eq!(app.rest(), Some(Duration::from_secs(1)));
    for milliseconds in [1000, 2000, 2400] {
        app.tick(Duration::from_millis(milliseconds));
    }
    assert!(shows(&mut app, "= 2"));
    assert_eq!(app.rest(), Some(Duration::from_millis(600)));
    app.act(Action::BackToChat);
    app.tick(Duration::from_secs(3));
    app.act(Action::OpenView(1));
    assert!(
        shows(&mut app, "= 3"),
        "it counts while the user is elsewhere"
    );

    let (started, source) = (1_798_124_670_000, TimeSource::Network);
    app.setup.clock.event(TimeEvent::Time { started, source });
    for seconds in 4..=6 {
        app.tick(Duration::from_secs(seconds));
    }
    let count = |app: &mut App| {
        let texts = texts(app);
        texts
            .iter()
            .find_map(|text| text.strip_prefix("= ")?.parse::<u32>().ok())
    };
    assert!(count(&mut app).is_some_and(|count| (4..=6).contains(&count)));
    assert_eq!(with_view(VIEW).rest(), None, "nothing would change");
}

#[test]
fn the_tab_key_reaches_everything_and_comes_back() {
    let mut app = with_view(EVERY_ELEMENT);
    assert!(has_focus(&app));
    let mut around = Vec::new();
    for _ in 0..100 {
        press(&mut app, keys::TAB);
        around.extend(app.focus);
        assert!(
            app.focus.is_none() || !has_focus(&app),
            "one place at a time"
        );
    }
    let stops: Vec<Action> = app.stops.iter().map(|stop| stop.action).collect();
    assert!(stops.contains(&Action::OpenChange) && stops.contains(&Action::BackToChat));
    assert_eq!(around[..stops.len()], stops);
    press(&mut app, keys::ESCAPE);
    app.act(Action::OpenView(1));
    app.view();
    let back = Key {
        usage: keys::TAB,
        shift: true,
        ..Key::default()
    };
    app.window(WindowEvent::Key(back));
    app.view();
    assert_eq!(app.focus, stops.last().copied());
}

#[test]
fn a_change_is_written_above_the_view() {
    let mut app = with_view(VIEW);
    app.view();
    let place = |app: &mut App| {
        let shown = app.view().into_iter();
        let mut text = shown.filter(
            |item| matches!(&item.shape, Shape::Text { text, .. } if text.starts_with("= ")),
        );
        text.next().unwrap().visible
    };
    let before = place(&mut app);
    click(&mut app, Action::OpenChange);
    write(&mut app, "mo");
    assert_eq!(place(&mut app), before, "the view keeps its size");
    press(&mut app, keys::TAB);
    assert_eq!(app.focus, Some(Action::Change));
    press(&mut app, keys::ESCAPE);
    assert!(app.view == View::Made(Origin::Message(1)) && !is_shown(&mut app, Action::WriteChange));
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert!(shows(&mut app, "= 2"), "the keys belong to the view again");

    click(&mut app, Action::OpenChange);
    write(&mut app, "re");
    press(&mut app, keys::ENTER);
    assert!(!is_shown(&mut app, Action::WriteChange));
    assert_eq!(app.messages[2].text, "more", "it was still there");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

#[test]
fn the_field_for_a_change_covers_the_view() {
    let buttons = r#"{"button":"B","do":"a += 1"},"#.repeat(30);
    let mut app = with_view(&VIEW.replace(r#"{"text":"#, &format!("{buttons}{}", r#"{"text":"#)));
    app.act(Action::OpenChange);
    app.view();
    let field = app
        .hits
        .iter()
        .find(|(_, action)| *action == Action::Nothing);
    let area = field.unwrap().0;
    for (x, y) in [(area.x + 2, area.y + 2), (area.x + 2, area.bottom() - 2)] {
        for pressed in [false, true, false] {
            let (x, y) = (x as u32, y as u32);
            app.window(WindowEvent::Pointer { x, y, pressed });
            app.view();
        }
    }
    assert!(!has_focus(&app));
    app.act(Action::OpenChange);
    app.window(WindowEvent::Wheel(-1000));
    assert!(shows(&mut app, "= 1"));
}

#[test]
fn any_input_and_any_size_are_survived() {
    let mut app = with_view(EVERY_ELEMENT);
    let mut seed = 7u32;
    for round in 0..4000u32 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [a, b, c, d] = seed.to_be_bytes().map(u32::from);
        match a % 9 {
            0..=2 => app.window(WindowEvent::Pointer {
                x: b * 5,
                y: c * 3,
                pressed: d % 2 == 0,
            }),
            3 => app.window(WindowEvent::Wheel(b as i32 - 128)),
            4 if round % 9 == 0 => app.window(WindowEvent::Surface {
                width: [0, 1, 320, 800, 1920][b as usize % 5],
                height: [0, 1, 200, 600, 1080][c as usize % 5],
            }),
            5 => app.tick(Duration::from_millis(u64::from(round) * 300)),
            6 if app.is_answering() => {
                let end = [End::Finished, End::Stopped][b as usize % 2];
                let description = [VIEW, "{\"title\"", COUNTS][c as usize % 3];
                app.model(text(app.chat, description));
                app.model(done(app.chat, end, 90));
            }
            6 if app.model == Model::Clearing => app.model(ready(app.chat)),
            6 => app.act(Action::OpenView(b as usize % 8)),
            7 => app.act(Action::AnswerInstead),
            _ => press(&mut app, (d % 0x54) as u8),
        }
        app.view();
        app.take_effects();
    }
}

#[test]
fn a_made_view_never_draws_over_the_header() {
    for (width, height) in [(1920, 1080), (800, 600), (320, 200), (200, 100)] {
        let mut app = with_view(EVERY_ELEMENT);
        app.window(WindowEvent::Surface { width, height });
        let is_above = |item: &Item| item.visible.y < HEADER;
        for _ in 0..40 {
            let items = app.view();
            let above = items.iter().filter(|item| is_above(item)).count();
            app.window(WindowEvent::Wheel(-3));
            let items = app.view();
            assert_eq!(items.iter().filter(|item| is_above(item)).count(), above);
            app.on_screen(|screen, _| screen.step(true));
        }
    }
}
