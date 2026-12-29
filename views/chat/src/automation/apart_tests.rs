//! Automation runs on another EvolOS than the one that manages the devices.

use super::tests::*;
use super::*;
use crate::app::{View, tests::*};
use evolos_automation_view::Action as ThingChange;
use evolos_devices_view::Action as DeviceChange;
use evolos_protocol::{AutomationRequest, Contact, DevicesState, ManagerInfo, UnitInfo, keys};

const CELLAR: PublicKey = PublicKey([1; 32]);
const KITCHEN: PublicKey = PublicKey([2; 32]);
const APART: &str = "Automation runs on another EvolOS";

/// The cellar started the unit, so it has no name of its own.
fn unit(me: PublicKey, active: PublicKey, runs: PublicKey) -> DevicesEvent {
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
