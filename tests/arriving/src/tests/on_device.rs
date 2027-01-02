//! An automation that its device carries out, from the wish of a person to a button that
//! works while EvolOS is off.

use evolos_device::{Reply, Request, Rights};

use super::*;
use crate::{
    AutomationRequest, DevicesRequest, Harm, Plan, PlanDoes, PlanStart, Said, Target, ThingId,
    kernel::kernel, owner,
};

const MINUTE: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(250);

fn ask(home: &mut Home, request: &AutomationRequest) {
    home.pc().automation.send(request).unwrap();
    home.settle();
}

fn rules(home: &mut Home) -> usize {
    match home.sensors[0].device.over_cable(Request::Rules) {
        Reply::Rules(rules) => rules.len(),
        reply => panic!("{reply:?}"),
    }
}

/// The person agreed to this automation, and now the device has it.
#[track_caller]
fn save(home: &mut Home, plan: Plan) {
    let (id, number) = (1000, None);
    ask(home, &AutomationRequest::SavePlan { id, number, plan });
    if home.wait(90, |home| rules(home) == 1) {
        return;
    }
    let told = &home.pc().told;
    let told = told[told.len().saturating_sub(30)..].to_vec();
    let log = kernel(|kernel| kernel.log.clone());
    panic!("the device gets nothing: {told:#?}\n{log:#?}");
}

/// Time for the device alone.
fn alone(home: &mut Home, time: Duration) {
    for _ in 0..time.as_millis() / STEP.as_millis() {
        home.sensors[0].go_on(STEP, &home.around);
    }
}

fn logged(words: &str) -> bool {
    kernel(|kernel| kernel.log.iter().any(|line| line.contains(words)))
}

/// A lamp and a button on one device. It may be changed, and the lamp harms nobody.
fn with_lamp() -> (Home, ThingId) {
    let mut home = unlocked();
    let sensor = home.add(Sensor::with_button(0));
    home.plug(0, sensor);
    home.wait_for("It can switch things.", 10);
    home.click("Use it");
    home.wait_for("garden light", 60);
    home.hang_up(sensor);
    let device = home.sensors[sensor].device.key();
    let Reply::Functions(functions) = home.sensors[sensor].device.over_cable(Request::Functions)
    else {
        panic!("no functions");
    };
    let functions = functions.into_iter().collect();
    let function = "garden light".to_owned();
    let about = "a lamp".into();
    let harm = Harm::Harmless;
    for request in [
        DevicesRequest::Allow {
            device,
            rights: Rights::ALL,
        },
        DevicesRequest::Accept { device, functions },
        DevicesRequest::Say {
            device,
            function: function.clone(),
            said: Said { about, harm },
        },
    ] {
        home.pc().devices.send(&request).unwrap();
        home.settle();
    }
    home.pass(MINUTE);
    let lamp = ThingId {
        owner: owner(&device),
        name: function,
    };
    (home, lamp)
}

fn when_pressed(lamp: &ThingId) -> Plan {
    let thing = ThingId {
        name: "button".into(),
        ..lamp.clone()
    };
    Plan {
        net: 1,
        start: PlanStart::Contact { thing, on: true },
        between: None,
        target: Target::Output(lamp.clone()),
        does: PlanDoes::OnFor(60),
        runs: true,
    }
}

#[test]
fn a_button_still_works_while_evolos_is_off() {
    let (mut home, lamp) = with_lamp();
    save(&mut home, when_pressed(&lamp));
    assert!(home.wait(30, |_| logged("plans that devices carry out: 1")));
    home.pass(MINUTE);
    assert!(!home.sensors[0].is_lit());

    // Nobody reads and nobody asks, and time passes only for the device.
    for _ in 0..2 {
        home.sensors[0].press(&home.around);
        assert!(home.sensors[0].is_lit());
        alone(&mut home, MINUTE / 2);
    }
    alone(&mut home, MINUTE / 4);
    assert!(home.sensors[0].is_lit(), "the second time began anew");
    alone(&mut home, MINUTE / 2);
    assert!(!home.sensors[0].is_lit());

    home.restart();
    open_keys(&mut home);
    home.pass(MINUTE);
    home.sensors[0].press(&home.around);
    home.pass(MINUTE / 2);
    assert!(home.sensors[0].is_lit());
    home.pass(MINUTE);
    assert!(!home.sensors[0].is_lit());
    assert!(!logged("turns on"), "EvolOS leaves it to the device");
    assert!(home.sensors[0].device.did.is_empty(), "nobody switched it");

    ask(
        &mut home,
        &AutomationRequest::RemovePlan {
            id: 1001,
            number: 1,
        },
    );
    assert!(home.wait(60, |home| rules(home) == 0), "it ends there too");
}

#[test]
fn a_person_who_turns_the_lamp_off_is_right_until_the_next_press() {
    let (mut home, lamp) = with_lamp();
    save(&mut home, when_pressed(&lamp));
    home.pass(MINUTE / 4);
    home.sensors[0].press(&home.around);
    assert!(home.sensors[0].is_lit());
    let off = AutomationRequest::Switch {
        id: 1001,
        thing: lamp,
        on: false,
    };
    ask(&mut home, &off);
    home.pass(Duration::from_secs(1));
    assert!(!home.sensors[0].is_lit());
    home.pass(MINUTE / 2);
    assert!(!home.sensors[0].is_lit(), "what the button began is over");
    home.sensors[0].press(&home.around);
    assert!(home.sensors[0].is_lit(), "and the rule goes on by itself");
    assert_eq!(rules(&mut home), 1);
}
