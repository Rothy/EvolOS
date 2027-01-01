use super::*;
use crate::{
    app::{Effect, Question, View, tests::*},
    music::tests::play_music,
};
use alloc::vec::Vec;
use evolos_protocol::{End, OwnFilesRequest, SettingsEvent};

fn called(app: &mut App, question: &str, what: &str, name: &str) {
    let answer =
        format!(r#"{{"name": "choose", "arguments": {{"what": "{what}", "name": "{name}"}}}}"#);
    exchange(app, question, &answer, End::Finished);
}

fn opened(app: &mut App) -> Vec<u32> {
    let all = app.take_effects().into_iter();
    let files = all.filter_map(|effect| match effect {
        Effect::OwnFiles(OwnFilesRequest::Open(number)) => Some(number),
        _ => None,
    });
    files.collect()
}

#[test]
fn a_song_plays_if_the_person_wrote_its_name() {
    let mut app = started();
    play_music(&mut app);
    called(
        &mut app,
        "I would love to hear morning",
        "play_song",
        "Morning",
    );
    assert_eq!(app.question, None);
    assert_eq!(app.messages[1].text, "Playing Morning.");
    assert_eq!(opened(&mut app), [1]);
}

#[test]
fn a_song_for_later_does_not_play_now() {
    for (name, text, is_later) in [
        ("Morning", "I would love to hear morning", false),
        ("Morning", "Play \"Morning\", please", false),
        ("Evening rain", "I want to hear Evening Rain!", false),
        ("Morning", "Tomorrow at 7 I want to hear Morning", true),
        // The name is no piece of another word, and half of it is not the name.
        ("M", "play M tomorrow", true),
        ("Evening rain", "play some rain tomorrow evening", true),
        ("", "play it tomorrow", true),
        ("?", "play it tomorrow", true),
    ] {
        assert_eq!(is_later_without(name, text), is_later, "{name}: {text}");
    }
    let mut app = started();
    play_music(&mut app);
    let text = "Tomorrow at 7 I want to hear Morning";
    called(&mut app, text, "play_song", "Morning");
    assert!(opened(&mut app).is_empty());
}

#[test]
fn a_song_that_a_model_chose_needs_a_yes() {
    let mut app = started();
    play_music(&mut app);
    called(&mut app, "Something for bad weather", "play_song", "rain");
    let play = Call::Choose(PickId::PlaySong);
    assert_eq!(app.question, Some(Question::Call(play)));
    assert_eq!(app.messages[1].text, "Play Evening rain?");
    assert!(opened(&mut app).is_empty());
    click(&mut app, Action::Run(play));
    assert_eq!(opened(&mut app), [2]);
    assert_eq!(app.question, None);
    // What was agreed to once happens once.
    app.choose(PickId::PlaySong);
    assert!(opened(&mut app).is_empty());
}

#[test]
fn what_is_not_there_is_said() {
    let mut app = started();
    play_music(&mut app);
    for (what, name, text) in [
        ("play_song", "Thunder", "There is no music with this name."),
        (
            "use_model",
            "llama",
            "EvolOS knows no model with this name.",
        ),
        (
            "remove_model",
            "llama",
            "EvolOS knows no model with this name.",
        ),
    ] {
        called(&mut app, &format!("I want {name}"), what, name);
        let last = app.messages.last().unwrap();
        assert_eq!((last.text.as_str(), app.question), (text, None));
    }
    let mut app = started();
    app.settings(SettingsEvent::AllSent);
    app.show(View::Chat);
    called(&mut app, "I want to hear Morning", "play_song", "Morning");
    assert!(app.messages[1].text.contains("to add it"));
}

#[test]
fn a_long_name_fits_on_the_card() {
    assert_eq!(short("Morning".into()), "Morning");
    let long = short("ä ".repeat(300));
    assert!(long.chars().count() <= MOST + 1 && long.ends_with("ä…"));
}

#[test]
fn every_thing_has_a_card() {
    for pick in &evolos_actions::PICKS {
        let (question, button) = card_of(pick.id);
        assert!(question.ends_with('?') && !button.is_empty());
    }
}
