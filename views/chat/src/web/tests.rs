use super::*;
use crate::{
    app::{
        View,
        tests::{caused, click, done, enter, flash, is_shown, press, ready, started, text},
    },
    hosted::tests::{closed, opened, paint, told},
    wish::tests::{online, time},
};
use evolos_elements::paint::Shape;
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

/// A page chooses its title, so its site has to stand in the line below, also if
/// there is no room for the whole line.
fn says_below_the_title(app: &mut App, line: &str) -> bool {
    app.view().iter().any(|item| {
        let Shape::Text { text, .. } = &item.shape else {
            return false;
        };
        let start = text.trim_end_matches("...");
        start.starts_with("example.com ") && line.starts_with(start)
    })
}

fn opens(app: &mut App, text: &str) {
    enter(app, text);
    click(app, Action::Agree);
}

pub(crate) fn with_page() -> App {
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

/// Somebody writes it in the line below the view.
#[test]
fn a_sentence_opens_a_view_again_that_stopped() {
    let mut app = with_page();
    caused(&mut app);
    click(&mut app, Action::Write);
    enter(&mut app, "open the view again");
    let hint = app.hint.as_ref().map(|hint| hint.0.as_str());
    assert_eq!(hint, Some("No view on the screen has stopped."));
    assert_eq!(opened(&caused(&mut app)), [0; 0]);

    app.view_lost(0);
    caused(&mut app);
    assert!(is_shown(&mut app, Action::OpenAgain));
    click(&mut app, Action::Write);
    enter(&mut app, "open the view again");
    assert_eq!(opened(&caused(&mut app)), [0]);
    assert!(!is_shown(&mut app, Action::OpenAgain));
    assert!(app.messages.is_empty(), "no model hears of it");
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
    app.view_event(0, load(2, "https://example.com/"));
    app.view_event(0, link("https://example.com/b"));
    assert_eq!(scripts(&mut app), Some(true), "the same site");
    app.view_event(0, load(3, "https://example.com/b"));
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
    let line = "example.com did too much with JavaScript and was stopped.";
    assert!(says_below_the_title(&mut app, line));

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
    let line = "example.com stopped, so JavaScript is off now.";
    assert!(says_below_the_title(&mut app, line));
    app.view_event(0, FromView::Engine("Blitz".into()));
    app.view_lost(0);
    assert_eq!(
        opened(&caused(&mut app)),
        [0; 0],
        "scripts are not the reason"
    );
}

fn sends(app: &mut App, address: &str) {
    app.view_event(0, FromView::Content(b"name=me&".to_vec()));
    app.view_event(0, FromView::Content(b"word=x".to_vec()));
    app.view_event(
        0,
        FromView::Send {
            address: address.into(),
            kind: "text/plain".into(),
        },
    );
}

fn requests(app: &mut App) -> Vec<WebRequest> {
    let effects = caused(app).into_iter();
    let requests = effects.filter_map(|effect| match effect {
        Effect::Web(0, request) => Some(request),
        _ => None,
    });
    requests.collect()
}

fn begin(id: u32, address: &str, kind: &str) -> WebRequest {
    WebRequest::Begin {
        id,
        address: address.into(),
        kind: kind.into(),
    }
}

fn cookie(id: u32, text: &str) -> WebEvent {
    WebEvent::Cookie {
        id,
        text: text.into(),
        has_more: false,
    }
}

/// The answer to the open request is a page.
fn answers(app: &mut App, id: u32) {
    let kind = "text/html".into();
    app.web(0, WebEvent::Found { id, kind });
    app.web(0, WebEvent::Done { id });
    paint(app, 0);
    app.view();
}

const LOGIN: &str = "https://example.com/login";

#[test]
fn a_person_signs_in_and_stays_so() {
    let mut app = with_page();
    click(&mut app, Action::ToggleCookies);
    caused(&mut app);
    app.view();
    app.view_event(0, load(2, "https://example.com/"));
    requests(&mut app);
    answers(&mut app, 2);

    sends(&mut app, LOGIN);
    app.view_event(0, load(3, LOGIN));
    let sent = [
        begin(3, LOGIN, "text/plain"),
        WebRequest::Origin("https://example.com".into()),
        WebRequest::Content(b"name=me&word=x".to_vec()),
        WebRequest::Send,
    ];
    assert_eq!(requests(&mut app), sent);
    let home = "https://example.com/home";
    app.web(0, cookie(3, "id=7; Path=/; HttpOnly; Secure"));
    app.web(
        0,
        WebEvent::Moved {
            id: 3,
            address: home.into(),
        },
    );
    let with_cookie = |id, address| {
        [
            begin(id, address, ""),
            WebRequest::Cookies("id=7".into()),
            WebRequest::Send,
        ]
    };
    assert_eq!(requests(&mut app), with_cookie(4, home), "only once");
    answers(&mut app, 4);
    assert!(app.shows_page(|page| page.shown() == "example.com/home"));

    // To load it again sends nothing twice.
    app.open_again();
    caused(&mut app);
    app.view_event(0, load(4, home));
    assert_eq!(requests(&mut app), with_cookie(5, home));
    answers(&mut app, 5);

    // Another site gets nothing, and the cookies are still there afterwards.
    app.view_event(0, link("https://other.example/"));
    click(&mut app, Action::Agree);
    assert!(app.shows_page(|page| !page.has_cookies()));
    caused(&mut app);
    app.view();
    arrives(&mut app, 6, 5, "https://other.example/", "Other");
    app.view_event(0, load(6, "https://example.com/picture"));
    let picture = get(7, "https://example.com/picture");
    assert!(caused(&mut app).contains(&picture));
    app.web(0, WebEvent::Done { id: 7 });
    app.previous_page();
    caused(&mut app);
    app.view_event(0, load(7, home));
    assert_eq!(requests(&mut app), with_cookie(8, home));
    answers(&mut app, 8);

    // Without the switch, they are gone.
    click(&mut app, Action::ToggleCookies);
    app.view();
    click(&mut app, Action::ToggleCookies);
    caused(&mut app);
    app.view_event(0, load(8, home));
    let address = home.into();
    assert_eq!(requests(&mut app), [WebRequest::Get { id: 9, address }]);
}

#[test]
fn a_page_without_the_switch_keeps_nothing_and_says_so() {
    let mut app = with_page();
    sends(&mut app, LOGIN);
    app.view_event(0, load(2, LOGIN));
    caused(&mut app);
    app.web(0, cookie(2, "id=7"));
    answers(&mut app, 2);
    assert!(app.shows_page(|page| page.misses_cookies && !page.has_cookies()));
    app.view_event(0, FromView::Title("My bank".into()));
    paint(&mut app, 0);
    let line = "example.com wants to keep cookies. A login needs them.";
    assert!(says_below_the_title(&mut app, line));
    app.open_again();
    caused(&mut app);
    app.view_event(0, load(3, LOGIN));
    let address = LOGIN.into();
    assert_eq!(requests(&mut app), [WebRequest::Get { id: 3, address }]);
    assert!(app.shows_page(|page| !page.misses_cookies));
    let id = app.kept.called("example").unwrap();
    assert!(!app.kept.get(id).unwrap().has_cookies);
    click(&mut app, Action::ToggleCookies);
    assert!(app.kept.get(id).unwrap().has_cookies);
}

#[test]
fn what_a_person_enters_goes_to_another_site_only_after_a_question() {
    let mut app = with_page();
    caused(&mut app);
    let address = "https://other.example/buy";
    sends(&mut app, address);
    assert_eq!(app.question, Some(Question::Sites));
    let (title, _) = app.web.asked.as_ref().unwrap().words();
    assert_eq!(title, "Send it to other.example?");
    assert_eq!(caused(&mut app), []);
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, &app.web.asked), (None, &None));
    assert!(app.shows_page(|page| page.shown() == "example.com"));

    sends(&mut app, address);
    click(&mut app, Action::Agree);
    caused(&mut app);
    app.view_event(0, load(2, address));
    let sent = requests(&mut app);
    assert_eq!(sent[0], begin(2, address, "text/plain"));
    assert!(sent.contains(&WebRequest::Content(b"name=me&word=x".to_vec())));

    // It sends the person on, and nothing goes out twice.
    let next = "https://third.example/";
    app.web(
        0,
        WebEvent::Again {
            id: 2,
            address: next.into(),
        },
    );
    app.view();
    click(&mut app, Action::FollowMove);
    caused(&mut app);
    app.view_event(0, load(3, next));
    let address = next.into();
    assert_eq!(requests(&mut app), [WebRequest::Get { id: 3, address }]);
}

#[test]
fn a_form_of_another_site_does_not_use_the_login() {
    let mut app = with_page();
    click(&mut app, Action::ToggleCookies);
    caused(&mut app);
    app.view();
    arrives(&mut app, 2, 2, "https://example.com/", "Example");
    app.view_event(0, load(3, "https://example.com/a"));
    caused(&mut app);
    app.web(0, cookie(3, "id=7; Path=/"));
    app.web(0, cookie(3, "all=8; Path=/; SameSite=None"));
    app.web(0, WebEvent::Done { id: 3 });
    app.view_event(0, link("https://other.example/"));
    click(&mut app, Action::Agree);
    caused(&mut app);
    app.view();
    arrives(&mut app, 4, 4, "https://other.example/", "Other");
    sends(&mut app, LOGIN);
    assert_eq!(
        app.question,
        Some(Question::Sites),
        "{LOGIN} is elsewhere now"
    );
    click(&mut app, Action::Agree);
    caused(&mut app);
    app.view_event(0, load(5, LOGIN));
    let sent = requests(&mut app);
    assert!(
        sent.contains(&WebRequest::Cookies("all=8".into())),
        "{sent:?}"
    );
}

#[test]
fn scripts_see_only_what_is_for_them() {
    let mut app = with_page();
    click(&mut app, Action::ToggleCookies);
    caused(&mut app);
    app.view();
    arrives(&mut app, 2, 2, "https://example.com/", "Example");
    app.view_event(0, load(3, "https://example.com/a"));
    caused(&mut app);
    app.web(0, cookie(3, "id=7; HttpOnly"));
    app.web(0, cookie(3, "color=red"));
    app.web(0, WebEvent::Done { id: 3 });
    let shown = |app: &mut App| {
        let told = told(&caused(app), 0).into_iter();
        let shown = told.filter_map(|message| match message {
            ToView::Cookies { text, is_last } => Some((text, is_last)),
            _ => None,
        });
        shown.collect::<Vec<_>>()
    };
    app.view_event(0, FromView::Cookie("color=blue".into()));
    assert_eq!(shown(&mut app), [], "the page has no scripts");
    app.view();
    click(&mut app, Action::ToggleScripts);
    app.view_event(0, load(4, "https://example.com/"));
    assert_eq!(shown(&mut app), [("color=red".into(), true)]);
    app.view_event(0, FromView::Cookie("color=green".into()));
    assert_eq!(shown(&mut app), [("color=green".into(), true)]);
    app.view_event(0, FromView::Cookie("id=8".into()));
    assert_eq!(shown(&mut app), []);
}

fn moved(id: u32, address: &str) -> WebEvent {
    WebEvent::Moved {
        id,
        address: address.into(),
    }
}

/// Signed in at example.com, with scripts, and with a second site agreed to.
fn signed_in() -> App {
    let mut app = with_page();
    app.open
        .last_mut()
        .unwrap()
        .page
        .as_mut()
        .unwrap()
        .allow(&["other.example".into()]);
    click(&mut app, Action::ToggleCookies);
    app.view();
    click(&mut app, Action::ToggleScripts);
    caused(&mut app);
    app.view();
    app.view_event(0, load(2, "https://example.com/"));
    caused(&mut app);
    app.web(0, cookie(2, "id=7; Path=/"));
    answers(&mut app, 2);
    caused(&mut app);
    app
}

#[test]
fn a_page_that_moves_to_another_site_is_a_page_of_that_site() {
    let mut app = signed_in();
    app.view_event(0, link("https://example.com/out"));
    app.view_event(0, load(3, "https://example.com/out"));
    caused(&mut app);
    app.web(0, moved(3, "https://other.example/in"));
    let effects = caused(&mut app);
    assert_eq!(opened(&effects), [0], "in a cell of its own");
    let told = told(&effects, 0);
    let open = ToView::Open {
        address: "https://other.example/in".into(),
        scripts: false,
    };
    assert_eq!(told[0], open);
    assert!(!told.iter().any(|it| matches!(it, ToView::Cookies { .. })));
    assert!(app.shows_page(|page| page.shown() == "other.example/in" && !page.has_cookies()));
    app.view_event(0, load(1, "https://other.example/in"));
    let address = "https://other.example/in".into();
    assert_eq!(requests(&mut app), [WebRequest::Get { id: 4, address }]);

    // Sites that send a page to each other in circles come to an end.
    for round in 4..40 {
        let next =
            ["https://other.example/in", "https://example.com/out"][(round as usize + 1) % 2];
        app.web(0, moved(round, next));
        caused(&mut app);
        app.view_event(0, load(1, next));
        if requests(&mut app).is_empty() {
            assert!(round > 6);
            return;
        }
    }
    panic!("it never ends");
}

#[test]
fn what_was_entered_stays_with_its_site_if_the_server_moves_it() {
    let mut app = signed_in();
    sends(&mut app, LOGIN);
    app.view_event(0, load(3, LOGIN));
    caused(&mut app);
    let address = "https://other.example/in".into();
    app.web(0, WebEvent::Again { id: 3, address });
    assert_eq!(requests(&mut app), []);
    let failed = |page: &Page| matches!(page.state, State::Failed(Failure::Moved(_)));
    assert!(app.shows_page(failed));
}

#[test]
fn files_from_a_site_are_no_reason_to_send_something_there() {
    let mut app = signed_in();
    sends(&mut app, "https://other.example/in");
    assert_eq!(app.question, Some(Question::Sites));
    click(&mut app, Action::Agree);
    assert!(app.shows_page(|page| page.shown() == "other.example/in"));
}

#[test]
fn late_words_of_the_last_page_count_for_nothing() {
    let mut app = signed_in();
    sends(&mut app, LOGIN);
    sends(&mut app, "https://example.com/transfer");
    app.view_event(0, link("https://example.com/b"));
    app.view_event(0, FromView::Cookie("id=8".into()));
    app.view_event(0, load(3, LOGIN));
    let sent = requests(&mut app);
    assert_eq!(sent[0], begin(3, LOGIN, "text/plain"));
    assert!(
        sent.contains(&WebRequest::Cookies("id=7".into())),
        "{sent:?}"
    );
    assert!(sent.contains(&WebRequest::Content(b"name=me&word=x".to_vec())));
}

#[test]
fn cookies_that_are_off_below_a_site_are_off_for_good() {
    let mut app = signed_in();
    let pay = "https://pay.example.com/";
    app.view_event(0, link(pay));
    caused(&mut app);
    app.view();
    app.view_event(0, load(1, pay));
    caused(&mut app);
    answers(&mut app, 3);
    click(&mut app, Action::ToggleCookies);
    assert!(app.shows_page(|page| !page.has_cookies()));
    let id = app.kept.called("example").unwrap();
    assert!(!app.kept.get(id).unwrap().has_cookies);
    assert!(app.kept.get(id).unwrap().has_scripts);
}

#[test]
fn a_view_sends_only_what_a_form_can_be() {
    for kind in [
        "",
        "application/json",
        "text/plain\r\nHost: x",
        "multipart/form-data; boundary=a b",
    ] {
        let mut app = signed_in();
        app.view_event(0, FromView::Content(b"POST / HTTP/1.1".to_vec()));
        let (address, kind) = (LOGIN.into(), kind.into());
        app.view_event(0, FromView::Send { address, kind });
        assert!(app.shows_page(|page| page.shown() == "example.com"));
    }
    let mut app = signed_in();
    for _ in 0..=evolos_protocol::MAX_CONTENT / 800 {
        app.view_event(0, FromView::Content(vec![7; 800]));
    }
    sends(&mut app, LOGIN);
    assert!(app.shows_page(|page| page.has_too_much && page.shown() == "example.com"));
    let line = "example.com has a form with too much in it, so nothing was sent.";
    assert!(says_below_the_title(&mut app, line));
    sends(&mut app, LOGIN);
    assert!(app.shows_page(|page| page.shown() == "example.com/login"));
}

#[test]
fn a_login_lasts_as_long_as_the_server_says_in_every_zone() {
    let mut app = signed_in();
    app.setup.clock.zone = evolos_zones::ZONES
        .iter()
        .find(|it| it.name.ends_with("Berlin"))
        .unwrap();
    app.view_event(0, load(3, "https://example.com/a"));
    caused(&mut app);
    // The clock of these tests stands at 2026-12-24 15:04 in UTC.
    app.web(
        0,
        cookie(3, "short=1; Path=/; Expires=Thu, 24 Dec 2026 15:34:00 GMT"),
    );
    app.web(
        0,
        cookie(3, "over=1; Path=/; Expires=Thu, 24 Dec 2026 15:03:00 GMT"),
    );
    app.web(0, WebEvent::Done { id: 3 });
    app.view_event(0, load(4, "https://example.com/b"));
    let sent = requests(&mut app);
    assert!(
        sent.contains(&WebRequest::Cookies("id=7; short=1".into())),
        "{sent:?}"
    );
}

#[test]
fn a_page_that_signs_in_elsewhere_can_start_again() {
    let mut app = connected();
    opens(&mut app, "mail.example");
    let page = app.open.last_mut().unwrap().page.as_mut().unwrap();
    page.allow(&["login.example".into()]);
    caused(&mut app);
    app.view();
    let (start, once) = ("https://mail.example/", "https://login.example/?once=1");
    let goes_there = |app: &mut App, file: u32| {
        app.view_event(0, load(1, start));
        caused(app);
        app.web(0, cookie(file, "state=5; Path=/"));
        app.web(0, moved(file, once));
        caused(app);
        app.view();
        app.view_event(0, load(1, once));
        caused(app);
        answers(app, file + 1);
        app.view_event(0, FromView::Title("Sign in".into()));
    };
    goes_there(&mut app, 1);
    assert!(
        app.kept.called("mail").is_some(),
        "it is not called after the login"
    );
    let mut file = 3;
    // More often than sites may send it on without the person.
    for _ in 0..12 {
        app.open_from_start();
        assert!(app.shows_page(|page| page.address == start && !page.can_go_back()));
        caused(&mut app);
        goes_there(&mut app, file);
        file += 2;
    }

    click(&mut app, Action::ToggleCookies);
    assert!(app.shows_page(Page::has_cookies));
    caused(&mut app);
    goes_there(&mut app, file);
    assert!(app.shows_page(Page::has_cookies), "it counts for both");
    app.view_event(0, link(start));
    caused(&mut app);
    app.view();
    app.view_event(0, load(1, start));
    let sent = requests(&mut app);
    assert!(
        sent.contains(&WebRequest::Cookies("state=5".into())),
        "{sent:?}"
    );
    answers(&mut app, file + 2);
    click(&mut app, Action::ToggleCookies);
    assert!(app.shows_page(|page| !page.has_cookies()));
}

#[test]
fn a_form_goes_on_to_where_the_same_login_counts() {
    let mut app = signed_in();
    app.view_event(0, load(3, "https://example.com/a"));
    caused(&mut app);
    app.web(0, cookie(3, "all=1; Domain=example.com; Path=/"));
    app.web(0, WebEvent::Done { id: 3 });
    sends(&mut app, LOGIN);
    app.view_event(0, load(4, LOGIN));
    caused(&mut app);
    let next = "https://login.example.com/in";
    let address = next.into();
    app.web(0, WebEvent::Again { id: 4, address });
    caused(&mut app);
    app.view_event(0, load(1, next));
    let sent = requests(&mut app);
    assert_eq!(sent[0], begin(5, next, "text/plain"));
    assert!(sent.contains(&WebRequest::Cookies("all=1".into())));
    assert!(sent.contains(&WebRequest::Content(b"name=me&word=x".to_vec())));
}
