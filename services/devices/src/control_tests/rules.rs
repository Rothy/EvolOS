//! What devices do by themselves, with the code of a real device that carries it out.

use evolos_fake_device::LIGHT_SENSOR;
use evolos_protocol::{OutputRule, RuleWhen};

use super::*;

const BUTTON: &str = "button";
const BUTTON_PIN: u8 = 9;
const NEWEST: &str = "0.10.1";
const SECOND: Duration = Duration::from_secs(1);

fn always(when: RuleWhen) -> OutputRule {
    OutputRule {
        runs: true,
        when,
        longest: None,
    }
}

/// What it heard of rules: the rule, and whether it waits.
fn rules(events: &[ControlEvent]) -> Vec<(Option<OutputRule>, bool)> {
    let rules = events.iter().filter_map(|event| match event {
        ControlEvent::Rule { rule, waits, .. } => Some((rule.clone(), *waits)),
        _ => None,
    });
    rules.collect()
}

fn is_reached(event: &ControlEvent) -> bool {
    matches!(event, ControlEvent::Thing(thing) if thing.is_reached && thing.id.name == LIGHT)
}

impl Home {
    /// Devices with a light, a button and a light sensor.
    fn with_buttons(count: usize, firmware: &'static str) -> Home {
        let functions = [output(LIGHT, PIN), input(BUTTON), bus()];
        let mut home = Home::prepared(count, |_, thing| {
            let device = &mut thing.device;
            device.board.set_firmware(firmware);
            let functions = Functions::from_slice(&functions).unwrap();
            device.over_cable(Request::Describe(functions));
            device.board.plug(LIGHT_SENSOR);
            device.board.force(BUTTON_PIN, true);
            for _ in 0..=10 {
                device.node.work();
            }
        });
        home.seconds(1);
        for number in 0..count {
            let device = home.key(number);
            let functions = functions.to_vec();
            home.chat(DevicesRequest::Accept { device, functions });
            home.say(number, "a lamp", Harm::Harmless);
        }
        home.seconds(1);
        home.connect_control();
        home
    }

    fn with_rules(count: usize) -> Home {
        let mut home = Home::with_buttons(count, NEWEST);
        hear(&mut home.center);
        home
    }

    fn part(&self, number: usize, name: &str) -> ThingId {
        ThingId {
            name: name.into(),
            ..self.light(number)
        }
    }

    /// The button lets the light be on for so many seconds.
    fn pressed(&self, seconds: u32) -> OutputRule {
        always(RuleWhen::Pressed {
            input: self.part(0, BUTTON),
            time: seconds * 1000,
        })
    }

    /// On while it is brighter than 150 lx.
    fn bright(&self) -> OutputRule {
        always(RuleWhen::Measured {
            sensor: self.part(0, "23:light"),
            on: 150_001,
            off: 147_000,
        })
    }

    fn rule(&mut self, id: u32, rule: Option<&OutputRule>, instead_of: Option<&OutputRule>) {
        let request = ControlRequest::KeepRule {
            id,
            output: self.light(0),
            rule: rule.cloned(),
            instead_of: instead_of.cloned(),
        };
        let effects = self.center.control(request, self.now);
        self.follow(effects);
    }

    fn resume(&mut self, id: u32) {
        let output = self.light(0);
        let request = ControlRequest::Resume { id, output };
        let effects = self.center.control(request, self.now);
        self.follow(effects);
    }

    /// The device has this rule now, and Automation knows it.
    fn has_rule(&mut self, rule: &OutputRule) {
        self.rule(1, Some(rule), None);
        assert_eq!(self.hear_answers(), [ControlEvent::Ruled { id: 1 }]);
        self.seconds(1);
        hear(&mut self.center);
    }

    /// Time passes on the device alone, as if EvolOS were off.
    fn run(&mut self, time: Duration) {
        let device = &mut self.things[0].device;
        let step = Duration::from_millis(10);
        for _ in 0..time.as_millis() / step.as_millis() {
            device.board.pass(step);
            device.node.run();
        }
    }

    fn press(&mut self) {
        for high in [false, true] {
            self.things[0].device.board.force(BUTTON_PIN, high);
            self.run(Duration::from_millis(100));
        }
    }

    fn rules_on_device(&mut self) -> usize {
        match self.things[0].device.over_cable(Request::Rules) {
            evolos_device::Reply::Rules(rules) => rules.len(),
            reply => panic!("{reply:?}"),
        }
    }

    /// It was asked nothing that changes one.
    fn refuses(&mut self, rule: &OutputRule, problem: ControlProblem) {
        self.rule(9, Some(rule), None);
        assert_eq!(self.hear_answers(), [failed(9, problem)], "{rule:?}");
        assert_eq!(self.rules_on_device(), 0);
    }
}

#[test]
fn a_button_works_without_evolos_and_a_person_comes_first() {
    let mut home = Home::with_rules(1);
    let rule = home.pressed(3);
    home.has_rule(&rule);
    home.run(SECOND);
    home.press();
    assert!(home.is_on(0), "nobody asked EvolOS");
    home.run(3 * SECOND);
    assert!(!home.is_on(0));

    // A person switches it, and Automation hears at once that the rule waits.
    home.switch(0, true);
    let events = hear(&mut home.center);
    assert_eq!(rules(&events), [(Some(rule.clone()), true)]);
    let [light] = things(&events)[..] else {
        panic!("{events:?}");
    };
    assert_eq!(light.on, Some(true));
    home.switch(0, false);
    home.press();
    assert!(!home.is_on(0), "it waits");

    home.resume(2);
    let events = hear(&mut home.center);
    assert_eq!(rules(&events), [(Some(rule), false)]);
    assert_eq!(events.last(), Some(&ControlEvent::Ruled { id: 2 }));
    home.run(SECOND);
    assert!(!home.is_on(0), "what was before is over");
    home.press();
    assert!(home.is_on(0));
}

#[test]
fn a_new_rule_comes_with_the_state_that_was_read_with_it() {
    let mut home = Home::with_rules(1);
    let rule = home.bright();
    home.rule(1, Some(&rule), None);
    let events = hear(&mut home.center);
    assert_eq!(events[0], ControlEvent::Ruled { id: 1 });
    let at = events
        .iter()
        .position(|event| matches!(event, ControlEvent::Rule { .. }));
    let next = &events[at.expect("the new rule") + 1];
    assert!(is_reached(next), "{next:?}");
    assert_eq!(rules(&events), [(Some(rule.clone()), false)]);
    home.seconds(60);
    assert_eq!(rules(&hear(&mut home.center)), [], "nothing is new");

    // The other way round, and a second time.
    home.rule(2, None, Some(&rule));
    let events = hear(&mut home.center);
    assert_eq!(events[0], ControlEvent::Ruled { id: 2 });
    assert_eq!(rules(&events), [(None, false)]);
    home.rule(3, None, None);
    assert_eq!(home.hear_answers(), [ControlEvent::Ruled { id: 3 }]);
    assert_eq!(home.rules_on_device(), 0);
}

#[test]
fn each_output_says_its_rule_before_it_looks_reached() {
    for firmware in [NEWEST, "0.5.0", "0.4.0"] {
        let mut home = Home::with_buttons(2, firmware);
        let mut events = hear(&mut home.center);
        home.lose_control();
        home.start_again();
        home.connect_control();
        events.clear();
        for _ in 0..20 {
            events.extend(hear(&mut home.center));
            home.seconds(1);
        }
        for number in 0..2 {
            let light = home.light(number);
            let is_it = |event: &ControlEvent| {
                matches!(event, ControlEvent::Rule { output, rule: None, .. } if *output == light)
            };
            let said = events.iter().position(is_it).expect("a word about it");
            let reached = events.iter().position(
                |event| is_reached(event) && matches!(event, ControlEvent::Thing(it) if it.id == light),
            );
            assert_eq!(reached, Some(said + 1), "{firmware}: {events:?}");
        }
    }
}

#[test]
fn a_rule_that_somebody_else_made_stays() {
    let mut home = Home::with_rules(1);
    let (own, other) = (home.pressed(3), home.pressed(5));
    home.has_rule(&own);
    let blinks = evolos_device::Rule {
        output: LIGHT.try_into().unwrap(),
        runs: true,
        when: evolos_device::When::Repeat { on: 500, off: 700 },
        longest: Some(60_000),
    };
    home.things[0].device.over_cable(Request::SetRule(blinks));
    for (id, rule) in [(2, Some(&other)), (3, None)] {
        home.rule(id, rule, Some(&own));
        let events = hear(&mut home.center);
        if id == 2 {
            let [(Some(has), false)] = &rules(&events)[..] else {
                panic!("{events:?}");
            };
            assert_eq!(has.when, RuleWhen::Repeat { on: 500, off: 700 });
            assert_eq!(has.longest, Some(60_000));
        }
        assert_eq!(events.last(), Some(&failed(id, ControlProblem::Changed)));
        assert_eq!(home.rules_on_device(), 1);
    }
}

#[test]
fn only_what_a_device_does_as_evolos_would_gets_there() {
    let mut home = Home::with_rules(2);
    let far = always(RuleWhen::Pressed {
        input: home.part(1, BUTTON),
        time: 3000,
    });
    let to_itself = always(RuleWhen::Pressed {
        input: home.light(0),
        time: 3000,
    });
    let unknown = always(RuleWhen::Measured {
        sensor: home.part(0, "23:smoke"),
        on: 2,
        off: 1,
    });
    let same = always(RuleWhen::Measured {
        sensor: home.part(0, "23:light"),
        on: 1,
        off: 1,
    });
    home.refuses(&far, ControlProblem::Refused);
    home.refuses(&to_itself, ControlProblem::Refused);
    home.refuses(&always(RuleWhen::Other), ControlProblem::Refused);
    home.refuses(&home.pressed(0), ControlProblem::Refused);
    home.refuses(&same, ControlProblem::Refused);
    home.refuses(&unknown, ControlProblem::Unknown);
    let good = home.pressed(3);
    home.resume(8);
    assert_eq!(home.hear_answers(), [failed(8, ControlProblem::Refused)]);

    // Nobody is asked whether it may do harm by itself.
    home.say(0, "a heater", Harm::Possible);
    home.refuses(&good, ControlProblem::NotAllowed);
    assert_eq!(home.questions(), []);
    home.say(0, "a lamp", Harm::Harmless);
    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    home.allow(0, rights);
    home.refuses(&good, ControlProblem::NotAllowed);
    home.allow(0, Rights::ALL);
    home.has_rule(&good);

    // To take one away is always possible.
    home.say(0, "a heater", Harm::Possible);
    home.allow(0, rights);
    home.rule(5, None, Some(&good));
    assert_eq!(home.hear_answers(), [ControlEvent::Ruled { id: 5 }]);
    assert_eq!(home.rules_on_device(), 0);
}

#[test]
fn an_output_that_is_on_when_it_is_safe_gets_no_rule() {
    let mut home = Home::with_rules(1);
    let mut light = output(LIGHT, PIN);
    light.kind = Kind::Output {
        active_low: false,
        safe: true,
    };
    let functions = vec![light, input(BUTTON), bus()];
    let described = Functions::from_slice(&functions).unwrap();
    (home.things[0].device).over_cable(Request::Describe(described));
    home.seconds(15);
    let device = home.key(0);
    home.chat(DevicesRequest::Accept { device, functions });
    home.say(0, "a lamp", Harm::Harmless);
    home.seconds(1);
    hear(&mut home.center);
    let rule = home.pressed(3);
    home.refuses(&rule, ControlProblem::Refused);
}

#[test]
fn older_devices_get_only_what_they_do_right() {
    let mut home = Home::with_buttons(1, "0.10.0");
    hear(&mut home.center);
    home.refuses(&home.pressed(3), ControlProblem::TooOld);
    let rule = home.bright();
    home.has_rule(&rule);
    home.switch(0, true);
    hear(&mut home.center);
    home.resume(2);
    assert_eq!(home.hear_answers(), [ControlEvent::Ruled { id: 2 }]);

    let mut home = Home::with_buttons(1, "0.4.0");
    hear(&mut home.center);
    home.refuses(&home.bright(), ControlProblem::TooOld);
}

#[test]
fn a_device_has_room_for_eight_rules() {
    let mut home = Home::with_rules(1);
    let mut functions = vec![input(BUTTON)];
    for number in 0..9 {
        functions.push(output(&format!("lamp {number}"), 10 + number));
    }
    let described = Functions::from_slice(&functions).unwrap();
    (home.things[0].device).over_cable(Request::Describe(described));
    home.seconds(15);
    let device = home.key(0);
    home.chat(DevicesRequest::Accept { device, functions });
    let rule = home.pressed(3);
    for number in 0..9 {
        let output = home.part(0, &format!("lamp {number}"));
        home.chat(DevicesRequest::Say {
            device,
            function: output.name.clone(),
            said: Said {
                about: "a lamp".into(),
                harm: Harm::Harmless,
            },
        });
        let request = ControlRequest::KeepRule {
            id: number,
            output,
            rule: Some(rule.clone()),
            instead_of: None,
        };
        let effects = home.center.control(request, home.now);
        home.follow(effects);
        let expected = match number {
            8 => failed(8, ControlProblem::Full),
            id => ControlEvent::Ruled { id },
        };
        assert_eq!(home.hear_answers(), [expected]);
    }
}

/// The device did it, and the answer got lost.
#[test]
fn after_a_doubt_the_rule_comes_once_more_and_never_before_the_answer() {
    let mut home = Home::with_rules(1);
    let rule = home.pressed(3);
    home.things[0].device.is_silent = |request| matches!(request, Request::SetRule(_));
    home.rule(1, Some(&rule), None);
    assert_eq!(home.hear_answers(), []);
    home.seconds(30);
    let events = hear(&mut home.center);
    let is_end = |event: &ControlEvent| *event == failed(1, ControlProblem::Unconfirmed);
    let end = events.iter().position(is_end).expect("an end");
    assert_eq!(rules(&events[..end]), []);
    assert_eq!(rules(&events[end..]), [(Some(rule.clone()), false)]);

    // Here, the device already had that rule, and it still comes again.
    home.switch(0, false);
    hear(&mut home.center);
    home.things[0].device.is_silent = |request| matches!(request, Request::Resume(_));
    home.resume(2);
    home.seconds(30);
    let events = hear(&mut home.center);
    let is_end = |event: &ControlEvent| *event == failed(2, ControlProblem::Unconfirmed);
    let end = events.iter().position(is_end).expect("an end");
    assert_eq!(rules(&events[..end]), []);
    assert_eq!(rules(&events[end..]), [(Some(rule), false)]);
}

/// Only the question before it was on its way, so nothing can have changed.
#[test]
fn a_rule_that_never_left_does_not_come_later() {
    let mut home = Home::with_rules(1);
    let rule = home.pressed(3);
    home.things[0].device.is_silent = |request| matches!(request, Request::Rules);
    home.rule(1, Some(&rule), None);
    home.seconds(10);
    assert_eq!(
        home.hear_answers(),
        [failed(1, ControlProblem::Unreachable)]
    );
    home.things[0].device.is_silent = |_| false;
    home.seconds(60);
    assert_eq!(home.rules_on_device(), 0);

    // Automation is gone while the device says what it has.
    home.things[0].delay = Duration::from_millis(200);
    home.rule(2, Some(&rule), None);
    home.seconds(0);
    home.lose_control();
    home.seconds(60);
    assert_eq!(home.rules_on_device(), 0);
}

#[test]
fn a_new_automation_and_a_device_that_starts_again_say_it_anew() {
    let mut home = Home::with_rules(1);
    let rule = home.pressed(3);
    home.has_rule(&rule);
    home.switch(0, true);
    hear(&mut home.center);
    home.lose_control();
    home.connect_control();
    let events = hear(&mut home.center);
    assert_eq!(rules(&events), [(Some(rule.clone()), true)]);

    // After a power failure, nobody has switched it any more.
    home.pull_out(0);
    home.seconds(30);
    assert_eq!(rules(&hear(&mut home.center)), [], "nobody can know");
    home.things[0].device.start();
    home.things[0].is_on = true;
    home.seconds(60);
    assert_eq!(rules(&hear(&mut home.center)), [(Some(rule), false)]);
}

/// A device that was taken over can claim anything.
#[test]
fn rules_without_sense_harm_nobody() {
    let mut home = Home::with_rules(1);
    home.things[0].device.claims = |request| {
        let rule = |output: &str, when| evolos_device::Rule {
            output: output.try_into().unwrap(),
            runs: true,
            when,
            longest: None,
        };
        let nowhere = evolos_device::When::Pressed {
            input: "nowhere".try_into().unwrap(),
            time: 0,
        };
        let odd = evolos_device::When::Measured {
            address: 0xFF,
            what: "a\nb".try_into().unwrap(),
            on: 1,
            off: 1,
        };
        let rules = [
            rule("somewhere", nowhere.clone()),
            rule(LIGHT, odd),
            rule(LIGHT, nowhere),
        ];
        matches!(
            request,
            Request::Rules | Request::SetRule(_) | Request::Status(_)
        )
        .then(|| evolos_device::Reply::Rules(rules.into_iter().collect()))
    };
    home.seconds(30);
    let heard = rules(&hear(&mut home.center));
    assert!(
        heard
            .iter()
            .flat_map(|(rule, _)| rule)
            .all(|rule| rule.when == RuleWhen::Other),
        "{heard:?}"
    );
    let rule = home.pressed(3);
    home.rule(1, Some(&rule), Some(&always(RuleWhen::Other)));
    home.seconds(30);
    let answers = home.hear_answers();
    assert!(
        matches!(answers[..], [ControlEvent::Failed { id: 1, .. }]),
        "{answers:?}"
    );
}
