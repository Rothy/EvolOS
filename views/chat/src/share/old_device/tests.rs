use super::*;
use crate::{
    app::{Action, Question, tests::*},
    share::tests::shows,
    wish::tests::online,
};
use evolos_analysis_view::Action as Change;
use evolos_protocol::{
    AnalysisEvent, AnalysisState, AnalysisStep, Cloud, RemoteModel, Server, SharingEvent, SignIn,
};
use std::vec;

const NOTES: &str = "Chip X1, likely (https://example.com)";

fn begun(wants_to_share: bool) -> App {
    let mut app = started();
    app.setup.network = vec![online()];
    app.sharing_connected();
    app.setup.models.restore(RemoteModel {
        server: Server::Cloud(Cloud::Claude),
        name: "claude-sonnet".into(),
    });
    write(&mut app, "upcycle my gateway\n");
    assert!(shows(&mut app, "Share the results with everybody"));
    if !wants_to_share {
        app.change_analysis(Change::WantToShare);
    }
    app.change_analysis(Change::Begin);
    go_to(&mut app, AnalysisStep::Thinking);
    app
}

fn go_to(app: &mut App, step: AnalysisStep) {
    app.analysis(AnalysisEvent::State(AnalysisState {
        step,
        name: "Gateway".into(),
        ..AnalysisState::default()
    }));
}

fn found(app: &mut App, notes: &str, step: AnalysisStep) {
    app.analysis(AnalysisEvent::Said("I have a lead.".into()));
    let (text, first) = (notes.into(), true);
    app.analysis(AnalysisEvent::Notes { text, first });
    go_to(app, step);
}

/// Everything that goes to the sharing cell.
fn sent(app: &mut App) -> Vec<(u32, String)> {
    let mut all: Vec<(u32, String)> = Vec::new();
    for effect in caused(app) {
        if let Effect::Sharing(SharingRequest::OldDevice { id, text, .. }) = effect {
            match all.last_mut().filter(|last| last.0 == id) {
                Some(last) => last.1 += &text,
                None => all.push((id, text)),
            }
        }
    }
    all
}

#[test]
fn the_person_reads_everything_before_it_is_shared() {
    let mut app = begun(true);
    found(&mut app, NOTES, AnalysisStep::Photo);
    assert_eq!(app.question, None, "it is not over yet");
    app.change_analysis(Change::Close);
    assert_eq!(app.question, Some(Question::Share));
    assert!(
        shows(&mut app, "Chip X1, likely"),
        "the person reads it all"
    );
    assert_eq!(sent(&mut app), []);
    app.sharing(SharingEvent::State(SignIn::In));
    click(&mut app, Action::Share);
    let [(id, text)] = &sent(&mut app)[..] else {
        panic!("it was not sent once");
    };
    assert_eq!(*text, std::format!("Gateway\n\n{NOTES}"));

    write(&mut app, "upcycle\n");
    app.sharing(SharingEvent::Shared {
        id: *id,
        number: 7,
        by: "ada".into(),
    });
    assert!(shows(&mut app, "Shared as number 7 by ada"));
    assert_eq!(app.old_device_button(), None, "everybody has it already");
    app.change_analysis(Change::Close);
    assert_eq!(app.question, None);

    found(&mut app, "Chip X1, proven", AnalysisStep::Task);
    assert!(app.old_device_button().is_some(), "there is news");
}

#[test]
fn who_said_no_is_not_asked() {
    let mut app = begun(false);
    found(&mut app, NOTES, AnalysisStep::End);
    app.change_analysis(Change::Close);
    assert_eq!(app.question, None);
    write(&mut app, "upcycle\n");
    app.view();
    app.change_analysis(Change::Share);
    assert_eq!(app.question, Some(Question::Share));
    press(&mut app, evolos_protocol::keys::ESCAPE);
    assert_eq!(app.question, None);
    assert_eq!(sent(&mut app), []);
}

#[test]
fn a_no_is_enough_for_the_same_text() {
    let mut app = begun(true);
    found(&mut app, NOTES, AnalysisStep::End);
    assert_eq!(app.question, Some(Question::Share), "it is done");
    click(&mut app, Action::Cancel);
    app.change_analysis(Change::Close);
    assert_eq!(app.question, None);
    assert_eq!(sent(&mut app), []);
    assert_eq!(app.old_device_button(), Some("Share"));
}

#[test]
fn without_a_way_to_github_nothing_is_offered() {
    let mut app = begun(true);
    app.sharing_lost();
    found(&mut app, NOTES, AnalysisStep::End);
    app.change_analysis(Change::Close);
    assert_eq!((app.question, app.old_device_button()), (None, None));
}
