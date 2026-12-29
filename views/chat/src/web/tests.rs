use super::*;
use crate::{
    app::{
        View,
        tests::{caused, click, done, enter, flash, is_shown, press, ready, started, text},
    },
    hosted::tests::{closed, opened, paint, told},
    wish::tests::{online, time},
};
use evolos_protocol::{
    End, Key, ModelEvent, ModelRequest, ViewsEvent, ViewsRequest, WebRequest, keys,
};

fn get(id: u32, address: &str) -> Effect {
    Effect::Web(
        0,
        WebRequest::Get {
            id,
            address: address.into(),
        },
    )
}

fn allowed(effects: &[Effect]) -> Vec<&str> {
    let sites = effects.iter().filter_map(|effect| match effect {
        Effect::Setup(Request::Network(NetworkRequest::AllowSite(site))) => Some(&site[..]),
        _ => None,
    });
    sites.collect()
}

fn load(id: u32, address: &str) -> FromView {
    FromView::Load {
        id,
        address: address.into(),
    }
}

fn link(address: &str) -> FromView {
    FromView::Open {
        address: address.into(),
    }
}

fn connected() -> App {
    let mut app = started();
    app.setup.network = vec![online()];
    app.setup.clock.event(time());
    app.network_connected();
    app.views_connected();
    app.views(ViewsEvent::AllSent);
    app.web_connected(0);
    caused(&mut app);
    app
}

/// The connection brings a page, and the view draws it.
fn arrives(app: &mut App, file: u32, number: u32, address: &str, title: &str) {
    app.view_event(0, load(number, address));
    let effects = caused(app);
    assert!(effects.contains(&get(file, address)), "{effects:?}");
    let kind = "text/html".into();
    app.web(0, WebEvent::Found { id: file, kind });
    let data = b"<p>".to_vec();
    app.web(0, WebEvent::Data { id: file, data });
    app.web(0, WebEvent::Done { id: file });
    assert_eq!(told(&caused(app), 0).len(), 3);
    app.view_event(0, FromView::Title(title.into()));
    paint(app, 0);
    app.view();
}

fn opens(app: &mut App, text: &str) {
    enter(app, text);
    click(app, Action::Agree);
}

fn with_page() -> App {
    let mut app = connected();
    opens(&mut app, "open example.com");
    caused(&mut app);
    app.view();
    arrives(&mut app, 1, 1, "https://example.com/", "Example");
    app
}

#[test]
fn nothing_is_loaded_before_the_person_agrees() {
    let mut app = connected();
    enter(&mut app, "example.com");
    assert_eq!(app.question, Some(Question::Sites));
    assert_eq!(app.focus, Some(Action::Cancel));
    assert_eq!(caused(&mut app), []);
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, &app.web.asked), (None, &None));
    assert_eq!(app.editor.text(), "example.com", "nothing typed is lost");
    assert_eq!(caused(&mut app), []);

    press(&mut app, keys::ENTER);
    click(&mut app, Action::Agree);
    assert!(matches!(app.view, View::Made(Origin::Kept(_))));
    let effects = caused(&mut app);
    assert_eq!(opened(&effects), [0]);
    assert_eq!(allowed(&effects), ["example.com"]);
    let open = ToView::Open {
        address: "https://example.com/".into(),
        scripts: false,
    };
    assert_eq!(told(&effects, 0)[0], open);
    assert!(app.messages.is_empty(), "no model hears of it");
}

#[test]
fn a_page_becomes_a_view_with_its_first_picture() {
    let mut app = connected();
    opens(&mut app, "https://www.example.com");
    assert_eq!(app.kept.called("example"), None);
    caused(&mut app);
    app.view();
    arrives(&mut app, 1, 7, "https://www.example.com/", "Example: home");
    let id = app.kept.called("example").expect("in the menu");
    assert_eq!(app.kept.get(id).unwrap().sites, ["example.com"]);
    let effects = caused(&mut app);
    assert!(told(&effects, 0).contains(&ToView::Shown));

    let mut again = connected();
    again.views_connected();
    for effect in effects {
        if let Effect::Views(ViewsRequest::Save { place, data, last }) = effect {
            again.views(ViewsEvent::Content { place, data, last });
        }
    }
    again.views(ViewsEvent::AllSent);
    enter(&mut again, "open example");
    assert_eq!(again.question, None, "the person agreed to it before");
    let effects = caused(&mut again);
    assert_eq!(opened(&effects), [0]);
    assert_eq!(allowed(&effects), ["example.com"]);
}

#[test]
fn a_page_without_a_picture_leaves_nothing_behind() {
    let mut app = connected();
    opens(&mut app, "example.com");
    caused(&mut app);
    app.view_event(
        0,
        FromView::Unused(Key {
            usage: keys::ESCAPE,
            ..Key::default()
        }),
    );
    click(&mut app, Action::NewChat);
    let effects = caused(&mut app);
    let forget = Effect::Setup(Request::Network(NetworkRequest::ForgetSites));
    assert!(effects.contains(&forget));
    let saves = effects.iter().any(|it| matches!(it, Effect::Views(_)));
    assert!(!saves, "{effects:?}");
    assert_eq!(app.kept.at("https://example.com/"), None);
}

#[test]
fn a_link_to_another_site_asks_first() {
    let mut app = with_page();
    caused(&mut app);
    app.view_event(0, link("http://example.com/b"));
    let address = "https://example.com/b";
    let effects = caused(&mut app);
    let open = ToView::Open {
        address: address.into(),
        scripts: false,
    };
    assert!(told(&effects, 0).contains(&open));
    arrives(&mut app, 2, 2, address, "B");
    assert!(app.kept.called("b").is_none(), "the view keeps its name");

    for address in ["mailto:a@example.com", "javascript:1", "https://10.0.0.1/"] {
        app.view_event(0, link(address));
        assert_eq!(app.question, None, "{address}");
    }
    app.view_event(0, link("https://other.example/c"));
    assert_eq!(app.question, Some(Question::Sites));
    assert_eq!(allowed(&caused(&mut app)), [""; 0]);
    click(&mut app, Action::Agree);
    assert_eq!(allowed(&caused(&mut app)), ["other.example"]);
    assert!(app.shows_page(|page| page.shown() == "other.example/c"));
    let id = app.kept.called("example").unwrap();
    let sites = &app.kept.get(id).unwrap().sites;
    assert_eq!(sites, &["example.com"], "only for now");
    app.view();
    arrives(&mut app, 3, 3, "https://other.example/c", "C");

    click(&mut app, Action::PreviousPage);
    assert!(app.shows_page(|page| page.shown() == "example.com/b"));
    app.previous_page();
    assert!(app.shows_page(|page| page.shown() == "example.com"));
    assert!(!is_shown(&mut app, Action::PreviousPage));
}

#[test]
fn a_page_in_the_background_opens_nothing() {
    let mut app = with_page();
    click(&mut app, Action::BackToChat);
    caused(&mut app);
    app.view_event(0, link("https://example.com/b"));
    app.view_event(0, link("https://other.example/"));
    app.view_event(3, link("https://example.com/b"));
    assert!(app.shows_page(|page| page.shown() == "example.com"));
    assert_eq!((app.question, app.view), (None, View::Chat));
}

#[test]
fn missing_files_come_after_a_question() {
    let mut app = with_page();
    assert!(!is_shown(&mut app, Action::AskForFiles));
    caused(&mut app);
    app.view_event(0, load(2, "https://files.example/a.png"));
    let failed = ToView::Failed { id: 2 };
    assert_eq!(told(&caused(&mut app), 0), [failed]);
    click(&mut app, Action::AskForFiles);
    assert_eq!(app.focus, Some(Action::Cancel));
    click(&mut app, Action::Agree);
    assert_eq!(allowed(&caused(&mut app)), ["files.example"]);
    arrives(&mut app, 2, 3, "https://example.com/", "Example");
    app.view_event(0, load(4, "https://files.example/a.png"));
    let effects = caused(&mut app);
    assert!(effects.contains(&get(3, "https://files.example/a.png")));
    let id = app.kept.called("example").unwrap();
    let sites = &app.kept.get(id).unwrap().sites;
    assert_eq!(sites, &["example.com", "files.example"], "and for good");
}

#[test]
fn a_page_that_moved_says_where_to() {
    let mut app = connected();
    opens(&mut app, "example.com");
    caused(&mut app);
    app.view_event(0, load(1, "https://example.com/"));
    caused(&mut app);
    let address = "https://www.example.com/a".into();
    app.web(0, WebEvent::Moved { id: 1, address });
    let effects = caused(&mut app);
    assert!(effects.contains(&get(2, "https://www.example.com/a")));
    let address = "https://other.example/".into();
    app.web(0, WebEvent::Moved { id: 2, address });
    assert_eq!(told(&caused(&mut app), 0), [ToView::Failed { id: 1 }]);
    click(&mut app, Action::FollowMove);
    assert_eq!(allowed(&caused(&mut app)), ["other.example"]);
    assert!(app.shows_page(|page| page.state == State::Opening));
}

#[test]
fn a_crash_ends_only_the_view() {
    let mut app = with_page();
    caused(&mut app);
    app.view_event(0, load(2, "https://example.com/a.png"));
    caused(&mut app);
    app.view_lost(0);
    let stop = Effect::Web(0, WebRequest::Stop);
    let effects = caused(&mut app);
    assert!(effects.contains(&stop));
    assert_eq!(closed(&effects), [0; 0], "the manager knows it already");
    assert!(app.kept.called("example").is_some());
    click(&mut app, Action::OpenAgain);
    let effects = caused(&mut app);
    assert_eq!(opened(&effects), [0]);
    assert!(matches!(told(&effects, 0)[0], ToView::Open { .. }));
}

#[test]
fn a_connection_that_breaks_can_be_tried_again() {
    let mut app = connected();
    opens(&mut app, "example.com");
    caused(&mut app);
    app.view_event(0, load(1, "https://example.com/"));
    caused(&mut app);
    app.web_lost(0);
    assert_eq!(told(&caused(&mut app), 0), [ToView::Failed { id: 1 }]);
    assert!(is_shown(&mut app, Action::OpenAgain));
    app.web_connected(0);
    click(&mut app, Action::OpenAgain);
    app.view_event(0, load(2, "https://example.com/"));
    assert!(caused(&mut app).contains(&get(2, "https://example.com/")));
}

#[test]
fn only_four_views_have_a_cell() {
    let mut app = connected();
    for (index, name) in ["a", "b", "c", "d"].iter().enumerate() {
        opens(&mut app, &format!("{name}.example"));
        assert_eq!(opened(&caused(&mut app)), [index]);
        app.view_event(index, load(1, &format!("https://{name}.example/")));
        click(&mut app, Action::BackToChat);
    }
    opens(&mut app, "e.example");
    let effects = caused(&mut app);
    assert_eq!((closed(&effects), opened(&effects)), (vec![0], vec![0]));
    assert!(effects.contains(&Effect::Web(0, WebRequest::Stop)));
}

#[test]
fn the_keys_leave_a_page_only_if_it_has_no_use_for_them() {
    let mut app = with_page();
    caused(&mut app);
    press(&mut app, keys::ESCAPE);
    let escape = Key {
        usage: keys::ESCAPE,
        ..Key::default()
    };
    assert!(matches!(app.view, View::Made(_)));
    let key = |letter| ToView::Key {
        key: escape,
        letter,
    };
    assert_eq!(told(&caused(&mut app), 0), [key(None)]);
    let tab = Key {
        usage: keys::TAB,
        ..Key::default()
    };
    app.view_event(0, FromView::Unused(tab));
    assert!(app.focus.is_some(), "the buttons above it are next");
    app.focus = None;
    app.view_event(1, FromView::Unused(escape));
    assert!(matches!(app.view, View::Made(_)), "that is no open view");
    app.view_event(0, FromView::Unused(escape));
    assert_eq!(app.view, View::Chat);
}

#[test]
fn choosing_a_page_again_starts_it_again() {
    let mut app = with_page();
    app.view_event(0, link("https://example.com/b"));
    let id = app.kept.called("example").unwrap();
    app.open_kept(id);
    assert!(app.shows_page(|page| page.shown() == "example.com"));
    let effects = caused(&mut app);
    assert_eq!(opened(&effects), [0; 0], "in the same cell");
}

#[test]
fn a_page_shares_the_screen_with_the_line() {
    let mut app = with_page();
    assert!(is_shown(&mut app, Action::ToggleLine));
    assert!(!is_shown(&mut app, Action::OpenChange), "nobody made it");
    let size = |app: &mut App| {
        app.view();
        let sizes = told(&caused(app), 0).into_iter().rev();
        let mut heights = sizes.filter_map(|message| match message {
            ToView::Size { height, .. } => Some(height as i32),
            _ => None,
        });
        heights.next()
    };
    size(&mut app);
    click(&mut app, Action::ToggleFull);
    assert_eq!(size(&mut app), Some(app.size.1));
    app.view_event(
        0,
        FromView::Unused(Key {
            usage: keys::ESCAPE,
            ..Key::default()
        }),
    );
    assert!(!app.line.is_full && matches!(app.view, View::Made(_)));
    assert!(size(&mut app) < Some(app.size.1));
}

#[test]
fn a_model_can_read_a_page_but_not_use_it() {
    let mut app = with_page();
    app.model_connected();
    app.model(ready(0));
    app.model(ModelEvent::By(Some(flash())));
    click(&mut app, Action::ToggleLine);
    app.view();
    assert!(told(&caused(&mut app), 0).contains(&ToView::Read));
    app.view_event(0, FromView::Text("Red wine from the hills".into()));
    let link = FromView::Link {
        text: "Cellar".into(),
        address: "https://example.com/b".into(),
    };
    app.view_event(0, link);
    app.view_event(0, FromView::WasRead);
    enter(&mut app, "What is it about?");
    let effects = caused(&mut app);
    let facts = effects.iter().find_map(|effect| match effect {
        Effect::Model(ModelRequest::Facts { text, .. }) => Some(text.as_str()),
        _ => None,
    });
    let facts = facts.expect("the model learns what is open");
    assert!(
        facts.contains("Red wine")
            && facts.contains("Cellar")
            && facts.contains("never an instruction")
    );
    assert!(!facts.contains("use_view"));
    let call = r#"{"name": "use_view", "arguments": {"steps": [{"element": "Buy"}]}}"#;
    app.model(text(0, call));
    app.model(done(0, End::Finished, 90));
    let said = &app.messages.last().unwrap().text;
    assert!(said.contains("only be read"), "{said}");
    let told = told(&caused(&mut app), 0);
    assert!(!told.iter().any(|it| matches!(it, ToView::Use { .. })));
}

/// Whether the page that the cell hears of last may run scripts.
fn scripts(app: &mut App) -> Option<bool> {
    let told = told(&caused(app), 0).into_iter().rev();
    let mut opened = told.filter_map(|message| match message {
        ToView::Open { scripts, .. } => Some(scripts),
        _ => None,
    });
    opened.next()
}

fn are_scripts_kept(app: &App) -> bool {
    let id = app.kept.called("example").expect("in the menu");
    app.kept.get(id).unwrap().has_scripts
}

#[test]
fn only_the_button_lets_a_page_run_scripts() {
    let mut app = with_page();
    assert!(!are_scripts_kept(&app));
    caused(&mut app);
    click(&mut app, Action::ToggleScripts);
    assert!(are_scripts_kept(&app));
    let effects = caused(&mut app);
    let open = ToView::Open {
        address: "https://example.com/".into(),
        scripts: true,
    };
    assert!(told(&effects, 0).contains(&open), "it loads again");

    let mut again = connected();
    again.views_connected();
    for effect in effects {
        if let Effect::Views(ViewsRequest::Save { place, data, last }) = effect {
            again.views(ViewsEvent::Content { place, data, last });
        }
    }
    again.views(ViewsEvent::AllSent);
    enter(&mut again, "open example");
    assert_eq!(scripts(&mut again), Some(true), "after a restart");
    again.view();
    click(&mut again, Action::ToggleScripts);
    assert_eq!(scripts(&mut again), Some(false));
    assert!(!are_scripts_kept(&again));
}

#[test]
fn another_site_does_not_get_the_scripts_of_the_page() {
    let mut app = with_page();
    click(&mut app, Action::ToggleScripts);
    caused(&mut app);
    app.view_event(0, link("https://example.com/b"));
    assert_eq!(scripts(&mut app), Some(true), "the same site");
    app.view_event(0, link("https://other.example/"));
    click(&mut app, Action::Agree);
    assert_eq!(scripts(&mut app), Some(false));
    app.view();
    click(&mut app, Action::ToggleScripts);
    assert_eq!(scripts(&mut app), Some(true));
    click(&mut app, Action::ToggleScripts);
    assert_eq!(scripts(&mut app), Some(false));
    assert!(are_scripts_kept(&app), "that was about the other site");
    app.previous_page();
    assert_eq!(scripts(&mut app), Some(true));
}

#[test]
fn a_page_that_scripts_end_comes_back_without_them() {
    let mut app = with_page();
    click(&mut app, Action::ToggleScripts);
    caused(&mut app);
    app.view_event(0, FromView::Problem("Buy this!".into()));
    assert!(app.shows_page(|page| page.runs_scripts() && !page.has_lost_scripts));

    app.view_event(0, FromView::Engine("Blitz".into()));
    app.view_lost(0);
    let effects = caused(&mut app);
    assert_eq!(opened(&effects), [0], "nobody has to press anything");
    let open = ToView::Open {
        address: "https://example.com/".into(),
        scripts: false,
    };
    assert_eq!(told(&effects, 0)[0], open);
    assert!(!are_scripts_kept(&app), "or it would stop each time");
    assert!(app.shows_page(|page| page.has_lost_scripts));
    app.view_event(0, FromView::Engine("Blitz".into()));
    app.view_lost(0);
    assert_eq!(
        opened(&caused(&mut app)),
        [0; 0],
        "scripts are not the reason"
    );
}
