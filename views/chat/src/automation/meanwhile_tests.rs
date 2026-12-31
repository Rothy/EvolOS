//! Another computer changes a device while a card here asks about it.

use super::{
    group_tests::{GARDEN, wishes, with},
    tests::*,
    *,
};
use crate::app::{View, tests::*};
use crate::devices::tests::info;
use evolos_actions::Call;
use evolos_automation_view::Action as ThingChange;
use evolos_device::{Function as Of, Kind};
use evolos_devices_view::explain;
use evolos_protocol::{DeviceInfo, DeviceProblem, FunctionInfo, Said};
use std::vec;

type Change = fn(&mut DeviceInfo, &mut Vec<FunctionInfo>);

/// The box in the hall as in both test homes, but for this change.
fn block(change: Change) -> Vec<DevicesEvent> {
    let output = |name: &str, about: &str, harm| FunctionInfo {
        function: Of {
            name: name.try_into().unwrap(),
            pin: 8,
            kind: Kind::Output {
                active_low: false,
                safe: false,
            },
        },
        said: Said {
            about: about.into(),
            harm,
        },
        on: None,
    };
    let mut functions = vec![
        output("heater", "Heating rod", Harm::Possible),
        output("pump", "", Harm::Unknown),
    ];
    let mut device = info(HALL, "Box in the hall");
    device.tags = vec![Tag {
        group: Some("room".into()),
        value: "Hall".into(),
    }];
    change(&mut device, &mut functions);
    device.functions = functions.len() as u8;
    let mut events = vec![DevicesEvent::Device(device)];
    let functions = functions.into_iter().enumerate();
    events.extend(functions.map(|(index, function)| DevicesEvent::Function {
        device: HALL,
        index: index as u8,
        function,
    }));
    events
}

/// Something else on the card.
const OTHERS: [Change; 6] = [
    |device, _| device.name = "Box in the attic".into(),
    |device, _| device.tags[0].value = "Attic".into(),
    |device, _| device.tags.clear(),
    |_, functions| functions[0].said.about = "Siren".into(),
    |_, functions| functions[0].said.harm = Harm::Unknown,
    |_, functions| _ = functions.remove(0),
];
/// Nothing that a person read there.
const SAME: [Change; 4] = [
    |_, _| {},
    |_, functions| functions[0].on = Some(true),
    |device, _| device.is_connected = false,
    |_, functions| functions[1].said.about = "Pond".into(),
];

fn is_told(app: &App) -> bool {
    app.hint == Some((explain(&DeviceProblem::ChangedMeanwhile), true))
}

/// Sends the block, and looks at the card before its last event.
fn arrives(app: &mut App, change: Change) {
    let card = app.question;
    let mut events = block(change);
    let last = events.pop();
    for event in events {
        app.device(event);
        assert_eq!(app.question, card, "half a device says nothing");
    }
    last.into_iter().for_each(|event| app.device(event));
    pass(app, 0);
}

#[test]
fn the_question_of_automation_closes_with_a_no() {
    for (at, change) in OTHERS.into_iter().enumerate() {
        let mut app = asked();
        arrives(&mut app, change);
        assert_eq!(app.question, None, "{at}");
        assert_eq!(answers(&mut app), [(5, false)], "{at}");
        assert!(is_told(&app), "{at}");
    }
    for (at, change) in SAME.into_iter().enumerate() {
        let mut app = asked();
        arrives(&mut app, change);
        assert_eq!(app.question, Some(Question::Automation), "{at}");
        assert_eq!(answers(&mut app), [], "{at}");
        assert!(!is_told(&app), "{at}");
    }
}

#[test]
fn the_card_of_a_group_closes_and_switches_nothing() {
    for (is_other, changes) in [(true, &OTHERS[..]), (false, &SAME[..2])] {
        for (at, change) in changes.iter().enumerate() {
            let mut app = with(&["heater", "pump"]);
            app.change_thing(ThingChange::SwitchGroup(GARDEN, true));
            pass(&mut app, 0);
            assert_eq!(app.question, Some(Question::Group));
            arrives(&mut app, *change);
            assert_eq!(app.question.is_none(), is_other, "{at}");
            assert_eq!(is_told(&app), is_other, "{at}");
            assert_eq!(wishes(&mut app), [], "{at}");
        }
    }
}

#[test]
fn the_card_of_an_order_closes_and_switches_nothing() {
    for (is_other, changes) in [(true, &OTHERS[..]), (false, &SAME[..])] {
        for (at, change) in changes.iter().enumerate() {
            let mut app = at_home();
            app.show(View::Chat);
            enter(&mut app, "turn on the heater");
            let is_order = matches!(
                app.question,
                Some(Question::Call(Call::SwitchDevice(_, true)))
            );
            assert!(is_order, "{:?}", app.question);
            assert!(texts(&mut app).join(" ").contains("Heating rod"));
            arrives(&mut app, *change);
            assert_eq!(app.question.is_none(), is_other, "{at}");
            assert_eq!(is_told(&app), is_other, "{at}");
            let effects = app.take_effects();
            assert!(!effects.iter().any(|it| matches!(it, Effect::Devices(_))));
        }
    }
}
