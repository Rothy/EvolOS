use super::*;
use crate::{
    app::{Action, Question, tests::*},
    share::tests::shows,
};
use evolos_elements::{paint::Shape, style::BUTTON};
use evolos_protocol::{
    AnalysisState, Cloud, FromManager, ModelEvent, RemoteModel, Server, ViewsEvent, ViewsRequest,
    WorkshopEvent, WorkshopRequest, keys,
};
use std::{time::Duration, vec};

fn with_eyes() -> RemoteModel {
    RemoteModel {
        server: Server::Cloud(Cloud::Claude),
        name: "claude-sonnet".into(),
    }
}

pub(crate) fn go_to(app: &mut App, step: AnalysisStep) {
    app.analysis(AnalysisEvent::State(AnalysisState {
        step,
        name: "Gateway".into(),
        ..AnalysisState::default()
    }));
}

fn question(app: &mut App, text: &str, last: bool) {
    let text = text.into();
    app.analysis(AnalysisEvent::Ask { text, last });
}

fn asked(text: &str) -> [Effect; 2] {
    let (chat, text) = (0, text.into());
    let last = true;
    [
        Effect::Model(ModelRequest::Search { chat }),
        Effect::Model(ModelRequest::Ask { chat, text, last }),
    ]
}

fn tell(request: AnalysisRequest) -> Effect {
    Effect::Analysis(request)
}

fn answered(end: End) -> Effect {
    tell(AnalysisRequest::Answered(end))
}

#[test]
fn many_words_lead_there() {
    for (text, device) in [
        ("upcycle", ""),
        ("Upcycle my old gateway", "gateway"),
        ("upcycling: a camera!", "camera"),
        (
            "upcyceln mein IKEA Trådfri Gateway.",
            "IKEA Trådfri Gateway",
        ),
    ] {
        assert_eq!(wish(text), Some(device), "{text}");
    }
    for text in ["", "what is upcycling", "upcycled", "cycle"] {
        assert_eq!(wish(text), None, "{text}");
    }
}

#[test]
fn a_person_names_a_device_and_comes_back() {
    let mut app = started();
    write(&mut app, "upcycle my gateway\n");
    assert_eq!(app.view, View::Analysis);
    assert!(app.messages.is_empty());
    app.change_analysis(Change::ChooseModel);
    assert_eq!(app.view, View::Setup, "no model has eyes yet");
    app.setup.models.restore(with_eyes());
    app.change(evolos_setup::Action::Close);
    assert_eq!(app.view, View::Analysis);
    caused(&mut app);
    app.view();
    app.change_analysis(Change::Begin);
    let begin = tell(AnalysisRequest::Begin("gateway".into()));
    assert_eq!(caused(&mut app), [begin]);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
}

/// The chat knows it too, and nobody has to find the button.
#[test]
fn a_sentence_looks_for_new_photos_and_forgets_only_after_a_yes() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    go_to(&mut app, AnalysisStep::Photo);
    caused(&mut app);
    enter(&mut app, "look for new photos");
    assert_eq!(app.view, View::Analysis);
    assert!(caused(&mut app).contains(&tell(AnalysisRequest::Look)));

    app.show(View::Chat);
    enter(&mut app, "forget the old device");
    let Some(Question::Call(call)) = app.question else {
        panic!("no card");
    };
    assert!(!caused(&mut app).contains(&tell(AnalysisRequest::Clear)));
    click(&mut app, Action::Run(call));
    assert!(caused(&mut app).contains(&tell(AnalysisRequest::Clear)));
}

#[test]
fn what_a_person_writes_is_for_the_analysis() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    write(&mut app, "upcycle\n");
    caused(&mut app);
    write(&mut app, "a gateway\n");
    let begin = tell(AnalysisRequest::Begin("a gateway".into()));
    assert_eq!(caused(&mut app), [begin]);

    go_to(&mut app, AnalysisStep::Thinking);
    write(&mut app, "it is white\n");
    assert_eq!(caused(&mut app), []);
    assert!(app.hint.is_some() && app.messages.is_empty());
    go_to(&mut app, AnalysisStep::Photo);
    press(&mut app, keys::ENTER);
    let say = tell(AnalysisRequest::Say("it is white".into()));
    assert!(caused(&mut app).contains(&say));
}

#[test]
fn a_question_is_answered_right_away() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    write(&mut app, "upcycle\n");
    go_to(&mut app, AnalysisStep::Question);
    assert!(shows(&mut app, "Write your answer"));
    assert_eq!(app.focus, Some(Action::Write));
    caused(&mut app);
    write(&mut app, "a meter\n");
    let say = tell(AnalysisRequest::Say("a meter".into()));
    assert!(caused(&mut app).contains(&say));

    app.show(View::Chat);
    app.focus = None;
    go_to(&mut app, AnalysisStep::Thinking);
    go_to(&mut app, AnalysisStep::Question);
    assert_eq!(app.focus, None, "the person is somewhere else");
}

/// The report comes in parts, about everything in the PC.
fn hardware(app: &mut App, device: &str) {
    let report = format!(
        "EvolOS hardware report 1\n\nThis PC\nModel: Book\n\nNo driver yet\n\
         Sound: Intel, 8086:a348, class 040300, PCI 00:1f.3\n{device}"
    );
    let (start, end) = report.split_at(60);
    for (text, last) in [(start, false), (end, true)] {
        let text = text.into();
        app.manager(FromManager::Hardware { text, last });
    }
}

#[test]
fn what_a_person_connects_goes_to_the_analysis() {
    const PLAYER: &str = "Other device: Player, 0451:6141, class ff0000, USB 1-2";
    let mut app = started();
    app.setup.models.restore(with_eyes());
    hardware(&mut app, "");
    write(&mut app, "upcycle\n");
    go_to(&mut app, AnalysisStep::Usb);
    assert!(app.asks_for_usb());
    // It is from before the PC started, so the devices of the PC come first.
    app.tick(Duration::from_secs(10));
    assert!(shows(&mut app, "One moment"));
    assert_eq!(app.analysis.rest(app.now), Some(Duration::from_secs(6)));
    app.tick(Duration::from_secs(16));
    assert!(shows(&mut app, "Nothing new yet"));
    hardware(&mut app, PLAYER);
    assert!(shows(&mut app, "Player") && !shows(&mut app, "Sound"));
    let is_told = |effect: &Effect| matches!(effect, Effect::Analysis(_));
    assert!(!caused(&mut app).iter().any(is_told));
    app.change_analysis(Change::Take);
    let seen = tell(AnalysisRequest::Seen(PLAYER.into()));
    assert!(caused(&mut app).contains(&seen));
}

#[test]
fn the_menu_leads_to_the_old_device() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenUpcycling);
    assert_eq!(app.view, View::Analysis);
    assert!(shows(&mut app, "Which device do you have?"));
    write(&mut app, "a gateway\n");
    let begin = tell(AnalysisRequest::Begin("a gateway".into()));
    assert!(caused(&mut app).contains(&begin));
    go_to(&mut app, AnalysisStep::Question);
    app.change_analysis(Change::Close);
    assert_eq!(app.view, View::Chat);
    click(&mut app, Action::ToggleCells);
    click(&mut app, Action::OpenUpcycling);
    assert!(shows(&mut app, "Write your answer"), "where it was left");
}

#[test]
fn an_analysis_waits_on_the_stick() {
    let keep = |text: &str, last| AnalysisEvent::Keep {
        text: text.into(),
        last,
    };
    let restore = [tell(AnalysisRequest::Restore {
        text: "one two".into(),
        last: true,
    })];
    let mut app = started();
    app.analysis_connected();
    app.views_connected();
    app.views(ViewsEvent::AllSent);
    caused(&mut app);
    app.analysis(keep("one ", false));
    assert_eq!(caused(&mut app), []);
    app.analysis(keep("two", true));
    let [Effect::Views(ViewsRequest::Save { place, data, .. })] = &caused(&mut app)[..] else {
        panic!("it is not saved");
    };
    app.analysis_connected();
    assert_eq!(caused(&mut app), restore, "the cell began again");

    let mut next = started();
    next.analysis_connected();
    next.views_connected();
    assert_eq!(caused(&mut next), []);
    let (place, data, last) = (*place, data.clone(), true);
    next.views(ViewsEvent::Content { place, data, last });
    next.views(ViewsEvent::AllSent);
    assert_eq!(caused(&mut next), restore, "once");
}

/// The baseline of the first line that begins with these words.
fn line_of(app: &mut App, words: &str) -> i32 {
    let mut lines = app.view().into_iter().filter_map(|item| match item.shape {
        Shape::Text { baseline, text, .. } if text.starts_with(words) => Some(baseline),
        _ => None,
    });
    lines.next().expect(words)
}

#[test]
fn a_note_never_covers_the_buttons() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    write(&mut app, "upcycle my gateway\n");
    assert!(shows(&mut app, "photos you select go over the internet to"));
    let button = line_of(&mut app, "Find out");
    write(&mut app, "a");
    assert_eq!(app.focus, Some(Action::Write));
    let (note, _) = app.status();
    assert!(line_of(&mut app, &note) < button - BUTTON);
    app.hint = Some(("Wait.".into(), false));
    assert!(line_of(&mut app, "Wait.") < button - BUTTON);
    app.view();
    let card = app
        .hits
        .iter()
        .rfind(|(_, action)| *action == Action::Nothing);
    assert!(card.unwrap().0.bottom() < button - BUTTON / 2);
}

#[test]
fn a_photo_goes_along_and_the_answer_comes_back() {
    let mut app = started();
    let photo = vec![7; MAX_TEXT + 1];
    for part in photo.chunks(MAX_TEXT) {
        app.analysis(AnalysisEvent::See(part.into()));
    }
    question(&mut app, "What is ", false);
    assert_eq!(caused(&mut app), []);
    question(&mut app, "this?", true);
    let see = |length| {
        let data = vec![7; length];
        Effect::Model(ModelRequest::See { chat: 0, data })
    };
    let [search, ask] = asked("What is this?");
    let expected = [search, see(MAX_TEXT), see(1), ask];
    assert_eq!(caused(&mut app), expected);

    app.model(text(0, "a radio"));
    app.model(done(0, End::Finished, 0));
    let answer = tell(AnalysisRequest::Answer("a radio".into()));
    assert_eq!(caused(&mut app), [answer, answered(End::Finished)]);
    assert!(app.messages.is_empty());
    assert!(app.hint.is_some(), "the person is elsewhere");

    // The next question has no photo.
    question(&mut app, "And now?", true);
    assert_eq!(caused(&mut app), asked("And now?"));
}

#[test]
fn the_model_works_for_one_view_at_a_time() {
    let mut app = started();
    question(&mut app, "one", true);
    assert_eq!(caused(&mut app), asked("one"));
    let text_of = |text: &str| WorkshopEvent::Ask {
        text: text.into(),
        last: true,
    };
    app.workshop(text_of("two"));
    assert_eq!(caused(&mut app), []);
    app.model(done(0, End::Finished, 0));
    let effects = caused(&mut app);
    assert_eq!(effects[0], answered(End::Finished));
    assert!(matches!(&effects[1], Effect::Model(ModelRequest::Ask { text, .. }) if text == "two"));

    question(&mut app, "three", true);
    assert_eq!(caused(&mut app), []);
    app.model(done(0, End::Finished, 0));
    let effects = caused(&mut app);
    let end = WorkshopRequest::Answered(End::Finished);
    assert_eq!(effects[0], Effect::Workshop(end));
    assert_eq!(effects[1..], asked("three"));
}

#[test]
fn every_question_ends() {
    let mut app = started();
    app.setup.models.restore(with_eyes());
    go_to(&mut app, AnalysisStep::Thinking);
    question(&mut app, "one", true);
    caused(&mut app);
    app.change_analysis(Change::Stop);
    assert_eq!(caused(&mut app), [Effect::Model(ModelRequest::Stop)]);
    app.model(done(0, End::Stopped, 0));
    assert_eq!(caused(&mut app), [answered(End::Stopped)]);

    question(&mut app, "two", true);
    caused(&mut app);
    app.act(Action::ForgetChat);
    assert!(caused(&mut app).contains(&answered(End::Interrupted)));

    app.model(ModelEvent::Unavailable("gone".into()));
    question(&mut app, "three", true);
    assert_eq!(caused(&mut app), [answered(End::Unable)]);

    app.model(ready(1));
    question(&mut app, "four", true);
    caused(&mut app);
    app.model_lost();
    assert_eq!(caused(&mut app), [answered(End::Interrupted)]);

    question(&mut app, "five", true);
    app.model_connected();
    app.model(ready(1));
    caused(&mut app);
    app.analysis_lost();
    assert_eq!(caused(&mut app), [Effect::Model(ModelRequest::Stop)]);
}
