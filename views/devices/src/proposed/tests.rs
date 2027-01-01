use super::*;
use crate::wifi::tests::{house, key, rules};
use evolos_protocol::DevicesRequest;

fn open(view: &mut Devices, number: usize, action: Action) {
    view.act(Action::Cancel);
    view.act(Action::Open(key(number)));
    view.act(action);
}

#[test]
fn the_dialog_has_what_somebody_said_and_keeps_nothing_by_itself() {
    let mut view = house();
    view.take_effects();
    open(&mut view, 2, Action::AskName);
    view.propose("  Terrace\n");
    assert_eq!(view.draft.name.text(), "Terrace");
    assert_eq!(view.take_effects(), []);
    view.act(Action::Save);
    let sent = view.take_effects();
    let is_name = |one: &DevicesRequest| format!("{one:?}").contains("Terrace");
    assert!(sent.iter().any(is_name), "{sent:?}");
}

#[test]
fn new_tags_stand_behind_the_old_ones() {
    let mut view = house();
    open(&mut view, 1, Action::EditTags);
    view.propose("Lab");
    assert_eq!(view.tags.text(), "Room: Study, Lab");
    open(&mut view, 2, Action::EditTags);
    view.propose("Lab");
    assert_eq!(view.tags.text(), "Lab");
    view.act(Action::Cancel);
    view.act(Action::Back);
    view.act(Action::AskMore);
    view.propose("Ground floor");
    assert_eq!(view.tags.text(), "Ground floor");
}

#[test]
fn a_known_wifi_or_group_is_chosen_and_the_person_still_agrees() {
    let mut view = house();
    view.take_effects();
    let wifi = |act| Action::Wifi(act);
    view.act(wifi(WifiAct::Open));
    for (name, step) in [("nowhere", Step::Network), ("harbour", Step::Agree)] {
        view.act(wifi(WifiAct::Change(None)));
        view.propose(name);
        assert_eq!(view.question, Some(Question::Wifi(step)), "{name}");
        view.act(Action::Cancel);
    }
    rules(&mut view, &[("", "Home")]);
    for (name, step) in [("Cellar", Step::Group), ("garage", Step::Network)] {
        view.act(wifi(WifiAct::AskGroup));
        view.propose(name);
        assert_eq!(view.question, Some(Question::Wifi(step)), "{name}");
        view.act(Action::Cancel);
    }
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_proposal_without_a_dialog_changes_nothing() {
    let mut view = house();
    view.take_effects();
    view.propose("Terrace");
    assert_eq!((view.question, view.take_effects()), (None, vec![]));
}
