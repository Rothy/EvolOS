//! Plans that a device carries out by itself, from the sentence to the answer of the device.

use evolos_protocol::{OutputRule, RuleWhen};

use super::*;

/// The lamp goes on for five minutes when the door contact goes on.
fn bell() -> Plan {
    door(PlanDoes::OnFor(300))
}

fn rule(seconds: u32) -> OutputRule {
    let when = RuleWhen::Pressed {
        input: id("door"),
        time: seconds * 1000,
    };
    OutputRule {
        runs: true,
        when,
        longest: None,
    }
}

impl Home {
    /// The device says what its lamp does by itself.
    fn tell_rule(&mut self, rule: Option<OutputRule>) {
        self.tell_rule_that(rule, false);
    }

    fn tell_rule_that(&mut self, rule: Option<OutputRule>, waits: bool) {
        let output = id("lamp");
        self.tell(ControlEvent::Rule {
            output,
            rule,
            waits,
        });
    }

    /// The device says it, and that its lamp is off.
    fn tell_rule_and_off(&mut self, rule: Option<OutputRule>) {
        self.tell_rule(rule);
        self.measure("lamp", OFF);
    }

    /// The only request about a rule since the last time: its number, the new rule and the
    /// one before.
    #[track_caller]
    fn asked_rule(&mut self) -> (u32, Option<OutputRule>, Option<OutputRule>) {
        match &core::mem::take(&mut self.rules)[..] {
            [
                ControlRequest::KeepRule {
                    id: number,
                    output,
                    rule,
                    instead_of,
                },
            ] => {
                assert_eq!(*output, id("lamp"));
                (*number, rule.clone(), instead_of.clone())
            }
            other => panic!("{other:?}"),
        }
    }

    /// With one plan that the device has taken.
    fn with_bell() -> (Home, u32) {
        let mut home = Home::with_door(None);
        home.tell_rule_and_off(None);
        let number = home.make_plan(&bell());
        let (asked, new, before) = home.asked_rule();
        assert_eq!((new.as_ref(), before), (Some(&rule(300)), None));
        let note = home.tell(ControlEvent::Ruled { id: asked });
        assert_eq!(note, Some(Note::OnDevices(1)));
        // What the device has now comes a moment after the answer.
        assert_eq!(home.state_of(number), PlanState::OnDevice);
        home.tell_rule_and_off(new);
        assert_eq!(home.state_of(number), PlanState::OnDevice);
        assert!(home.rules.is_empty());
        (home, number)
    }

    /// The device measures this now.
    fn warmth(&mut self, thousandths: i32) {
        self.tell(ControlEvent::Bus {
            owner: [7; 16],
            is_accepted: true,
        });
        self.tell(ControlEvent::Sensor(DeviceSensor {
            id: id("5F:temperature"),
            part: "HTS221".into(),
            is_certain: true,
            what: "temperature".into(),
            unit: "°C".into(),
            thousandths: Some(thousandths),
            measured: Some(self.time),
            device: "balcony".into(),
            room: None,
            is_reached: true,
        }));
    }

    #[track_caller]
    fn resume(&mut self) {
        match core::mem::take(&mut self.rules)[..] {
            [ControlRequest::Resume { id, .. }] => _ = self.tell(ControlEvent::Ruled { id }),
            ref other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_device_does_it_and_evolos_does_not() {
    quiet_and_busy(|| {
        let (mut home, number) = Home::with_bell();
        home.open(true);
        assert_eq!(home.pass(10), [], "the device does it");
        home.measure("lamp", ON);
        home.pass(300);
        home.measure("lamp", OFF);
        assert!(home.rules.is_empty() && home.asked.is_empty());
        assert_eq!(home.state_of(number), PlanState::OnDevice);
    });
}

#[test]
fn without_a_word_of_the_device_evolos_does_it() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        let number = home.make_plan(&bell());
        assert!(home.rules.is_empty());
        home.open(true);
        assert_eq!(home.obey(), lamp(true));
        assert_eq!(home.state_of(number), PlanState::Running);

        // It moves only after the lamp is off again.
        home.open(false);
        home.tell_rule(None);
        home.measure("lamp", ON);
        assert!(home.rules.is_empty());
        assert_eq!(home.pass(300), lamp(false));
        assert_eq!(home.asked_rule().1, Some(rule(300)));
    });
}

#[test]
fn a_device_that_cannot_leaves_it_to_evolos() {
    let mut home = Home::with_door(None);
    home.tell_rule_and_off(None);
    let number = home.make_plan(&bell());
    let (asked, ..) = home.asked_rule();
    let problem = ControlProblem::NotAllowed;
    let note = home.tell(ControlEvent::Failed { id: asked, problem });
    assert_eq!(note, Some(Note::NotOnDevice(problem)));
    assert_eq!(home.state_of(number), PlanState::Ready);
    home.open(true);
    assert_eq!(home.obey(), lamp(true));
    assert!(home.rules.is_empty(), "it does not ask again and again");
}

#[test]
fn what_a_person_changes_or_removes_reaches_the_device() {
    let (mut home, number) = Home::with_bell();
    let short = door(PlanDoes::OnFor(60));
    home.save_plan(71, Some(number), &short);
    home.save(true);
    let (asked, new, before) = home.asked_rule();
    assert_eq!((&new, before), (&Some(rule(60)), Some(rule(300))));
    home.tell_rule(new);
    home.tell(ControlEvent::Ruled { id: asked });
    assert_eq!(home.state_of(number), PlanState::OnDevice);

    home.ask(AutomationRequest::RemovePlan { id: 72, number });
    home.save(true);
    let (asked, new, before) = home.asked_rule();
    assert_eq!((new, before), (None, Some(rule(60))));
    let note = home.tell(ControlEvent::Ruled { id: asked });
    assert_eq!(note, Some(Note::OnDevices(0)));
    home.tell_rule_and_off(None);
    assert!(home.rules.is_empty());
}

#[test]
fn after_a_restart_the_device_goes_on_alone() {
    let (home, number) = Home::with_bell();
    let state = home.kept.last().unwrap().clone();
    assert_eq!(state[0], STATE_FORM);

    let mut home = Home::with_door(Some(&state));
    home.open(true);
    assert_eq!(home.obey(), [], "nobody has heard of the device yet");
    home.open(false);
    // Somebody has switched the lamp while EvolOS was off.
    home.tell_rule_that(Some(rule(300)), true);
    home.measure("lamp", OFF);
    home.resume();
    home.open(true);
    assert_eq!(home.obey(), []);
    assert_eq!(home.state_of(number), PlanState::OnDevice);
}

/// Otherwise the button would do nothing until the device starts again.
#[test]
fn a_button_still_works_after_a_person_switched_the_lamp() {
    let (mut home, _) = Home::with_bell();
    home.switch("lamp", true);
    home.pass(20);
    assert!(home.rules.is_empty(), "the person wants light");
    home.switch("lamp", false);
    home.resume();
    home.pass(20);
    assert!(home.rules.is_empty());

    // A neighbor or the page of the device did it.
    home.tell_rule_that(Some(rule(300)), true);
    home.measure("lamp", ON);
    assert!(home.rules.is_empty());
    home.measure("lamp", OFF);
    home.resume();
}

/// The person once turned the lamp off, and now the button turns it on.
#[test]
fn what_a_device_does_by_itself_was_not_somebody_else() {
    let (mut home, _) = Home::with_bell();
    home.switch("lamp", false);
    home.pass(20);
    home.rules.clear();
    home.tell_rule(Some(rule(300)));
    let note = home.tell(ControlEvent::Thing(output("lamp", ON)));
    assert_eq!(note, None);
    home.tell_rule_that(Some(rule(300)), true);
    home.switch("lamp", false);
    let note = home.tell(ControlEvent::Thing(output("lamp", ON)));
    assert_eq!(note, Some(Note::ChangedElsewhere));
}

/// EvolOS begins, and the fan moves once it is cool again.
#[test]
fn a_fan_in_the_heat_moves_later() {
    let mut home = Home::with_door(None);
    home.tell_rule_and_off(None);
    home.warmth(26_000);
    let number = home.make_plan(&Plan {
        does: PlanDoes::While,
        ..warm()
    });
    assert_eq!(home.obey(), lamp(true));
    assert!(home.rules.is_empty());
    assert_eq!(home.state_of(number), PlanState::Running);
    home.warmth(20_000);
    assert_eq!(home.obey(), lamp(false));
    home.pass(1);
    let (asked, new, _) = home.asked_rule();
    home.tell_rule(new);
    home.tell(ControlEvent::Ruled { id: asked });
    assert_eq!(home.state_of(number), PlanState::OnDevice);
}

#[test]
fn a_device_that_does_not_take_a_change_is_not_silent() {
    let (mut home, number) = Home::with_bell();
    let stopped = Plan {
        runs: false,
        ..bell()
    };
    home.save_plan(71, Some(number), &stopped);
    home.save(true);
    let (asked, ..) = home.asked_rule();
    let problem = ControlProblem::NotAllowed;
    home.tell(ControlEvent::Failed { id: asked, problem });
    assert_eq!(home.state_of(number), PlanState::NotTaken);
}

#[test]
fn what_may_do_harm_now_ends_on_the_device() {
    let (mut home, number) = Home::with_bell();
    home.tell(ControlEvent::Thing(DeviceThing {
        harm: Harm::Possible,
        ..output("lamp", OFF)
    }));
    let (_, new, before) = home.asked_rule();
    assert_eq!((new, before), (None, Some(rule(300))));
    assert_eq!(home.state_of(number), PlanState::MayHarm);
}
