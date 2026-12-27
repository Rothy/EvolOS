use evolos_device::PublicKey;
use evolos_elements::font::Fonts;
use evolos_protocol::{DevicesEvent, DevicesRequest, UnitInfo};

use crate::{Action, Devices, Field};

fn named(name: &str) -> DevicesEvent {
    DevicesEvent::Unit(Some(UnitInfo { name: name.into() }))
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
