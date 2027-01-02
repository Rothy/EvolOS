//! Automation runs on another EvolOS than the one that manages the devices.

use super::tests::*;
use super::*;
use crate::app::{Action, Question, View, tests::*};
use evolos_automation_view::Action as ThingChange;
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{
    AutomationRequest, Contact, DeskState, DevicesState, ManagerInfo, UnitInfo, keys,
};
use std::time::Duration;

pub(crate) const CELLAR: PublicKey = PublicKey([1; 32]);
pub(crate) const KITCHEN: PublicKey = PublicKey([2; 32]);
const APART: &str = "Automation runs on another EvolOS";

/// The cellar started the unit, so it has no name of its own.
pub(crate) fn unit(me: PublicKey, active: PublicKey, runs: PublicKey) -> DevicesEvent {
    let managers = [(CELLAR, ""), (KITCHEN, "Kitchen")].map(|(key, name)| ManagerInfo {
        key,
        name: name.into(),
        is_active: key == active,
        is_me: key == me,
        contact: Contact::Connected,
        has_all: true,
        cannot_save: false,
        known: None,
        runs_automation: key == runs,
        can_run_automation: me == active && key != runs,
    });
    DevicesEvent::Unit(Some(UnitInfo {
        name: "Home".into(),
        managers: managers.into(),
    }))
}

fn all_texts(app: &mut App) -> String {
    texts(app).join(" ")
}

#[test]
fn the_active_manager_takes_automation_back() {
    let mut app = at_home();
    app.device(unit(CELLAR, CELLAR, CELLAR));
    assert!(!all_texts(&mut app).contains(APART));
    app.change_thing(ThingChange::RunHere);
    assert_eq!(app.take_effects(), [], "it runs here already");

    app.device(unit(CELLAR, CELLAR, KITCHEN));
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    let all = all_texts(&mut app);
    assert!(all.contains(APART) && all.contains("Run it here") && all.contains("Kitchen"));
    assert_eq!(app.view, View::Automation);
    app.change_thing(ThingChange::RunHere);
    let run = DevicesRequest::RunAutomation(CELLAR);
    assert_eq!(app.take_effects(), [Effect::Devices(run)]);
}

/// The user says it, and the same happens as with the buttons.
#[test]
fn a_sentence_takes_automation_back_and_ends_the_unit_after_a_yes() {
    let mut app = at_home();
    app.device(unit(CELLAR, CELLAR, KITCHEN));
    app.take_effects();
    app.show(View::Chat);
    enter(&mut app, "Run Automation here");
    let run = Effect::Devices(DevicesRequest::RunAutomation(CELLAR));
    assert!(app.take_effects().contains(&run));

    for (me, text, wrong, sent) in [
        (
            CELLAR,
            "End the unit",
            "Leave the unit",
            DevicesRequest::EndUnit,
        ),
        (
            KITCHEN,
            "Leave the unit",
            "End the unit",
            DevicesRequest::LeaveUnit,
        ),
    ] {
        let sent = Effect::Devices(sent);
        let mut app = at_home();
        app.device(unit(me, CELLAR, CELLAR));
        app.take_effects();
        app.show(View::Chat);
        enter(&mut app, wrong);
        assert_eq!(app.question, None, "{wrong}");
        assert!(app.status().0.contains("leave it"), "{:?}", app.status());

        enter(&mut app, text);
        let Some(Question::Call(call)) = app.question else {
            panic!("no card for {text}");
        };
        assert!(!app.take_effects().contains(&sent), "nobody agreed yet");
        click(&mut app, Action::Run(call));
        assert!(app.take_effects().contains(&sent), "{text}");
    }
}

/// It keeps the list already, so no question comes, and nobody may say that one does.
#[test]
fn who_keeps_the_list_cannot_take_it_over() {
    let mut app = at_home();
    app.device(unit(CELLAR, CELLAR, CELLAR));
    app.show(View::Chat);
    enter(&mut app, "Take over the devices");
    assert_eq!(app.view, View::Devices);
    assert!(app.status().0.contains("already"), "{:?}", app.status());
}

#[test]
fn nobody_takes_it_back_while_the_stick_would_forget_that() {
    let mut app = at_home();
    let mut event = unit(CELLAR, CELLAR, KITCHEN);
    if let DevicesEvent::Unit(Some(unit)) = &mut event {
        unit.managers[0].can_run_automation = false;
    }
    app.device(event);
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    let all = all_texts(&mut app);
    assert!(all.contains(APART) && !all.contains("Run it here"));
    app.change_thing(ThingChange::RunHere);
    assert_eq!(app.take_effects(), []);
}

#[test]
fn a_passive_manager_cannot_take_automation() {
    let mut app = at_home();
    // The cellar has the devices, and somebody separated the kitchen from it.
    let mut event = unit(CELLAR, CELLAR, KITCHEN);
    if let DevicesEvent::Unit(Some(unit)) = &mut event {
        unit.managers[0].is_me = false;
        unit.managers.push(ManagerInfo {
            key: PublicKey([3; 32]),
            name: "Office".into(),
            is_me: true,
            is_active: false,
            runs_automation: false,
            can_run_automation: false,
            ..unit.managers[1].clone()
        });
    }
    app.device(event);
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    let all = all_texts(&mut app);
    assert!(all.contains(APART) && all.contains("Kitchen") && !all.contains("Run it here"));
    app.change_thing(ThingChange::RunHere);
    assert_eq!(app.take_effects(), []);
}

/// The kitchen sees the devices of the cellar, but none of its automations.
#[test]
fn the_other_computer_of_a_unit_says_where_automation_runs() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, CELLAR));
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    let all = all_texts(&mut app);
    assert!(all.contains(APART), "{all}");
    assert!(all.contains("The EvolOS that started the unit"), "{all}");
    assert!(!all.contains("Run it here"), "{all}");
    app.change_thing(ThingChange::RunHere);
    assert_eq!(app.take_effects(), []);
}

/// The page of a device can do nothing while the computer with the list is away.
#[test]
fn nobody_is_sent_to_a_page_that_can_do_nothing_now() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, CELLAR));
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    for (desk, can_change) in [
        (DeskState::Open, true),
        (DeskState::Away, false),
        (DeskState::Asking, true),
        (DeskState::Older, false),
        (DeskState::Newer, false),
    ] {
        app.device(DevicesEvent::Desk(desk));
        let all = all_texts(&mut app);
        assert!(all.contains(APART), "{all}");
        let all = all.split_whitespace().collect::<Vec<_>>().join(" ");
        let is_sent = all.contains("open the page of a device here");
        assert_eq!(is_sent, can_change, "{desk:?}: {all}");
    }
}

#[test]
fn whoever_runs_it_names_the_evolos_with_the_devices() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, KITCHEN));
    let all = all_texts(&mut app);
    assert!(!all.contains("Managed by"), "all is well: {all}");
    app.automation(AutomationEvent::Devices(DevicesState::Missing));
    let all = all_texts(&mut app);
    assert!(
        all.contains("Managed by") && all.contains("The EvolOS that started the unit"),
        "{all}"
    );
}

/// The kitchen runs Automation and does not get to the devices of the cellar.
fn cut_off(contact: Contact) -> String {
    let mut app = at_home();
    let mut event = unit(KITCHEN, CELLAR, KITCHEN);
    if let DevicesEvent::Unit(Some(unit)) = &mut event {
        unit.managers[0].contact = contact;
    }
    app.device(event);
    app.automation(AutomationEvent::Devices(DevicesState::Missing));
    let all = all_texts(&mut app);
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn whoever_was_removed_learns_what_helps() {
    let all = cut_off(Contact::Refused);
    assert!(
        all.contains("leave it, and join again") && all.contains("Show devices"),
        "{all}"
    );
    assert!(!all.contains("switched on"), "it is on: {all}");
}

/// It is older, or it could not read who runs Automation. Then it runs it itself.
#[test]
fn a_connected_manager_that_does_not_help_is_no_question_of_its_power() {
    let all = cut_off(Contact::Connected);
    assert!(
        all.contains("is connected") && all.contains("switch your things there"),
        "{all}"
    );
    assert!(!all.contains("switched on"), "it is on: {all}");
    let all = cut_off(Contact::Lost(Duration::ZERO));
    assert!(all.contains("switched on"), "{all}");
}

/// This computer shows the page as the one with the list does, also with the rights.
#[test]
fn why_something_cannot_be_switched_is_on_the_page_of_the_device() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, KITCHEN));
    app.change_thing(ThingChange::Switch(1, true));
    let effects = app.take_effects();
    let mut wishes = effects.iter().filter_map(|effect| match effect {
        Effect::Automation(AutomationRequest::Switch { id, thing, .. }) => Some((*id, thing)),
        _ => None,
    });
    let (id, thing) = wishes.next().expect("a wish");
    let problem = evolos_protocol::ControlProblem::NotAllowed;
    let thing = thing.clone();
    app.automation(AutomationEvent::Failed { id, problem });
    let all = all_texts(&mut app);
    let text = "The page of the device says why.";
    assert!(all.contains(text), "{all}");

    app.automation(AutomationEvent::Gone(thing.clone()));
    app.automation(AutomationEvent::Thing(evolos_protocol::Thing {
        id: thing,
        kind: evolos_protocol::ThingKind::Output,
        about: String::new(),
        harm: Harm::Harmless,
        from: "Box in the hall".into(),
        room: None,
        desired: None,
        reported: Some(true),
        measured: None,
        changed_elsewhere: None,
        is_reached: true,
        may_switch: false,
    }));
    let all = all_texts(&mut app);
    let text = "Only to look at. The page of the device says why";
    assert!(all.contains(text), "{all}");
}

/// The question comes from the active manager. The names on the card come from the
/// copy of the list here.
#[test]
fn the_card_on_a_passive_manager_knows_what_it_is_about() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, KITCHEN));
    app.change_thing(ThingChange::Switch(1, true));
    let effects = app.take_effects();
    let is_wish =
        |one: &Effect| matches!(one, Effect::Automation(AutomationRequest::Switch { .. }));
    assert!(effects.iter().any(is_wish));
    ask(&mut app, question(5, "heater", true));
    assert_eq!(app.question, Some(Question::Automation));
    let all = all_texts(&mut app);
    for text in [
        "heater",
        "Box in the hall",
        "Hall",
        "Heating rod",
        "You said that this can do harm.",
    ] {
        assert!(all.contains(text), "{text} in {all}");
    }
    pass(&mut app, 1000);
    press(&mut app, keys::ENTER);
    assert_eq!(answers(&mut app), [(5, false)], "Enter alone says no");

    app.change_thing(ThingChange::Switch(2, true));
    ask(&mut app, question(6, "pump", true));
    pass(&mut app, 1000);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [(6, true)]);
}

/// Nobody pressed a switch here, whatever another EvolOS claims.
#[test]
fn a_question_that_nobody_caused_gets_no_card() {
    let mut app = at_home();
    app.device(unit(KITCHEN, CELLAR, KITCHEN));
    ask(&mut app, question(5, "heater", true));
    assert_eq!(app.question, None);
    assert_eq!(answers(&mut app), [(5, false)]);
}

#[test]
fn a_person_moves_automation_from_the_unit() {
    let mut app = at_home();
    app.device(unit(CELLAR, CELLAR, CELLAR));
    app.act(Action::OpenDevices);
    let run = Effect::Devices(DevicesRequest::RunAutomation(KITCHEN));
    app.change_device(DeviceChange::AskManager(KITCHEN));
    app.change_device(DeviceChange::AskRunThere(KITCHEN));
    app.view();
    press(&mut app, keys::ENTER);
    assert!(!app.take_effects().contains(&run), "Enter alone says no");
    app.change_device(DeviceChange::AskManager(KITCHEN));
    app.change_device(DeviceChange::AskRunThere(KITCHEN));
    app.change_device(DeviceChange::Agree);
    let effects = app.take_effects();
    assert!(effects.contains(&run), "{effects:?}");
    app.device(unit(CELLAR, CELLAR, KITCHEN));
    assert!(all_texts(&mut app).contains("Automation runs on"));
}

/// The devices cell ended. A new one tells everything again.
#[test]
fn without_a_unit_nobody_claims_to_know_where_it_runs() {
    let mut app = at_home();
    app.device(unit(CELLAR, CELLAR, KITCHEN));
    app.devices_lost();
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    assert!(!all_texts(&mut app).contains(APART));
}

#[test]
fn a_person_lets_automation_forget_what_it_cannot_read() {
    let mut app = at_home();
    app.automation(AutomationEvent::Unreadable(true));
    app.change_thing(ThingChange::AskToForget(true));
    assert_eq!(app.take_effects(), [], "not yet");
    app.change_thing(ThingChange::Forget);
    let forget = DevicesRequest::StartAutomationOver;
    assert_eq!(app.take_effects(), [Effect::Devices(forget)]);
}
