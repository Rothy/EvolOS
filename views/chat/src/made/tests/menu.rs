use super::*;
use crate::kept::SETUP;
use evolos_protocol::{ViewsEvent, ViewsRequest};

fn thing(title: &str) -> String {
    format!(r#"{{"title":"{title}","content":[{{"text":"This is {title}"}}]}}"#)
}

fn build(app: &mut App, title: &str) {
    app.act(Action::BackToChat);
    click(app, Action::Build);
    write(app, "something new");
    press(app, keys::ENTER);
    answer(app, &thing(title), End::Finished);
}

/// The names in the menu from the top.
fn menu(app: &mut App) -> Vec<String> {
    let views = app.kept.sorted(app.setup.clock.on_the_wall());
    views.iter().map(|view| view.name.clone()).collect()
}

fn id(app: &App, name: &str) -> u32 {
    app.kept.named(name).expect(name)
}

fn saved(effects: Vec<Effect>) -> usize {
    let is_last =
        |effect: &Effect| matches!(effect, Effect::Views(ViewsRequest::Save { last: true, .. }));
    effects.iter().filter(|effect| is_last(effect)).count()
}

#[test]
fn both_menus_open_and_close_together() {
    for size in [(1920, 1080), (1366, 768), (800, 600)] {
        let mut app = with_view(VIEW);
        press(&mut app, keys::ESCAPE);
        let (width, height) = size;
        app.window(WindowEvent::Surface { width, height });
        click(&mut app, Action::ToggleCells);
        assert!(shows(&mut app, "Views") && shows(&mut app, "Cells"));
        assert!(shows(&mut app, "Thing") && shows(&mut app, "Setup"));
        press(&mut app, keys::ESCAPE);
        assert!(!shows(&mut app, "Views") && !shows(&mut app, "Cells"));
    }
}

#[test]
fn a_new_view_is_in_the_menu_and_opens_from_there() {
    let mut app = started();
    build(&mut app, "Amazon");
    build(&mut app, "Weather");
    assert_eq!(menu(&mut app), ["Weather", "Amazon"]);
    app.act(Action::ForgetChat);
    let (amazon, weather) = (id(&app, "amazon"), id(&app, "weather"));
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenKept(amazon));
    assert_eq!(app.view, View::Made(Origin::Kept(amazon)));
    assert!(shows(&mut app, "This is Amazon") && !shows(&mut app, "Cells"));
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenKept(SETUP));
    assert_eq!(app.view, View::Setup);
    assert_eq!(menu(&mut app)[0], "Amazon");
    app.act(Action::OpenKept(weather));
    app.act(Action::BackToChat);
    app.act(Action::OpenKept(weather));
    assert_eq!(menu(&mut app)[0], "Weather");
    assert!(
        app.messages.is_empty(),
        "the menu writes nothing into the chat"
    );
}

#[test]
fn the_name_alone_opens_a_view_without_a_model() {
    let mut app = started();
    build(&mut app, "Amazon");
    app.act(Action::ForgetChat);
    let amazon = View::Made(Origin::Kept(id(&app, "amazon")));
    app.model(ModelEvent::Unavailable("it is gone".into()));
    for text in ["amazon", "open amazon", "show me my amazon view"] {
        app.act(Action::BackToChat);
        app.take_effects();
        write(&mut app, text);
        press(&mut app, keys::ENTER);
        assert_eq!(app.view, amazon, "{text}");
        assert!(app.editor.is_blank());
        assert_eq!(saved(app.take_effects()), 0, "no stick is there");
    }
}

#[test]
fn the_keyboard_reaches_the_menu() {
    let mut app = started();
    build(&mut app, "Amazon");
    press(&mut app, keys::ESCAPE);
    for text in ["show views", "which views do i have"] {
        press(&mut app, keys::ESCAPE);
        write(&mut app, text);
        press(&mut app, keys::ENTER);
        assert!(shows(&mut app, "Views"), "{text}");
    }
    press(&mut app, keys::ENTER);
    assert_eq!(app.view, View::Made(Origin::Message(1)));
}

#[test]
fn openings_reach_the_stick_when_it_is_there() {
    let mut app = started();
    build(&mut app, "Amazon");
    app.views_connected();
    assert_eq!(saved(app.take_effects()), 0);
    app.views(ViewsEvent::AllSent);
    assert_eq!(saved(app.take_effects()), 1);
    app.act(Action::OpenKept(SETUP));
    assert_eq!(saved(app.take_effects()), 0, "its place is fixed");
}

/// Where the menu shows this.
fn place(app: &App, action: Action) -> evolos_elements::paint::Rect {
    let mut hits = app.hits.iter();
    hits.find(|(_, hit)| *hit == action).expect("in the menu").0
}

#[test]
fn what_a_person_uses_is_at_the_top_and_what_sets_up_evolos_at_the_bottom() {
    for (width, height) in [(1920, 1080), (1366, 768), (800, 600)] {
        let mut app = started();
        app.window(WindowEvent::Surface { width, height });
        for name in ["Amazon", "Weather", "Notes", "Maps", "Mail", "News"] {
            build(&mut app, name);
        }
        click(&mut app, Action::ToggleCells);
        app.view();
        let newest = app.kept.sorted(app.setup.clock.on_the_wall())[0].id;
        let chat = place(&app, Action::OpenChat);
        let first = place(&app, Action::OpenKept(newest));
        let tasks = place(&app, Action::OpenTasks);
        let music = place(&app, Action::OpenMusic);
        assert!(chat.y == tasks.y && chat.y == music.y);
        assert!(chat.x < tasks.x && tasks.x < music.x);
        let upcycling = place(&app, Action::OpenUpcycling);
        assert!(upcycling.x == chat.x && upcycling.y > chat.y);
        assert!(first.x > upcycling.x && first.y == upcycling.y);
        let setup = place(&app, Action::OpenKept(SETUP));
        let devices = place(&app, Action::OpenDevices);
        let automation = place(&app, Action::OpenAutomation);
        assert!(setup.x == chat.x && setup.y == devices.y && setup.y == automation.y);
        assert!(setup.x < devices.x && devices.x < automation.x);
        assert!(height as i32 - setup.bottom() < 30);

        app.window(WindowEvent::Pointer {
            x: chat.x as u32,
            y: chat.y as u32,
            pressed: false,
        });
        app.window(WindowEvent::Wheel(-9));
        app.view();
        assert_eq!(place(&app, Action::OpenKept(SETUP)), setup, "it stays");
    }
}

#[test]
fn the_menu_leads_to_the_chat_and_to_the_devices() {
    let mut app = with_view(VIEW);
    assert!(matches!(app.view, View::Made(_)));
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenDevices);
    assert_eq!(app.view, View::Devices);
    press(&mut app, keys::ESCAPE);
    assert!(matches!(app.view, View::Made(_)));
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenChat);
    assert_eq!(app.view, View::Chat);
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenChat);
    assert!(app.view == View::Chat && !shows(&mut app, "Cells"));
}
