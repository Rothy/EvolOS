use super::*;
use crate::app::{Question, tests::*};
use evolos_actions::SettingValue;
use evolos_protocol::{End, MixerState, keys};

pub(crate) fn plug_speakers(app: &mut App) {
    app.setup.sound(MixerState {
        outputs: ["Built-in sound".into()].into(),
        volume: 50,
        ..MixerState::default()
    });
}

fn with_sound() -> App {
    let mut app = started();
    app.model(ready(1));
    plug_speakers(&mut app);
    app.take_effects();
    app
}

fn loudness(app: &App) -> (u8, bool) {
    let (_, volume, is_muted) = app.setup.loudness().unwrap();
    (volume, is_muted)
}

fn change(setting: &str, value: &str) -> String {
    let arguments = format!(r#"{{"setting": "{setting}", "value": "{value}"}}"#);
    format!(r#"{{"name": "change_setting", "arguments": {arguments}}}"#)
}

#[test]
fn a_sentence_changes_the_sound_and_takes_it_back() {
    let mut app = with_sound();
    enter(&mut app, "Make it louder, please");
    assert_eq!(loudness(&app), (60, false));
    let hint = "Volume: 60 %. Write \"undo\" to take it back.";
    assert_eq!(app.status(), (hint.into(), false));
    enter(&mut app, "undo");
    assert_eq!(loudness(&app), (50, false));
    enter(&mut app, "undo");
    assert_eq!(app.status(), (NOTHING_TO_UNDO.into(), true));
    enter(&mut app, "Mach den Ton aus");
    assert_eq!(loudness(&app), (50, true));
    enter(&mut app, "Lautstärke 30");
    assert_eq!(loudness(&app), (30, false));
    assert!(app.messages.is_empty(), "no model is asked");
}

#[test]
fn a_pc_without_sound_says_so() {
    let mut app = started();
    enter(&mut app, "louder");
    assert!(app.status().1 && app.status().0.contains("not ready"));
    app.setup.sound(MixerState::default());
    enter(&mut app, "louder");
    assert!(app.status().1 && app.status().0.contains("nothing to play on"));
}

#[test]
fn a_model_changes_what_the_user_wrote_about() {
    let mut app = with_sound();
    let question = "Could you turn the sound down so that the baby can sleep?";
    exchange(
        &mut app,
        question,
        &change("volume", "quieter"),
        End::Finished,
    );
    assert_eq!((app.question, loudness(&app)), (None, (40, false)));
    assert!(app.messages[1].text.starts_with("Volume: 40 %."));
}

#[test]
fn a_number_that_a_small_model_made_up_needs_a_yes() {
    let mut app = with_sound();
    let question = "Could you turn the sound down so that the baby can sleep?";
    exchange(&mut app, question, &change("volume", "5"), End::Finished);
    let exactly = Call::Set(SettingId::Volume, Change::To(SettingValue::Percent(5)));
    assert_eq!(app.question, Some(Question::Call(exactly)));
    assert_eq!(app.messages[1].text, "Volume: 5 %?");
    assert_eq!(loudness(&app), (50, false));
    press(&mut app, keys::ESCAPE);
    assert_eq!((app.question, loudness(&app)), (None, (50, false)));
}

#[test]
fn a_strong_model_chooses_a_number() {
    for (question, is_set) in [
        ("The baby sleeps next door, what about the sound?", true),
        ("Turn the sound down at 10 pm", false),
    ] {
        let mut app = with_sound();
        enter(&mut app, question);
        app.model(text(0, &change("volume", "5")));
        app.setup.models.writer = Some(model(SERVER, "strong"));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.question.is_none(), is_set, "{question}");
        assert_eq!(loudness(&app).0 == 5, is_set, "{question}");
    }
}
