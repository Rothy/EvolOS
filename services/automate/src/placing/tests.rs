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
        let next = placing.next(&wanted);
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
        home.placing.told(output, None);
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
    home.placing.told(id("lamp"), None);
    home.is_running = true;
    assert_eq!(home.ask(), None, "the lamp is still on");
    home.is_running = false;
    let (number, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (Some(rule(&plan)), None));
    assert!(!home.runs_here(1), "the device may have it already");
    assert!(home.placing.take_news(), "that is worth saving");
    assert!(!home.placing.is_on_device(1, &plan));
    assert_eq!(home.ask(), None, "one after the other");
    home.answer(number, Ok(()));
    assert!(home.placing.is_on_device(1, &plan));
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
    assert!(home.placing.is_on_device(1, &button(60)));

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
    home.placing.told(id("lamp"), Some(theirs.clone()));
    assert_eq!(home.ask(), None);
    assert!(home.runs_here(1));

    // Somebody changes ours over the cable.
    let mut home = Home::placed(&button(300));
    home.placing.told(id("lamp"), Some(theirs));
    assert_eq!(home.ask(), None);
    assert!(home.runs_here(1) && home.placing.places().is_empty());
}

#[test]
fn a_device_that_lost_its_rule_gets_it_again() {
    let mut home = Home::placed(&button(300));
    home.placing.told(id("lamp"), None);
    assert!(home.runs_here(1));
    let (_, asked, instead_of) = home.keeps();
    assert_eq!((asked, instead_of), (Some(rule(&button(300))), None));
}

#[test]
fn after_a_restart_nothing_happens_twice() {
    let places = Home::placed(&button(300)).placing.places().clone();
    let mut home = Home::with(&button(300));
    home.placing.remember(places);
    assert!(!home.runs_here(1), "the device does it, reached or not");
    assert_eq!(home.ask(), None);
    home.placing.told(id("lamp"), Some(rule(&button(300))));
    assert!(home.placing.is_on_device(1, &button(300)));

    // Nobody saved that the device has it.
    let mut home = Home::with(&button(300));
    home.placing.told(id("lamp"), Some(rule(&button(300))));
    assert_eq!(home.ask(), None);
    assert!(!home.runs_here(1));
    // A person removed it while the device was away.
    home.placing.disconnected();
    home.plans.clear();
    assert_eq!(home.ask(), None);
    home.placing.told(id("lamp"), Some(rule(&button(300))));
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
        home.placing.told(id("lamp"), None);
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
    home.placing.told(id("lamp"), None);
    let (number, ..) = home.keeps();
    home.answer(number, Err(ControlProblem::Refused));
    home.plans.insert(1, button(60));
    assert_eq!(home.keeps().1, Some(rule(&button(60))));
}

#[test]
fn a_button_works_again_once_the_lamp_is_off() {
    let mut home = Home::placed(&button(300));
    home.on.insert(id("lamp"), true);
    home.placing.switched(&id("lamp"));
    assert_eq!(home.ask(), None, "a person wants light");
    home.on.insert(id("lamp"), false);
    home.is_switching = true;
    assert_eq!(home.ask(), None);
    home.is_switching = false;
    let number = home.resumes();
    home.answer(number, Ok(()));
    assert_eq!(home.ask(), None);
}

/// Otherwise a fan that somebody switched off in the heat would go on again at once.
#[test]
fn a_fan_waits_until_the_value_agrees_with_the_person() {
    let mut home = Home::placed(&fan());
    (home.value, _) = (Some(26_000), home.on.insert(id("fan"), false));
    home.placing.switched(&id("fan"));
    assert_eq!(home.ask(), None);
    home.value = Some(23_800);
    assert_eq!(home.ask(), None, "between both limits, it stays as it was");
    home.value = None;
    assert_eq!(home.ask(), None);
    home.value = Some(23_000);
    home.resumes();

    let mut home = Home::placed(&fan());
    (home.value, _) = (Some(20_000), home.on.insert(id("fan"), true));
    home.placing.switched(&id("fan"));
    assert_eq!(home.ask(), None, "a person wants it on");
    home.value = Some(25_000);
    home.resumes();
}
