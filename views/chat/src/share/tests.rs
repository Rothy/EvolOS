use super::*;
use crate::{
    app::{
        Author,
        tests::{caused, click, done, is_shown, press, started, text, write},
    },
    wish::tests::online,
};
use evolos_elements::paint::Shape;
use evolos_protocol::{End, MAX_ISSUE, ModelEvent, SIGN_IN_ADDRESS, WindowEvent, keys};
use evolos_setup::Action as Change;
use std::{vec, vec::Vec};

const VIEW: &str = r#"{"plan":"p","title":"Thing","content":[{"text":"one"}]}"#;
const OTHER: &str = r#"{"title":"Other","content":[{"text":"two"}]}"#;
const PERSONAL: &str = r#"{"title":"Card","content":[{"text":"ada@example.org"}]}"#;

fn connected() -> App {
    let mut app = started();
    app.setup.network = vec![online()];
    app.sharing_connected();
    app
}

/// The model builds this view, and it opens.
fn build(app: &mut App, description: &str) {
    write(app, "i need a flibber");
    press(app, keys::ENTER);
    app.model(text(0, description));
    app.model(done(0, End::Finished, 90));
    app.view();
    assert!(matches!(app.view, View::Made(_)));
    app.take_effects();
}

fn leave(app: &mut App) {
    click(app, Action::BackToChat);
    assert_eq!(app.view, View::Chat);
}

fn consent(app: &mut App, consent: Consent) {
    app.setup.consents.set(Part::View, consent);
}

/// The numbers and texts that go to the sharing cell.
fn sent(app: &mut App) -> Vec<(u32, String)> {
    let mut views: Vec<(u32, String)> = Vec::new();
    for effect in caused(app) {
        let Effect::Sharing(SharingRequest::View { id, text, .. }) = effect else {
            panic!("{effect:?}");
        };
        match views.last_mut().filter(|view| view.0 == id) {
            Some(view) => view.1.push_str(&text),
            None => views.push((id, text)),
        }
    }
    views
}

pub(crate) fn shows(app: &mut App, text: &str) -> bool {
    let shown = app.view().into_iter().filter_map(|item| match item.shape {
        // A line that goes on below ends with a space.
        Shape::Text { text, .. } => Some(text.trim_end().to_string()),
        _ => None,
    });
    shown.collect::<Vec<_>>().join(" ").contains(text)
}

fn share_of(app: &App, message: usize) -> Option<Share> {
    app.messages[message].view.as_ref().unwrap().share.clone()
}

#[test]
fn evolos_asks_once_when_the_user_leaves_a_new_view() {
    let mut app = connected();
    build(&mut app, VIEW);
    assert_eq!(app.question, None, "nobody knows yet what it is worth");
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share));
    assert!(shows(&mut app, "Thing") && shows(&mut app, "never your chat"));
    assert_eq!(app.focus, Some(Action::Cancel), "Enter gives nothing away");
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, caused(&mut app)), (None, vec![]));

    click(&mut app, Action::OpenView(1));
    leave(&mut app);
    assert_eq!(app.question, None, "asked once");
    click(&mut app, Action::ShareView(1));
    assert_eq!(app.question, Some(Question::Share));
    press(&mut app, keys::ESCAPE);
    assert_eq!((app.question, caused(&mut app)), (None, vec![]));
}

#[test]
fn what_is_shown_is_what_is_sent() {
    let mut app = connected();
    build(&mut app, VIEW);
    leave(&mut app);
    assert!(!shows(&mut app, "\"content\""));
    click(&mut app, Action::ShowPart(0, 0));
    let expected = shareable(VIEW).unwrap().text;
    for line in expected.lines() {
        assert!(shows(&mut app, line.trim()), "{line}");
    }
    assert!(!shows(&mut app, "\"plan\""));
    press(&mut app, keys::ESCAPE);
    assert!(!shows(&mut app, "\"content\""));
    assert_eq!(app.focus, Some(Action::ShowPart(0, 0)));
    click(&mut app, Action::Share);
    assert_eq!(sent(&mut app), [(1, expected)]);
}

#[test]
fn a_long_view_can_be_read_to_its_end() {
    let mut app = connected();
    let many = r#"{"text":"line"},"#.repeat(80);
    let long = format!(r#"{{"title":"T","content":[{many}{{"text":"end"}}]}}"#);
    build(&mut app, &long);
    leave(&mut app);
    click(&mut app, Action::ShowPart(0, 0));
    assert!(app.sharing.scroll.limit > 0);
    let (chat, top) = (app.scroll.top, app.sharing.scroll.top);
    app.window(WindowEvent::Wheel(-3));
    app.view();
    assert!(app.sharing.scroll.top > top);
    press(&mut app, keys::PAGE_UP);
    assert_eq!(app.sharing.scroll.top, 0);
    assert_eq!(app.scroll.top, chat, "what is behind stays");
    for _ in 0..60 {
        press(&mut app, keys::PAGE_DOWN);
    }
    assert_eq!(app.sharing.scroll.top, app.sharing.scroll.limit);
    click(&mut app, Action::BackToOffers);
    assert_eq!(app.sharing.scroll.top, 0);
    assert!(is_shown(&mut app, Action::Share));
}

#[test]
fn the_code_leads_to_a_shared_view() {
    let mut app = connected();
    consent(&mut app, Consent::Ask);
    build(&mut app, VIEW);
    leave(&mut app);
    click(&mut app, Action::Share);
    assert_eq!(app.question, Some(Question::SignIn));
    assert_eq!(app.focus, Some(Action::Cancel));
    app.sharing(SharingEvent::State(SignIn::Asking));
    app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
    assert!(shows(&mut app, "WDJB-MJHT") && shows(&mut app, SIGN_IN_ADDRESS));
    app.sharing(SharingEvent::State(SignIn::In));
    assert_eq!(app.question, None);
    assert!(shows(&mut app, "Sharing") && !is_shown(&mut app, Action::ShareView(1)));
    let by = "ada".to_string();
    app.sharing(SharingEvent::Shared {
        id: 1,
        number: 7,
        by,
    });
    assert!(shows(&mut app, "Shared as number 7 by ada"));
    assert!(!is_shown(&mut app, Action::ShareView(1)), "once is enough");
    app.take_effects();

    build(&mut app, OTHER);
    leave(&mut app);
    assert!(!shows(&mut app, "free account"), "signed in already");
    click(&mut app, Action::Share);
    assert_eq!(app.question, None);
    assert_eq!(sent(&mut app).len(), 1);
    assert_eq!(share_of(&app, 3), Some(Share::Sent(2)));
}

#[test]
fn cancelling_the_sign_in_sends_nothing() {
    let mut app = connected();
    build(&mut app, VIEW);
    leave(&mut app);
    click(&mut app, Action::Share);
    app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
    app.take_effects();
    press(&mut app, keys::ESCAPE);
    assert_eq!(caused(&mut app), [Effect::Sharing(SharingRequest::Stop)]);
    assert_eq!(
        (app.question, share_of(&app, 1)),
        (None, Some(Share::Stopped(1)))
    );
    app.sharing(SharingEvent::State(SignIn::Code("LATE-CODE".into())));
    assert_eq!(app.question, None);
    assert!(
        is_shown(&mut app, Action::ShareView(1)),
        "a later yes counts"
    );
    // It was already on its way.
    let by = "ada".to_string();
    app.sharing(SharingEvent::Shared {
        id: 1,
        number: 7,
        by,
    });
    assert!(shows(&mut app, "Shared as number 7 by ada"));
    assert!(!is_shown(&mut app, Action::ShareView(1)));
}

#[test]
fn a_code_that_comes_in_between_waits() {
    for in_setup in [true, false] {
        let mut app = connected();
        consent(&mut app, Consent::Always);
        app.sharing(SharingEvent::State(SignIn::In));
        build(&mut app, VIEW);
        leave(&mut app);
        assert_eq!(share_of(&app, 1), Some(Share::Sent(1)));
        if in_setup {
            app.act(Action::Open(evolos_setup::Section::Sharing));
        } else {
            app.act(Action::Power);
        }
        let before = app.question;
        app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
        app.view();
        assert_eq!(app.question, before);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.question, Some(Question::SignIn));
        assert!(shows(&mut app, "WDJB-MJHT"));
    }
}

#[test]
fn too_many_views_wait_for_the_next_time() {
    let mut app = connected();
    consent(&mut app, Consent::Ask);
    app.setup.network = Vec::new();
    for _ in 0..=MAX_SHARING {
        build(&mut app, VIEW);
        leave(&mut app);
    }
    app.setup.network = vec![online()];
    app.leave_view();
    assert_eq!(app.sharing.offers.len(), MAX_SHARING);
    app.view();
    app.act(Action::Share);
    assert_eq!(sent(&mut app).len(), MAX_SHARING);
    app.sharing(SharingEvent::State(SignIn::In));
    let last = 2 * MAX_SHARING + 1;
    assert_eq!(share_of(&app, last), Some(Share::New));
    app.leave_view();
    assert_eq!((app.question, app.share_button(last)), (None, None));
    let by = "ada".to_string();
    app.sharing(SharingEvent::Shared {
        id: 1,
        number: 7,
        by,
    });
    app.leave_view();
    assert_eq!(app.question, Some(Question::Share));
}

#[test]
fn the_longest_views_fit_into_the_queue() {
    let longest = "x".repeat(MAX_ISSUE);
    // As many as wait in a link, see `Link`.
    assert!(MAX_SHARING * parts(&longest).count() < 256);
}

#[test]
fn what_may_have_arrived_is_not_called_lost() {
    let mut app = connected();
    consent(&mut app, Consent::Ask);
    app.sharing(SharingEvent::State(SignIn::In));
    build(&mut app, VIEW);
    leave(&mut app);
    click(&mut app, Action::Share);
    app.sharing_lost();
    assert!(shows(&mut app, "did not confirm"));
    assert!(!shows(&mut app, "Not shared"));
}

#[test]
fn a_problem_is_named_and_can_be_tried_again() {
    let connection = SharingProblem::Connection;
    for (problem, words) in [
        (SharingProblem::View, "cannot send"),
        (connection(FetchProblem::Offline), "out of reach"),
        (connection(FetchProblem::Identity), "somebody else"),
        (connection(FetchProblem::Date), "clock"),
        (SharingProblem::TooLate, "in time"),
        (SharingProblem::Denied, "said no"),
        (SharingProblem::SignedOut, "sign in again"),
        (SharingProblem::Refused(410), "410"),
        (SharingProblem::Unconfirmed, "did not confirm"),
        (SharingProblem::TooLong, "longer than GitHub takes"),
        (SharingProblem::Driver, "this driver"),
    ] {
        let mut app = connected();
        build(&mut app, VIEW);
        leave(&mut app);
        click(&mut app, Action::Share);
        app.take_effects();
        app.sharing(SharingEvent::Failed { id: 1, problem });
        assert_eq!(app.question, None);
        assert!(shows(&mut app, words), "{words}");
        click(&mut app, Action::ShareView(1));
        click(&mut app, Action::Share);
        assert_eq!(sent(&mut app)[0].0, 2, "an old answer cannot count for it");
        app.sharing(SharingEvent::Failed { id: 1, problem });
        assert_eq!(share_of(&app, 1), Some(Share::Sent(2)));
    }
}

#[test]
fn without_its_cell_or_the_internet_nobody_asks() {
    let mut app = connected();
    build(&mut app, VIEW);
    app.setup.network = Vec::new();
    leave(&mut app);
    assert_eq!(app.question, None);
    assert!(!is_shown(&mut app, Action::ShareView(1)));
    app.setup.network = vec![online()];
    click(&mut app, Action::OpenView(1));
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share), "it is still new");

    click(&mut app, Action::Share);
    app.sharing_lost();
    assert_eq!(app.question, None);
    assert!(shows(&mut app, "the connection broke"));
    assert!(!is_shown(&mut app, Action::ShareView(1)));
    app.sharing_connected();
    assert!(is_shown(&mut app, Action::ShareView(1)));
}

#[test]
fn never_means_never() {
    let mut app = connected();
    consent(&mut app, Consent::Never);
    build(&mut app, VIEW);
    leave(&mut app);
    assert_eq!((app.question, caused(&mut app)), (None, vec![]));
    assert!(!is_shown(&mut app, Action::ShareView(1)));
    app.act(Action::ShareView(1));
    assert_eq!(app.question, None);
}

#[test]
fn the_first_yes_says_that_more_follows() {
    let by_itself = "shares what is new by itself";
    let mut app = connected();
    build(&mut app, VIEW);
    leave(&mut app);
    assert_eq!(
        app.question,
        Some(Question::Share),
        "nothing is sent unseen"
    );
    assert!(shows(&mut app, by_itself));
    click(&mut app, Action::Share);
    app.sharing(SharingEvent::State(SignIn::In));
    assert_eq!(sent(&mut app).len(), 1);
    build(&mut app, OTHER);
    leave(&mut app);
    assert_eq!((app.question, sent(&mut app).len()), (None, 1));
    build(&mut app, PERSONAL);
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share), "it has an address");
    assert!(!shows(&mut app, by_itself), "that was said");

    let mut app = connected();
    for part in Part::ALL {
        app.setup.consents.set(part, Consent::Ask);
    }
    build(&mut app, VIEW);
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share));
    assert!(!shows(&mut app, by_itself), "it asks each time");
}

#[test]
fn always_only_asks_when_it_has_to() {
    let mut app = connected();
    consent(&mut app, Consent::Always);
    build(&mut app, VIEW);
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share), "nobody is signed in");
    click(&mut app, Action::Share);
    app.sharing(SharingEvent::State(SignIn::In));
    assert_eq!(sent(&mut app).len(), 1);

    build(&mut app, OTHER);
    leave(&mut app);
    assert_eq!(app.question, None);
    assert_eq!(sent(&mut app), [(2, shareable(OTHER).unwrap().text)]);

    build(&mut app, PERSONAL);
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share), "it has an address");
    assert_eq!(sent(&mut app), []);
    click(&mut app, Action::Cancel);

    app.sharing(SharingEvent::State(SignIn::Code("WDJB-MJHT".into())));
    assert_eq!(app.question, Some(Question::SignIn), "the sign-in ended");
}

#[test]
fn several_views_are_one_question() {
    let mut app = connected();
    app.setup.network = Vec::new();
    for view in [VIEW, OTHER] {
        build(&mut app, view);
        leave(&mut app);
    }
    app.setup.network = vec![online()];
    click(&mut app, Action::OpenView(1));
    leave(&mut app);
    assert!(shows(&mut app, "Thing") && shows(&mut app, "Other"));
    click(&mut app, Action::ChooseOffer(0));
    click(&mut app, Action::ChooseOffer(1));
    assert!(!is_shown(&mut app, Action::Share), "nothing is chosen");
    click(&mut app, Action::ChooseOffer(1));
    click(&mut app, Action::Share);
    assert_eq!(sent(&mut app), [(1, shareable(OTHER).unwrap().text)]);
    assert_eq!(share_of(&app, 1), Some(Share::Asked));
}

#[test]
fn only_the_newest_version_is_offered() {
    let mut app = connected();
    build(&mut app, VIEW);
    click(&mut app, Action::OpenChange);
    write(&mut app, "bigger");
    press(&mut app, keys::ENTER);
    assert_eq!(app.question, None);
    app.model(text(0, OTHER));
    app.model(done(0, End::Finished, 80));
    app.view();
    app.take_effects();
    app.act(Action::BackToChat);
    app.view();
    assert_eq!(app.question, Some(Question::Share));
    click(&mut app, Action::Share);
    assert_eq!(sent(&mut app), [(1, shareable(OTHER).unwrap().text)]);
}

#[test]
fn a_ready_made_view_is_not_offered() {
    let mut app = connected();
    write(&mut app, "i need a tool to split a bill of 90 among 3");
    press(&mut app, keys::ENTER);
    let filled = r#"{"view":"tip","values":{"bill":90,"percent":null,"people":3}}"#;
    app.model(text(0, filled));
    app.model(done(0, End::Finished, 90));
    app.view();
    assert!(matches!(app.view, View::Made(_)));
    leave(&mut app);
    assert_eq!(app.question, None, "everybody has it");
    assert!(!is_shown(&mut app, Action::ShareView(1)));
}

#[test]
fn a_view_from_before_the_chat_restarted_is_not_offered() {
    let mut app = connected();
    app.model_connected();
    for (user, text) in [(true, "i need a flibber"), (false, VIEW)] {
        app.model(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: !user,
        });
    }
    click(&mut app, Action::OpenView(1));
    leave(&mut app);
    assert_eq!(app.question, None);
    assert!(!is_shown(&mut app, Action::ShareView(1)));
}

#[test]
fn a_model_cannot_share() {
    let mut app = connected();
    build(&mut app, VIEW);
    app.act(Action::BackToChat);
    app.act(Action::Cancel);
    write(&mut app, "share my view");
    press(&mut app, keys::ENTER);
    for order in ["share", "share_view", "Share"] {
        let order = format!(r#"{{"name": "{order}", "arguments": {{}}}}"#);
        app.model(text(0, &order));
        app.model(done(0, End::Finished, 80));
        app.view();
        assert_ne!(app.question, Some(Question::Share));
    }
    let effects = caused(&mut app);
    let is_sharing = |effect: &Effect| matches!(effect, Effect::Sharing(_));
    assert!(!effects.iter().any(is_sharing));
    assert_eq!(app.messages[0].author, Author::User);
}

#[test]
fn the_choice_in_the_settings_counts_at_once() {
    let mut app = connected();
    build(&mut app, VIEW);
    app.act(Action::Open(evolos_setup::Section::Sharing));
    app.change(Change::Share(Part::View, Consent::Never));
    app.change(Change::Close);
    app.act(Action::BackToChat);
    assert_eq!(app.question, None);
}

const PARTS: &str = r##"=== view
{"title":"Counter","values":{"count":5},"content":[{"button":"More","do":"more()"},{"board":[200,100],"content":[{"element":"dot","with":{"size":"count"},"at":[10,10]}]}]}
=== element dot
{"takes":["size"],"size":[20,20],"content":[{"circle":[10,10,"grown(size)"],"fill":"#ff0000"}]}
=== element lonely
{"takes":[],"size":[20,20],"content":[{"text":"ada@example.org","at":[0,0]}]}
=== processes
// Counts one more.
function more() { count = count + 1; }
// Never above ten.
function grown(size) { return Math.min(size, 10); }
"##;

/// The places of the parts of `PARTS`.
fn place(app: &App, name: &str) -> usize {
    let parts = &app.sharing.offers[0].parts;
    parts.iter().position(|part| part.name == name).unwrap()
}

fn chosen(app: &App) -> Vec<&str> {
    let offer = &app.sharing.offers[0];
    let sent = offer.sent().into_iter();
    sent.map(|part| offer.parts[part].name.as_str()).collect()
}

/// The question about a view in parts.
fn asked(app: &mut App) {
    app.setup.consents.set(Part::Ability, Consent::Ask);
    build(app, PARTS);
    leave(app);
    assert_eq!(app.question, Some(Question::Share));
}

#[test]
fn a_view_in_parts_takes_along_what_it_needs() {
    let mut app = connected();
    asked(&mut app);
    for text in ["View", "Elements", "Processes", "Counts one more."] {
        assert!(shows(&mut app, text), "{text}");
    }
    assert_eq!(chosen(&app), ["Counter", "dot", "more", "grown"]);
    let is_dot = |shape: &Shape| {
        matches!(shape, Shape::Box { color, .. } if color & 0xff_ffff == 0xff_0000)
            || matches!(shape, Shape::Path { fill: Some(color), .. } if color & 0xff_ffff == 0xff_0000)
    };
    let mut shown = app.view().into_iter();
    assert!(
        shown.any(|item| is_dot(&item.shape)),
        "the element has a picture"
    );
    let needed = Action::ChoosePart(0, place(&app, "dot"));
    assert!(!is_shown(&mut app, needed), "the view needs it");
    let lonely = place(&app, "lonely");
    click(&mut app, Action::ShowPart(0, lonely));
    assert!(shows(&mut app, "\"takes\"") && !shows(&mut app, "function"));
    click(&mut app, Action::BackToOffers);

    click(&mut app, Action::Share);
    let (_, text) = sent(&mut app).remove(0);
    let parts = Parts::read(&text).unwrap();
    assert!(parts.view.contains("Counter") && parts.processes.contains("// Never above ten."));
    let elements = parts.elements.iter().map(|(name, _)| name.as_str());
    assert_eq!(elements.collect::<Vec<_>>(), ["dot"]);
}

#[test]
fn an_element_goes_alone_with_its_processes() {
    let mut app = connected();
    asked(&mut app);
    let dot = place(&app, "dot");
    click(&mut app, Action::ChoosePart(0, 0));
    assert!(!is_shown(&mut app, Action::Share), "nothing is chosen");
    app.act(Action::Share);
    assert_eq!(caused(&mut app), []);
    click(&mut app, Action::ChoosePart(0, dot));
    assert_eq!(chosen(&app), ["dot", "grown"]);
    click(&mut app, Action::Share);
    let (_, text) = sent(&mut app).remove(0);
    assert!(text.starts_with("=== element dot\n"), "{text}");
    assert!(text.contains("function grown") && !text.contains("Counter"));
}

#[test]
fn never_counts_for_whatever_needs_it() {
    let mut app = connected();
    app.setup.consents.set(Part::Logic, Consent::Never);
    build(&mut app, PARTS);
    leave(&mut app);
    assert_eq!(app.question, None, "the view needs processes");
    click(&mut app, Action::ShareView(1));
    assert!(shows(
        &mut app,
        "It needs processes, and you never share these."
    ));
    assert!(shows(&mut app, "You never share processes."));
    assert_eq!(chosen(&app), [""; 0]);
    for name in ["Counter", "dot", "more"] {
        let choose = Action::ChoosePart(0, place(&app, name));
        assert!(!is_shown(&mut app, choose), "{name}");
        app.act(choose);
    }
    let lonely = place(&app, "lonely");
    click(&mut app, Action::ChoosePart(0, lonely));
    assert_eq!(chosen(&app), ["lonely"]);

    for part in [Part::View, Part::Element] {
        app.setup.consents.set(part, Consent::Never);
    }
    app.act(Action::Cancel);
    app.view();
    assert_eq!(app.share_button(1), None);
}

#[test]
fn a_personal_part_is_marked_and_never_goes_by_itself() {
    let mut app = connected();
    for part in [Part::View, Part::Element, Part::Logic, Part::Ability] {
        app.setup.consents.set(part, Consent::Always);
    }
    app.sharing(SharingEvent::State(SignIn::In));
    build(&mut app, PARTS);
    leave(&mut app);
    assert_eq!(app.question, None);
    let (_, text) = sent(&mut app).remove(0);
    assert!(!text.contains("ada@example.org"));

    let personal = PARTS.replace("\"More\"", "\"ada@example.org\"");
    build(&mut app, &personal);
    leave(&mut app);
    assert_eq!(app.question, Some(Question::Share));
    assert!(shows(&mut app, "There may be an address or a phone number"));
    assert_eq!(sent(&mut app), []);
}

#[test]
fn what_is_too_long_together_cannot_be_sent() {
    let mut app = connected();
    asked(&mut app);
    let offer = &mut app.sharing.offers[0];
    offer.lengthen("dot", MAX_ISSUE);
    assert!(shows(&mut app, "longer than GitHub takes"));
    assert!(!is_shown(&mut app, Action::Share));
    app.act(Action::Share);
    assert_eq!(caused(&mut app), []);
}

#[test]
fn escape_leads_back_step_by_step() {
    let mut app = connected();
    app.setup.network = Vec::new();
    for view in [VIEW, PARTS] {
        build(&mut app, view);
        leave(&mut app);
    }
    app.setup.network = vec![online()];
    app.leave_view();
    assert!(shows(&mut app, "1 view, 1 element, 2 processes"));
    click(&mut app, Action::ShowOffer(1));
    click(&mut app, Action::ShowPart(1, 1));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.focus, Some(Action::ShowPart(1, 1)));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.focus, Some(Action::ShowOffer(1)));
    press(&mut app, keys::ESCAPE);
    assert_eq!((app.question, caused(&mut app)), (None, vec![]));
}
