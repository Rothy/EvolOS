use evolos_device::PublicKey;
use evolos_elements::font::Fonts;
use evolos_protocol::{
    Contact, DevicesEvent, DevicesRequest, JoinProblem, Joining, ManagerInfo, UnitInfo,
};

use crate::{Action, Devices, Field};

fn named(name: &str) -> DevicesEvent {
    with_managers(name, [manager(1, "")].into())
}

fn with_managers(name: &str, managers: Vec<ManagerInfo>) -> DevicesEvent {
    let name = name.into();
    DevicesEvent::Unit(Some(UnitInfo { name, managers }))
}

/// The first one is active, and is this EvolOS.
fn manager(number: u8, name: &str) -> ManagerInfo {
    ManagerInfo {
        key: PublicKey([number; 32]),
        name: name.into(),
        is_active: number == 1,
        is_me: number == 1,
        contact: Contact::None,
        has_all: true,
        cannot_save: false,
    }
}

fn passive() -> DevicesEvent {
    let mut managers = Vec::from([manager(1, ""), manager(2, "Kitchen")]);
    managers[0].is_me = false;
    managers[1].is_me = true;
    with_managers("Home", managers)
}

fn actions(view: &mut Devices) -> Vec<Action> {
    view.view(&mut Fonts::new(), (1366, 768));
    view.stops.iter().map(|stop| stop.action).collect()
}

#[test]
fn a_person_starts_a_unit_with_a_name() {
    let mut view = Devices::default();
    assert!(
        actions(&mut view).contains(&Action::AskUnit),
        "also without a device"
    );
    view.act(Action::AskUnit);
    assert_eq!(view.focus, Some(Action::Write(Field::Unit)));
    assert!(!actions(&mut view).contains(&Action::EndUnit));
    view.act(Action::Save);
    assert_eq!(view.take_effects(), []);
    assert!(view.draft.problem.contains("Write a name"));

    view.draft.unit.set(" Zuhause ");
    view.act(Action::Save);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::StartUnit("Zuhause".into())]
    );
    view.act(Action::Save);
    assert_eq!(view.take_effects(), [], "only once");
    assert!(view.question.is_some(), "until the service has it");
    view.event(named("Zuhause"));
    assert_eq!(view.question, None);
    assert!(view.has_any(), "a unit without devices can be seen too");
}

#[test]
fn a_unit_that_could_not_start_says_so() {
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    view.draft.unit.set("Home");
    view.act(Action::Save);
    view.event(DevicesEvent::Unit(None));
    assert!(view.question.is_some() && view.draft.problem.contains("random"));
}

#[test]
fn a_unit_gets_another_name_or_ends() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.act(Action::EndUnit);
    assert_eq!(view.take_effects(), [], "only in its dialog");
    view.act(Action::AskUnit);
    assert_eq!(view.draft.unit.text(), "Home");
    assert!(actions(&mut view).contains(&Action::EndUnit));
    view.draft.unit.set("Workshop");
    view.act(Action::Save);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::RenameUnit("Workshop".into())]
    );
    view.event(named("Workshop"));
    view.act(Action::AskUnit);
    view.act(Action::EndUnit);
    assert_eq!(view.take_effects(), [DevicesRequest::EndUnit]);
    assert_eq!(view.question, None);
    view.lost();
    assert!(view.unit.is_none(), "a new service tells it again");
}

#[test]
fn the_unit_stays_when_a_device_goes() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.event(DevicesEvent::Removed(PublicKey([1; 32])));
    assert!(view.unit.is_some());
}

#[test]
fn a_person_joins_a_unit_and_compares_the_digits() {
    let mut view = Devices::default();
    view.act(Action::AskUnit);
    assert!(actions(&mut view).contains(&Action::FindUnits));
    view.act(Action::FindUnits);
    assert_eq!(view.take_effects(), [DevicesRequest::FindUnits]);
    assert!(
        !actions(&mut view).contains(&Action::FindUnits),
        "one search"
    );
    for (id, name) in [([1; 16], "Home"), ([2; 16], "Office")] {
        let name = name.into();
        view.event(DevicesEvent::UnitFound { id, name });
    }
    view.event(DevicesEvent::UnitsSearched);
    let shown = actions(&mut view);
    assert!(shown.contains(&Action::Join(0)) && shown.contains(&Action::Join(1)));
    assert!(shown.contains(&Action::FindUnits));
    view.act(Action::Join(1));
    assert_eq!(view.take_effects(), [DevicesRequest::JoinUnit([2; 16])]);

    view.act(Action::SameDigits);
    assert_eq!(view.take_effects(), [], "there are none yet");
    view.event(DevicesEvent::Joining(Joining::Digits(42)));
    assert!(actions(&mut view).contains(&Action::SameDigits));
    assert_eq!(
        view.focus,
        Some(Action::Cancel),
        "nobody agrees by accident"
    );
    view.act(Action::SameDigits);
    assert_eq!(view.take_effects(), [DevicesRequest::SameDigits]);
    view.event(DevicesEvent::Joining(Joining::OtherScreen));
    assert!(!actions(&mut view).contains(&Action::SameDigits));
    view.event(passive());
    view.event(DevicesEvent::Joining(Joining::Joined));
    let shown = actions(&mut view);
    assert!(shown.contains(&Action::LeaveUnit));
    for action in [Action::EndUnit, Action::Save, Action::AskAllow] {
        assert!(!shown.contains(&action), "{action:?}");
    }
    assert_eq!(view.take_effects(), []);
    view.act(Action::EndUnit);
    view.act(Action::Save);
    assert_eq!(view.take_effects(), [], "only the active manager can");
    view.act(Action::LeaveUnit);
    assert_eq!(view.take_effects(), [DevicesRequest::LeaveUnit]);
}

#[test]
fn closing_the_dialog_stops_joining() {
    let mut view = Devices::default();
    view.event(named("Home"));
    for joining in [Joining::Allowed, Joining::Digits(7), Joining::OtherScreen] {
        view.act(Action::AskAllow);
        view.act(Action::Save);
        assert_eq!(view.take_effects(), [], "without a name");
        view.draft.unit.set("Kitchen");
        view.act(Action::Save);
        let allow = DevicesRequest::AllowJoin("Kitchen".into());
        assert_eq!(view.take_effects(), [allow]);
        view.event(DevicesEvent::Joining(joining));
        view.act(Action::Cancel);
        assert_eq!(view.take_effects(), [DevicesRequest::StopJoining]);
        // What still arrives opens nothing.
        view.event(DevicesEvent::Joining(Joining::Digits(8)));
        assert_eq!(view.question, None);
    }
    view.act(Action::AskAllow);
    view.draft.unit.set("Kitchen");
    view.act(Action::Save);
    view.take_effects();
    let failed = Joining::Failed(JoinProblem::TimedOut);
    view.event(DevicesEvent::Joining(failed));
    assert!(actions(&mut view).contains(&Action::AskAllow));
    view.act(Action::Cancel);
    assert_eq!(view.take_effects(), [], "it is over already");
}

#[test]
fn an_evolos_with_a_unit_cannot_join_another_one() {
    let mut view = Devices::default();
    view.event(named("Home"));
    view.act(Action::FindUnits);
    assert_eq!(view.take_effects(), []);
    let shown = actions(&mut view);
    assert!(!shown.contains(&Action::FindUnits));
}

#[test]
fn a_manager_is_removed_after_a_question() {
    let mut view = Devices::default();
    let managers = [manager(1, ""), manager(2, "Kitchen")];
    view.event(with_managers("Home", managers.into()));
    view.act(Action::AskUnit);
    let kitchen = PublicKey([2; 32]);
    let ask = Action::AskRemoveManager;
    let shown = actions(&mut view);
    assert!(shown.contains(&ask(kitchen)) && !shown.contains(&ask(PublicKey([1; 32]))));
    view.act(ask(kitchen));
    assert_eq!(view.take_effects(), []);
    assert!(view.remove_manager_text(kitchen).0.contains("Kitchen"));
    view.act(Action::Agree);
    assert_eq!(
        view.take_effects(),
        [DevicesRequest::RemoveManager(kitchen)]
    );
}
