//! What a second look at the card and the list found.

use super::tests::*;
use super::*;
use crate::app::{View, tests::*};
use evolos_automation_view::Action as ThingChange;
use evolos_protocol::{AutomationRequest, ControlProblem, End, Thing, keys};

/// As the display sends a key that stays down: again after 450 ms, then
/// every 33 ms. Nothing tells these from new keys.
const REPEATS: [u64; 8] = [450, 33, 33, 33, 33, 33, 33, 33];

fn wishes(app: &mut App) -> Vec<(u32, bool)> {
    let effects = app.take_effects().into_iter();
    let wishes = effects.filter_map(|effect| match effect {
        Effect::Automation(AutomationRequest::Switch { id, on, .. }) => Some((id, on)),
        _ => None,
    });
    wishes.collect()
}

/// The focus is on the switch of the heater.
fn at_the_switch() -> App {
    let mut app = at_home();
    press(&mut app, keys::DOWN);
    app.view();
    press(&mut app, keys::DOWN);
    app.view();
    app
}

/// A harmless output, so there is no card. The device answers at once.
#[test]
fn a_held_enter_switches_only_once() {
    let mut app = at_the_switch();
    let mut all = Vec::new();
    for pause in [0].into_iter().chain(REPEATS) {
        pass(&mut app, pause);
        press(&mut app, keys::ENTER);
        for (id, on) in wishes(&mut app) {
            all.push(on);
            app.automation(AutomationEvent::Thing(Thing {
                reported: Some(on),
                desired: Some(on),
                ..thing("heater")
            }));
            app.automation(AutomationEvent::Switched { id, on });
        }
    }
    assert_eq!(all, [true], "Enter was pressed once");
}

/// The Enter that opened the card is still down.
#[test]
fn a_held_enter_does_not_answer_its_own_card() {
    let mut app = at_the_switch();
    press(&mut app, keys::ENTER);
    let mut cards = 0;
    let mut said = Vec::new();
    for pause in REPEATS {
        for (id, on) in wishes(&mut app) {
            cards += 1;
            ask(&mut app, question(cards, "heater", on));
            assert_eq!(app.question, Some(Question::Automation));
            said.push(id);
        }
        pass(&mut app, pause);
        press(&mut app, keys::ENTER);
        if app.question.is_none()
            && let Some(id) = said.pop()
        {
            let problem = ControlProblem::Declined;
            app.automation(AutomationEvent::Failed { id, problem });
        }
    }
    assert_eq!((cards, app.question), (1, Some(Question::Automation)));
}

/// From a view that the person made, over the list and the devices, and back.
#[test]
fn the_way_back_from_the_devices_does_not_forget_the_view_before() {
    const VIEW: &str = r#"{"title":"Counter","content":[{"text":"Hello"}]}"#;
    let mut app = started();
    exchange(&mut app, "I need a flibber", VIEW, End::Finished);
    app.view();
    let made = app.view;
    assert!(matches!(made, View::Made(_)));
    app.act(Action::OpenAutomation);
    app.change_thing(ThingChange::ShowDevices);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Automation);
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, made);
}
