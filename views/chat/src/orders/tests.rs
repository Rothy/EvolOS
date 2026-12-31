use super::*;
use crate::{
    app::{Effect, Question, tests::*},
    music::tests::play_music,
    settings::tests::plug_speakers,
};
use evolos_actions::{JOBS, PAGES};
use evolos_protocol::{
    End, MixerRequest, PlayerRequest, SettingsEvent, SystemPart, UpdateMode, UpdateRequest,
    UpdateState, WifiRequest, WifiState,
};
use evolos_setup::Effect as Request;

fn called(app: &mut App, question: &str, name: &str, argument: &str) {
    let answer = format!(r#"{{"name": "{name}", "arguments": {argument}}}"#);
    exchange(app, question, &answer, End::Finished);
}

fn with_update() -> App {
    let mut app = started();
    app.model(ready(1));
    app.setup.updates(UpdateState::Available {
        version: "0.9.0".into(),
        bytes: 1,
    });
    app.take_effects();
    app
}

fn asked(app: &mut App) -> Vec<UpdateRequest> {
    let all = app.take_effects().into_iter();
    let updates = all.filter_map(|effect| match effect {
        Effect::Setup(Request::Updates(request)) => Some(request),
        _ => None,
    });
    updates.collect()
}

#[test]
fn every_page_opens_for_a_sentence_and_for_a_model() {
    for page in &PAGES {
        let mut app = started();
        let before = (app.view, app.shown);
        enter(
            &mut app,
            &format!("Show me the {}, please", page.name.replace('_', " ")),
        );
        let by_sentence = (app.view, app.shown, app.setup.section());
        let mut app = started();
        let argument = format!(r#"{{"page": "{}"}}"#, page.name);
        called(&mut app, "What is there for this?", "open_page", &argument);
        let by_model = (app.view, app.shown, app.setup.section());
        assert_ne!((by_model.0, by_model.1), before, "{}", page.name);
        assert_eq!(app.question, None);
        assert_eq!(app.messages[1].text, format!("Opened: {}.", page.title));
        // Without a device, these words mean the parts of this PC. For "power", see its card.
        if !matches!(page.id, PageId::Devices | PageId::Power | PageId::Clock) {
            assert_eq!(by_sentence, by_model, "{}", page.name);
        }
    }
}

#[test]
fn a_page_opens_in_both_languages() {
    let mut app = started();
    enter(&mut app, "Zeig mir meine Aufgaben");
    assert_eq!(app.view, View::Tasks);
    let mut app = started();
    enter(&mut app, "Open the network settings");
    assert_eq!(
        (app.view, app.setup.section()),
        (View::Setup, Section::Network)
    );
}

#[test]
fn an_update_needs_a_yes_from_a_person() {
    let mut app = with_update();
    enter(&mut app, "Install the update, please");
    let install = Call::Do(JobId::InstallUpdate);
    assert_eq!(app.question, Some(Question::Call(install)));
    assert_eq!(asked(&mut app), []);
    click(&mut app, Action::Run(install));
    assert_eq!(asked(&mut app), [UpdateRequest::Install]);
    assert_eq!(
        (app.view, app.setup.section()),
        (View::Setup, Section::Updates)
    );

    // Also a strong model cannot do it alone.
    let mut app = with_update();
    enter(&mut app, "Bring yourself up-to-date");
    app.model(text(
        0,
        r#"{"name": "do", "arguments": {"what": "install_update"}}"#,
    ));
    app.setup.models.writer = Some(model(SERVER, "strong"));
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.question, Some(Question::Call(install)));
    assert_eq!(app.messages[1].text, "Install the new version of EvolOS?");
    assert_eq!(asked(&mut app), []);
}

#[test]
fn updates_can_be_set_and_taken_back() {
    let mut app = started();
    enter(&mut app, "automatic updates");
    let hint = "New versions: Automatic. Write \"undo\" to take it back.";
    assert_eq!(app.status(), (hint.into(), false));
    assert_eq!(
        asked(&mut app),
        [UpdateRequest::Mode(UpdateMode::Automatic)]
    );
    enter(&mut app, "undo");
    assert_eq!(asked(&mut app).len(), 1);
    // What the user did not name needs a yes.
    app.model(ready(1));
    let argument = r#"{"setting": "updates", "value": "off"}"#;
    called(
        &mut app,
        "What about these updates?",
        "change_setting",
        argument,
    );
    assert!(matches!(app.question, Some(Question::Call(Call::Set(..)))));
    assert_eq!(app.messages[1].text, "New versions: Off?");
}

#[test]
fn music_goes_on_and_stops_with_a_model() {
    let mut app = started();
    enter(&mut app, "Halt die Musik an");
    assert_eq!(app.status(), ("Open some music first.".into(), true));
    play_music(&mut app);
    app.take_effects();
    let pause = r#"{"what": "pause_music"}"#;
    called(
        &mut app,
        "Somebody calls me, no more music now",
        "do",
        pause,
    );
    assert_eq!(app.question, None);
    let effects = app.take_effects();
    let is_music = |effect: &Effect| matches!(effect, Effect::Player(_));
    assert!(effects.iter().any(is_music), "{effects:?}");
    // Nothing in this question is about music.
    called(&mut app, "How are you?", "do", r#"{"what": "next_song"}"#);
    let next = Call::Do(JobId::NextSong);
    assert_eq!(app.question, Some(Question::Call(next)));
}

#[test]
fn music_off_means_the_song_if_there_is_one() {
    for text in ["Turn the music off", "Mach die Musik aus"] {
        let mut app = started();
        plug_speakers(&mut app);
        enter(&mut app, text);
        assert_eq!(app.setup.loudness(), Some((true, 50, true)), "{text}");
        let mut app = started();
        play_music(&mut app);
        enter(&mut app, text);
        assert_eq!(app.setup.loudness(), Some((true, 50, false)), "{text}");
        let effects = app.take_effects();
        let pause = Effect::Player(PlayerRequest::Pause);
        assert!(effects.contains(&pause), "{text}: {effects:?}");
    }
}

#[test]
fn the_speakers_play_and_the_wifi_stays_until_a_yes() {
    let mut app = started();
    plug_speakers(&mut app);
    app.take_effects();
    enter(&mut app, "Test the speakers");
    let play = Effect::Setup(Request::Sound(MixerRequest::Try));
    assert!(app.take_effects().contains(&play));
    let mut app = started();
    enter(&mut app, "Leave the Wi-Fi");
    let why = "This PC is not connected to a Wi-Fi.";
    assert_eq!((app.status(), app.question), ((why.into(), true), None));
    let state = WifiState::Joining("Attic".into());
    let looking = false;
    let mut app = started();
    app.setup
        .wifi(evolos_protocol::WifiEvent::State { state, looking });
    app.take_effects();
    enter(&mut app, "Leave the Wi-Fi");
    let leave = Call::Do(JobId::LeaveWifi);
    assert_eq!(app.question, Some(Question::Call(leave)));
    assert_eq!(app.take_effects(), []);
    click(&mut app, Action::Run(leave));
    let sent = Effect::Setup(Request::Wifi(WifiRequest::Leave));
    assert!(app.take_effects().contains(&sent));
}

#[test]
fn a_new_chat_asks_what_it_always_asks() {
    let mut app = started();
    let forget = r#"{"what": "new_chat"}"#;
    called(&mut app, "Let us talk about something else", "do", forget);
    assert_eq!(app.question, Some(Question::NewChat));
}

#[test]
fn every_job_says_what_happens() {
    for job in &JOBS {
        let texts = texts_of(job.id);
        assert!(texts.done.ends_with('.') && texts.question.ends_with('?'));
        assert!(!texts.button.is_empty(), "{}", job.name);
    }
}

/// EvolOS never says that it cannot play music, only that it can add the player.
#[test]
fn a_wish_for_music_without_the_player_offers_it() {
    let fresh = || {
        let mut app = started();
        app.settings(SettingsEvent::AllSent);
        app.show(View::Chat);
        app.take_effects();
        app
    };
    let offer = Some(Question::Part(SystemPart::Music));
    for text in ["Open the music, please", "Zeig mir meine Musik"] {
        let mut app = fresh();
        enter(&mut app, text);
        assert_eq!((app.view, app.question), (View::Chat, offer), "{text}");
    }
    for (name, argument) in [
        ("open_page", r#"{"page": "music"}"#.to_string()),
        (
            "do",
            format!(r#"{{"what": "{}"}}"#, JobId::PlayMusic.job().name),
        ),
    ] {
        let mut app = fresh();
        called(&mut app, "Something for my ears", name, &argument);
        assert_eq!((app.view, app.question), (View::Chat, offer), "{name}");
        let text = &app.messages[1].text;
        assert_eq!(text, "Music is not on this PC yet. EvolOS can add it.");
        click(&mut app, Action::Agree);
        assert_eq!((app.view, app.question), (View::Music, None), "{name}");
    }
    let mut app = fresh();
    for id in [JobId::PauseMusic, JobId::NextSong, JobId::PreviousSong] {
        let problem = app.can_do(id).unwrap_err();
        assert!(problem.contains("add it"), "{problem}");
    }
    enter(&mut app, "Next song, please");
    assert_eq!(app.question, None);
}
