use super::*;
use crate::{
    tests::{KEY, OTHER, add, function},
    wifi::tests::{house, key, rules},
};
use evolos_device::{Kind, Rights};
use evolos_protocol::{DevicesRequest, Harm};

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

/// Its dialog for one more connection is open.
fn new_connection(rights: Rights) -> Devices {
    let mut view = Devices::default();
    add(&mut view, KEY, rights, &[function("light", Harm::Harmless)]);
    view.act(Action::Open(KEY));
    view.act(Action::AddFunction);
    view.take_effects();
    view
}

#[test]
fn a_connection_gets_what_somebody_said_in_any_order() {
    for (text, name, sort, pins) in [
        ("fan, switch, pin 4", "fan", Sort::Output, ("4", "")),
        ("pin 5; Contact; window", "window", Sort::Input, ("5", "")),
        (
            "Window contact at pin 5",
            "Window contact",
            Sort::Output,
            ("5", ""),
        ),
        (
            "parts, I2C bus, SDA 6, SCL 7",
            "parts",
            Sort::Bus,
            ("6", "7"),
        ),
        ("sensor", "", Sort::Input, ("", "")),
        ("light switch", "light switch", Sort::Output, ("", "")),
        ("pin board", "pin board", Sort::Output, ("", "")),
        ("pin 900", "pin 900", Sort::Output, ("", "")),
    ] {
        let mut view = new_connection(Rights::ALL);
        view.propose(text);
        let draft = &view.draft;
        assert_eq!(draft.name.text(), name, "{text}");
        assert!(draft.sort == sort, "{text}");
        assert_eq!((&*draft.pin.text(), &*draft.clock.text()), pins, "{text}");
        assert_eq!(view.take_effects(), [], "{text}");
    }
}

#[test]
fn only_a_person_says_that_a_switch_is_harmless() {
    let mut view = new_connection(Rights::ALL);
    view.propose("fan, harmless, switch, pin 4");
    view.propose("fan");
    view.act(Action::Save);
    let sent = format!("{:?}", view.take_effects());
    assert!(sent.contains("fan") && !sent.contains("Harmless"), "{sent}");
}

#[test]
fn an_open_connection_changes_only_in_what_was_said() {
    let mut view = new_connection(Rights::ALL);
    for (text, name, pin) in [("pin 5", "light", 5), ("lamp", "lamp", 8)] {
        open_light(&mut view);
        view.propose(text);
        view.act(Action::Save);
        let sent = view.take_effects();
        let is_it = |one: &DevicesRequest| {
            let DevicesRequest::Describe { functions, .. } = one else {
                return false;
            };
            let one = &functions[0];
            one.name == name && one.pin == pin && matches!(one.kind, Kind::Output { .. })
        };
        assert!(sent.iter().any(is_it), "{text}: {sent:?}");
        view = new_connection(Rights::ALL);
    }
    // Who may not change the setup sees no field for it.
    let mut rights = Rights::ALL;
    rights.develop = false;
    let mut view = new_connection(rights);
    open_light(&mut view);
    view.propose("lamp, pin 5");
    assert_eq!(
        (&*view.draft.name.text(), &*view.draft.pin.text()),
        ("light", "8")
    );
}

fn open_light(view: &mut Devices) {
    view.act(Action::Cancel);
    for step in view.steps_to_connection(KEY, "light").unwrap() {
        view.act(step);
    }
    assert_eq!(view.question, Some(Question::Function(Some(0))));
}

#[test]
fn the_output_of_the_other_device_is_chosen_and_the_person_still_agrees() {
    let all = ["light", "garden light", "heater"].map(|name| function(name, Harm::Harmless));
    for (text, device, output) in [
        ("heater", true, Some("heater")),
        ("Device 2: garden light", true, Some("garden light")),
        ("the light of Device 2", true, Some("light")),
        ("Device 2", true, None),
        // Its own output, and one that nobody has.
        ("button", false, None),
        ("pump", false, None),
    ] {
        let mut view = Devices::default();
        add(
            &mut view,
            KEY,
            Rights::ALL,
            &[function("button", Harm::Harmless)],
        );
        add(&mut view, OTHER, Rights::ALL, &all);
        view.act(Action::Open(KEY));
        view.act(Action::AskUse);
        view.take_effects();
        view.propose(text);
        assert_eq!(view.question, Some(Question::Use), "{text}");
        assert_eq!(view.draft.uses.acts(), device.then_some(OTHER), "{text}");
        assert_eq!(view.draft.uses.function(), output, "{text}");
        assert_eq!(view.take_effects(), [], "{text}");
        // Enter allows nothing.
        if output.is_some() {
            assert_eq!(view.focus, Some(Action::Cancel), "{text}");
        }
    }
}
