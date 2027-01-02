use evolos_protocol::{PlanDoes, PlanStart, Side, Target};

use super::*;

const NOW: Duration = Duration::from_secs(1000);

fn id(name: &str) -> ThingId {
    ThingId {
        owner: [1; 16],
        name: name.into(),
    }
}

fn plan(start: PlanStart, does: PlanDoes, output: &str) -> Plan {
    Plan {
        net: 1,
        start,
        between: None,
        target: Target::Output(id(output)),
        does,
        runs: true,
    }
}

fn button(seconds: u32) -> Plan {
    let thing = id("button");
    let start = PlanStart::Contact { thing, on: true };
    plan(start, PlanDoes::OnFor(seconds), "lamp")
}

fn fan() -> Plan {
    let start = PlanStart::Value {
        sensor: id("5F:temperature"),
        side: Side::Above,
        at: 24_000,
    };
    plan(start, PlanDoes::While, "fan")
}

fn rule(plan: &Plan) -> OutputRule {
    rule_of(plan).unwrap().1
}

#[derive(Default)]
struct Home {
    placing: Placing,
    plans: BTreeMap<u32, Plan>,
    on: BTreeMap<ThingId, bool>,
    value: Option<i32>,
    is_running: bool,
    is_switching: bool,
    may_harm: bool,
}

impl Now for Home {
    fn is_on(&self, output: &ThingId) -> Option<bool> {
        self.on.get(output).copied()
    }

    fn value(&self, _: &ThingId) -> Option<i32> {
        self.value
    }

    fn is_switching(&self, _: &ThingId) -> bool {
        self.is_switching
    }
}

impl Home {
    fn with(plan: &Plan) -> Home {
        Home {
            plans: BTreeMap::from([(1, plan.clone())]),
            on: BTreeMap::from([(id("lamp"), false), (id("fan"), false)]),
            value: Some(20_000),
            ..Home::default()
        }
    }

    fn ask_at(&mut self, now: Duration) -> Option<ControlRequest> {
        let outputs = |plan: &Plan| match &plan.target {
            Target::Output(id) => vec![id.clone()],
            _ => vec![id("lamp"), id("fan")],
        };
        let plans = self.plans.iter().map(|(number, plan)| (*number, plan));
        let wanted = wanted(plans, outputs, |_| !self.may_harm, |_| self.is_running);
        let mut placing = core::mem::take(&mut self.placing);
        placing.look(&wanted, now, self);
        let next = placing.next(&wanted, self);
        self.placing = placing;
        next
    }

    fn ask(&mut self) -> Option<ControlRequest> {
        self.ask_at(NOW)
    }

    /// What it asks the device to do, and in place of what.
    #[track_caller]
    fn keeps(&mut self) -> (u32, Option<OutputRule>, Option<OutputRule>) {
        match self.ask() {
            Some(ControlRequest::KeepRule {
                id,
                rule,
                instead_of,
                ..
            }) => (id, rule, instead_of),
            other => panic!("{other:?}"),
        }
    }

    #[track_caller]
    fn resumes(&mut self) -> u32 {
        match self.ask() {
            Some(ControlRequest::Resume { id, .. }) => id,
            other => panic!("{other:?}"),
        }
    }

    fn told(&mut self, rule: Option<OutputRule>) {
        self.placing.told(id("lamp"), rule, false);
        self.placing.measured(&id("lamp"));
    }

    fn is_behind(&self, number: u32) -> bool {
        self.placing.is_behind(number, &self.plans[&number])
    }

    fn answer(&mut self, number: u32, result: Result<(), ControlProblem>) {
        assert!(self.placing.answered(number, result, NOW));
    }

    fn runs_here(&self, number: u32) -> bool {
        self.placing.runs_here(number, &self.plans[&number])
    }

    /// The device has the rule of the first plan, and nothing is open.
    fn placed(plan: &Plan) -> Home {
        let mut home = Home::with(plan);
        let output = rule_of(plan).unwrap().0;
        home.placing.told(output.clone(), None, false);
        home.placing.measured(&output);
        let (number, ..) = home.keeps();
        home.answer(number, Ok(()));
        assert_eq!(home.ask(), None);
        assert!(!home.runs_here(1));
        home
    }
}

#[test]
fn an_automation_moves_to_its_device() {
    let plan = button(300);
    let mut home = Home::with(&plan);
    assert_eq!(home.ask(), None, "nobody knows what the device has");
    assert!(home.runs_here(1));
    home.told(None);
    home.is_running = true;
    assert_eq!(home.ask(), None, "the lamp is still on");
    home.is_running = false;
    let (number, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (Some(rule(&plan)), None));
    assert!(!home.runs_here(1), "the device may have it already");
    assert!(home.placing.take_news(), "that is worth saving");
    assert!(!home.placing.is_on_device(&plan));
    assert_eq!(home.ask(), None, "one after the other");
    home.answer(number, Ok(()));
    assert!(home.placing.is_on_device(&plan));
    assert!(!home.runs_here(1));
    assert_eq!(home.ask(), None);
}

#[test]
fn a_change_and_an_end_reach_the_device() {
    let mut home = Home::placed(&button(300));
    home.plans.insert(1, button(60));
    let (number, asked, instead_of) = home.keeps();
    assert_eq!(asked, Some(rule(&button(60))));
    assert_eq!(instead_of, Some(rule(&button(300))));
    home.answer(number, Ok(()));
    assert_eq!(home.ask(), None);
    assert!(home.placing.is_on_device(&button(60)));

    home.plans.clear();
    let (number, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (None, Some(rule(&button(60)))));
    home.answer(number, Ok(()));
    assert!(home.placing.places().is_empty());
    assert_eq!(home.ask(), None);
}

#[test]
fn what_a_person_stops_or_calls_harmful_ends_on_the_device() {
    let mut home = Home::placed(&button(300));
    home.may_harm = true;
    assert_eq!(home.keeps().1, None);

    let mut home = Home::placed(&button(300));
    home.plans.get_mut(&1).unwrap().runs = false;
    assert_eq!(home.keeps().1, None);
}

/// A second one would wait on the device as long as the first one has the lamp.
#[test]
fn an_output_with_two_automations_stays_with_evolos() {
    let mut home = Home::placed(&button(300));
    let start = PlanStart::At {
        minute: 480,
        days: evolos_protocol::EVERY_DAY,
    };
    home.plans
        .insert(2, plan(start, PlanDoes::TurnsOff, "lamp"));
    let (number, asked, _) = home.keeps();
    assert_eq!(asked, None);
    home.answer(number, Ok(()));
    assert!(home.runs_here(1) && home.runs_here(2));
    assert_eq!(home.ask(), None);
    home.plans.remove(&2);
    assert_eq!(home.keeps().1, Some(rule(&button(300))));
}

#[test]
fn a_rule_of_somebody_else_stays() {
    let mut home = Home::with(&button(300));
    let theirs = OutputRule {
        runs: true,
        when: RuleWhen::Other,
        longest: Some(1000),
    };
    home.told(Some(theirs.clone()));
    assert_eq!(home.ask(), None);
    assert!(home.runs_here(1));

    // Somebody changes ours over the cable.
    let mut home = Home::placed(&button(300));
    home.told(Some(theirs));
    assert_eq!(home.ask(), None);
    assert!(home.runs_here(1) && home.placing.places().is_empty());
}

#[test]
fn a_device_that_lost_its_rule_gets_it_again() {
    let mut home = Home::placed(&button(300));
    home.told(None);
    assert!(home.runs_here(1));
    assert_eq!(
        home.ask(),
        None,
        "not at once, or it could go on without an end"
    );
    let next = home.ask_at(NOW + SOON);
    let Some(ControlRequest::KeepRule {
        rule: asked,
        instead_of,
        ..
    }) = next
    else {
        panic!("{next:?}");
    };
    assert_eq!((asked, instead_of), (Some(rule(&button(300))), None));
}

#[test]
fn after_a_restart_nothing_happens_twice() {
    let places = Home::placed(&button(300)).placing.places().clone();
    let mut home = Home::with(&button(300));
    home.placing.remember(places);
    assert!(!home.runs_here(1), "the device does it, reached or not");
    assert_eq!(home.ask(), None);
    home.told(Some(rule(&button(300))));
    assert!(home.placing.is_on_device(&button(300)));

    // Nobody saved that the device has it.
    let mut home = Home::with(&button(300));
    home.told(Some(rule(&button(300))));
    assert_eq!(home.ask(), None);
    assert!(!home.runs_here(1));
    // A person removed it while the device was away.
    home.placing.disconnected();
    home.plans.clear();
    assert_eq!(home.ask(), None);
    home.told(Some(rule(&button(300))));
    assert_eq!(home.keeps().1, None);
}

#[test]
fn what_a_device_refuses_stays_with_evolos() {
    for (problem, wait) in [
        (ControlProblem::TooOld, LATER),
        (ControlProblem::NotAllowed, LATER),
        (ControlProblem::Full, LATER),
        (ControlProblem::Unreachable, SOON),
        (ControlProblem::Changed, SOON),
    ] {
        let mut home = Home::with(&button(300));
        home.told(None);
        let (number, ..) = home.keeps();
        home.answer(number, Err(problem));
        assert!(home.runs_here(1), "{problem:?}");
        assert!(home.placing.places().is_empty());
        assert_eq!(home.ask(), None);
        assert_eq!(home.placing.deadline(NOW), Some(NOW + wait));
        assert!(home.ask_at(NOW + wait).is_some());
    }
    // Another sentence is not the same question.
    let mut home = Home::with(&button(300));
    home.told(None);
    let (number, ..) = home.keeps();
    home.answer(number, Err(ControlProblem::Refused));
    home.plans.insert(1, button(60));
    assert_eq!(home.keeps().1, Some(rule(&button(60))));
}

#[test]
fn a_button_works_again_once_the_lamp_is_off() {
    let mut home = Home::placed(&button(300));
    home.on.insert(id("lamp"), true);
    assert_eq!(home.ask(), None, "the button did it");
    home.placing.switched(&id("lamp"), false);
    assert_eq!(home.ask(), None, "a person wants light");
    home.on.insert(id("lamp"), false);
    home.is_switching = true;
    assert_eq!(home.ask(), None);
    home.is_switching = false;
    let number = home.resumes();
    home.answer(number, Ok(()));
    assert_eq!(home.ask(), None);
}

/// The connection breaks while a person has the lamp on. The change would reach the device as
/// soon as it is back, and turn the lamp off.
#[test]
fn a_rule_that_waits_is_not_changed_while_nobody_knows_the_lamp() {
    for new in [None, Some(button(60))] {
        let mut home = Home::placed(&button(300));
        home.placing.switched(&id("lamp"), false);
        home.on.insert(id("lamp"), true);
        home.plans = new.iter().map(|plan| (1, plan.clone())).collect();
        assert_eq!(home.ask(), None, "a person wants light");
        home.on.remove(&id("lamp"));
        assert_eq!(home.ask(), None, "the device is not reached");
        home.on.insert(id("lamp"), true);
        assert_eq!(home.ask(), None, "it still is on");
        home.on.insert(id("lamp"), false);
        let (_, now, before) = home.keeps();
        assert_eq!(now, new.as_ref().map(rule));
        assert_eq!(before, Some(rule(&button(300))));
    }
}

/// Somebody installed an older firmware. It keeps the rule, but cannot make it count again.
#[test]
fn a_rule_that_cannot_count_again_comes_back_to_evolos() {
    let mut home = Home::placed(&button(300));
    home.placing.switched(&id("lamp"), false);
    let number = home.resumes();
    home.answer(number, Err(ControlProblem::TooOld));
    assert!(!home.runs_here(1), "the device still has it");

    home.on.insert(id("lamp"), true);
    assert_eq!(home.ask(), None, "a person wants light");
    home.on.insert(id("lamp"), false);
    let (number, now, before) = home.keeps();
    assert_eq!((now, before), (None, Some(rule(&button(300)))));
    home.answer(number, Ok(()));
    assert!(home.runs_here(1));
    assert!(home.placing.places().is_empty());

    // It tries the same as with each device that is too old, and not again and again.
    let (number, now, _) = home.keeps();
    assert_eq!(now, Some(rule(&button(300))));
    home.answer(number, Err(ControlProblem::TooOld));
    assert!(home.runs_here(1));
    assert_eq!(home.ask(), None);
    assert_eq!(home.placing.deadline(NOW), Some(NOW + LATER));
}

/// With a new firmware, the device says its rule anew, and it can count again.
#[test]
fn a_rule_can_count_again_after_an_update() {
    let mut home = Home::placed(&button(300));
    home.placing.switched(&id("lamp"), false);
    let number = home.resumes();
    home.answer(number, Err(ControlProblem::TooOld));
    home.placing.disconnected();
    home.placing
        .told(id("lamp"), Some(rule(&button(300))), true);
    home.placing.measured(&id("lamp"));
    home.resumes();
}

/// Otherwise a fan that somebody switched off in the heat would go on again at once.
#[test]
fn a_fan_waits_until_the_value_agrees_with_the_person() {
    let mut home = Home::placed(&fan());
    (home.value, _) = (Some(26_000), home.on.insert(id("fan"), false));
    home.placing.switched(&id("fan"), false);
    assert_eq!(home.ask(), None);
    home.value = Some(23_800);
    assert_eq!(home.ask(), None, "between both limits, it stays as it was");
    home.value = None;
    assert_eq!(home.ask(), None);
    home.value = Some(23_000);
    home.resumes();

    let mut home = Home::placed(&fan());
    (home.value, _) = (Some(20_000), home.on.insert(id("fan"), true));
    home.placing.switched(&id("fan"), false);
    assert_eq!(home.ask(), None, "a person wants it on");
    home.value = Some(25_000);
    home.resumes();
}

/// It takes a while until the device answers, and a person does not wait for that.
#[test]
fn a_change_during_a_change_reaches_the_device() {
    let begin = || {
        let mut home = Home::placed(&button(300));
        home.plans.insert(1, button(60));
        let (number, ..) = home.keeps();
        home.plans.clear();
        assert_eq!(home.ask(), None);
        (home, number)
    };
    let (mut home, number) = begin();
    home.answer(number, Ok(()));
    let (_, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (None, Some(rule(&button(60)))));

    // Nobody hears the answer, also after a restart. The device has one or the other.
    for has in [60, 300] {
        let (home, _) = begin();
        let places = home.placing.places().clone();
        let mut home = Home::default();
        home.placing.remember(places);
        home.told(Some(rule(&button(has))));
        let (_, asked, instead_of) = home.keeps();
        assert_eq!((asked, instead_of), (None, Some(rule(&button(has)))));
    }

    let (mut home, number) = begin();
    home.answer(number, Err(ControlProblem::Refused));
    let (_, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (None, Some(rule(&button(300)))));
}

#[test]
fn what_nobody_confirmed_waits_for_the_word_of_the_device() {
    let begin = || {
        let mut home = Home::with(&button(300));
        home.told(None);
        let (number, ..) = home.keeps();
        home.answer(number, Err(ControlProblem::Unconfirmed));
        assert!(!home.runs_here(1), "the device may do it");
        assert_eq!(home.ask_at(NOW + LATER), None);
        home
    };
    let mut home = begin();
    home.told(Some(rule(&button(300))));
    assert!(home.placing.is_on_device(&button(300)));

    let mut home = begin();
    home.plans.clear();
    home.told(Some(rule(&button(300))));
    assert_eq!(home.keeps().1, None);

    let mut home = begin();
    home.told(None);
    assert_eq!(home.ask(), None);
    assert!(home.runs_here(1));
    assert!(home.ask_at(NOW + SOON).is_some());
}

/// Both would switch the same lamp.
#[test]
fn until_a_device_takes_a_change_only_the_device_acts_and_the_plan_says_so() {
    let mut home = Home::placed(&button(300));
    assert!(!home.is_behind(1));
    home.plans.insert(1, button(60));
    let (number, ..) = home.keeps();
    home.answer(number, Err(ControlProblem::NotAllowed));
    assert!(!home.runs_here(1) && home.is_behind(1));

    home.plans.get_mut(&1).unwrap().runs = false;
    assert!(home.is_behind(1), "it is stopped only here");
    home.plans.get_mut(&1).unwrap().runs = true;
    home.plans.get_mut(&1).unwrap().between = Some((1320, 360));
    assert!(!home.runs_here(1) && home.is_behind(1));

    // Another one for the same lamp.
    home.plans = BTreeMap::from([(2, button(60))]);
    assert!(!home.runs_here(2) && home.is_behind(2));
    home.plans.get_mut(&2).unwrap().runs = false;
    assert!(!home.is_behind(2), "the device does not know this one");
    let start = PlanStart::At {
        minute: 480,
        days: evolos_protocol::EVERY_DAY,
    };
    home.plans
        .insert(3, plan(start, PlanDoes::TurnsOff, "lamp"));
    assert!(home.runs_here(3) && !home.is_behind(3));
}

/// Each change of a rule turns its output off.
#[test]
fn a_change_leaves_a_lamp_on_that_a_person_has_turned_on() {
    let mut home = Home::with(&button(300));
    home.on.insert(id("lamp"), true);
    home.told(None);
    assert_eq!(home.ask(), None);
    home.on.insert(id("lamp"), false);
    home.keeps();

    let mut home = Home::placed(&button(300));
    home.plans.clear();
    home.placing.switched(&id("lamp"), false);
    home.on.insert(id("lamp"), true);
    assert_eq!(home.ask(), None, "its rule waits, so there is time");
    home.on.insert(id("lamp"), false);
    assert_eq!(home.keeps().1, None);

    // The button did it, so it ends with its automation.
    let mut home = Home::placed(&button(300));
    home.plans.clear();
    home.on.insert(id("lamp"), true);
    assert_eq!(home.keeps().1, None);
}

#[test]
fn a_fan_moves_only_while_its_value_is_all_right() {
    let mut home = Home::with(&fan());
    home.placing.told(id("fan"), None, false);
    home.placing.measured(&id("fan"));
    for value in [None, Some(24_001), Some(30_000)] {
        home.value = value;
        assert_eq!(home.ask(), None, "{value:?}");
    }
    home.value = Some(24_000);
    home.keeps();
}

/// Between the look and the moment when it leaves, EvolOS can begin to switch.
#[test]
fn a_request_that_is_not_right_any_more_does_not_leave() {
    let mut home = Home::with(&button(300));
    home.told(None);
    let is_running = core::cell::Cell::new(false);
    let plans = home.plans.clone();
    let wanted = || {
        let plans = plans.iter().map(|(number, plan)| (*number, plan));
        wanted(plans, |_| vec![id("lamp")], |_| true, |_| is_running.get())
    };
    let mut placing = core::mem::take(&mut home.placing);
    placing.look(&wanted(), NOW, &home);
    is_running.set(true);
    assert_eq!(placing.next(&wanted(), &home), None);
    assert!(placing.places().is_empty() && !placing.is_asking());
}

/// The device says first that somebody has switched the lamp, and then that it is on.
#[test]
fn nothing_happens_before_the_state_has_come() {
    let mut home = Home::placed(&button(300));
    home.placing
        .told(id("lamp"), Some(rule(&button(300))), true);
    assert_eq!(home.ask(), None);
    home.on.insert(id("lamp"), true);
    home.placing.measured(&id("lamp"));
    assert_eq!(home.ask(), None);

    home.placing.switched(&id("lamp"), true);
    home.on.insert(id("lamp"), false);
    assert_eq!(home.ask(), None);
    home.placing.measured(&id("lamp"));
    home.resumes();
}
