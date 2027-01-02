use evolos_device::{By, Desired, Rule, Status, Stopped, TIMES, When};

use super::*;

const LIGHT: u8 = 3;
const BUTTON: u8 = 4;

/// A light, a button that is on while it is low, and a bus with a sensor.
fn device() -> (Fake, Node<Fake>) {
    let board = Fake::new();
    let mut node = board.restart();
    let functions = [
        output("light", LIGHT, false, false),
        button("button", BUTTON),
        bus("parts", 5, 6),
    ];
    assert!(matches!(
        describe(&mut node, &functions),
        Reply::Described(_)
    ));
    (board, node)
}

fn rule(when: When, longest: Option<u32>) -> Rule {
    Rule {
        output: name("light"),
        runs: true,
        when,
        longest,
    }
}

fn blink(on: u32, off: u32) -> When {
    When::Repeat { on, off }
}

fn pressed(time: u32) -> When {
    When::Pressed {
        input: name("button"),
        time,
    }
}

/// On from 60 °C, off from 20 °C.
fn hot() -> When {
    When::Measured {
        address: 0x5F,
        what: "temperature".try_into().unwrap(),
        on: 60_000,
        off: 20_000,
    }
}

fn set(node: &mut Node<Fake>, rule: Rule) {
    let reply = ask(node, Request::SetRule(rule.clone()));
    let Reply::Rules(rules) = reply else {
        panic!("{reply:?}");
    };
    assert!(rules.contains(&rule));
}

fn is_on(board: &Fake) -> bool {
    board.pin(LIGHT) == Some(Pin::Output(true))
}

/// Lets the device run and returns when the light changed.
fn changes(board: &Fake, node: &mut Node<Fake>, milliseconds: u64) -> Vec<(u64, bool)> {
    let start = board.0.borrow().milliseconds;
    let mut was = is_on(board);
    let mut changes = Vec::new();
    for _ in 0..milliseconds / 10 {
        node.run();
        let on = is_on(board);
        if on != was {
            changes.push((board.0.borrow().milliseconds - start, on));
            was = on;
        }
        board.0.borrow_mut().milliseconds += 10;
    }
    changes
}

fn press(board: &Fake, down: bool) {
    board.0.borrow_mut().forced.insert(BUTTON, !down);
}

fn status(node: &mut Node<Fake>) -> (bool, By, bool, Option<Stopped>) {
    let reply = ask(node, Request::Status(name("light")));
    let Reply::Status(Status {
        desired: Some(Desired { on, by }),
        reported,
        stopped,
    }) = reply
    else {
        panic!("{reply:?}");
    };
    (on, by, reported, stopped)
}

#[test]
fn a_light_blinks_also_after_a_restart_and_can_be_changed() {
    let (board, mut node) = device();
    set(&mut node, rule(blink(1000, 1000), None));
    let expected = [(0, true), (1000, false), (2000, true), (3000, false)];
    assert_eq!(changes(&board, &mut node, 4000), expected);
    let mut node = board.restart();
    assert_eq!(changes(&board, &mut node, 4000), expected);
    set(&mut node, rule(blink(200, 4800), None));
    assert_eq!(
        changes(&board, &mut node, 5200),
        [(0, true), (200, false), (5000, true)]
    );
    let removed = ask(&mut node, Request::RemoveRule(name("Light")));
    assert_eq!(removed, Reply::Rules(Rules::new()));
    assert!(!is_on(&board));
    assert_eq!(changes(&board, &mut node, 6000), []);
    assert_eq!(changes(&board, &mut board.restart(), 6000), []);
}

#[test]
fn a_button_switches_for_a_time_that_begins_anew_with_each_press() {
    let (board, mut node) = device();
    set(&mut node, rule(pressed(3000), None));
    assert_eq!(changes(&board, &mut node, 1000), []);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 1000), [(0, true)]);
    press(&board, false);
    assert_eq!(changes(&board, &mut node, 1000), []);
    press(&board, true);
    // Two seconds are over, and now all three count again. Holding it does not
    // make them longer.
    assert_eq!(changes(&board, &mut node, 9000), [(3000, false)]);
    // The contacts bounce when it is let go.
    press(&board, false);
    assert_eq!(changes(&board, &mut node, 20), []);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 20), []);
    press(&board, false);
    assert_eq!(changes(&board, &mut node, 100), []);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 100), [(0, true)]);
    // It is still held after a restart.
    assert_eq!(changes(&board, &mut board.restart(), 5000), []);
}

#[test]
fn contacts_that_bounce_do_not_make_the_time_longer() {
    let (board, mut node) = device();
    set(&mut node, rule(pressed(3000), None));
    changes(&board, &mut node, 100);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 2000), [(0, true)]);
    press(&board, false);
    assert_eq!(changes(&board, &mut node, 20), []);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 5000), [(980, false)]);
}

#[test]
fn pressing_again_and_again_does_not_get_past_the_longest_time() {
    let (board, mut node) = device();
    set(&mut node, rule(pressed(3000), Some(5000)));
    changes(&board, &mut node, 100);
    let mut all = Vec::new();
    for round in 0..8 {
        press(&board, true);
        let new = changes(&board, &mut node, 500);
        press(&board, false);
        let later = changes(&board, &mut node, 500);
        all.extend(new.into_iter().map(|(at, on)| (round * 1000 + at, on)));
        all.extend(
            later
                .into_iter()
                .map(|(at, on)| (round * 1000 + 500 + at, on)),
        );
    }
    assert_eq!(all, [(0, true), (5000, false)]);
    // Only after a rest does it work again.
    assert_eq!(changes(&board, &mut node, 3000), []);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 1000), [(0, true)]);
}

#[test]
fn a_light_that_a_person_turned_off_stays_off_when_its_rule_goes_on() {
    let (board, mut node) = device();
    set(&mut node, rule(pressed(3000), None));
    changes(&board, &mut node, 100);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 1000), [(0, true)]);
    switch(&mut node, "light", false);
    let resume = Request::Resume(name("light"));
    assert!(matches!(ask(&mut node, resume.clone()), Reply::Status(_)));
    assert_eq!(status(&mut node), (false, By::Rule, false, None));
    assert_eq!(changes(&board, &mut node, 5000), []);
    // Also what was pressed while the person decided does not count.
    switch(&mut node, "light", false);
    press(&board, false);
    changes(&board, &mut node, 100);
    press(&board, true);
    changes(&board, &mut node, 100);
    ask(&mut node, resume.clone());
    assert_eq!(changes(&board, &mut node, 1000), []);
    press(&board, false);
    changes(&board, &mut node, 100);
    press(&board, true);
    assert_eq!(changes(&board, &mut node, 1000), [(0, true)]);
    // Nobody switched it, so there is nothing to give back.
    ask(&mut node, resume);
    assert_eq!(changes(&board, &mut node, 5000), [(2000, false)]);
}

#[test]
fn a_value_switches_at_two_limits_and_its_loss_is_safe() {
    let (board, mut node) = device();
    set(&mut node, rule(hot(), None));
    let mut at = |warm| {
        board.0.borrow_mut().warm = warm;
        node.work();
        node.work();
        node.run();
        status(&mut node)
    };
    let rule = |on| (on, By::Rule, on, None);
    let missing = (false, By::Rule, false, Some(Stopped::NoValue));
    assert_eq!(at(Some(2)), rule(false));
    assert_eq!(at(Some(3)), rule(true));
    assert_eq!(at(Some(2)), rule(true));
    assert_eq!(at(None), missing);
    // The next search comes later.
    for _ in 0..10 {
        at(Some(2));
    }
    assert_eq!(at(Some(2)), rule(false));
    assert_eq!(at(Some(3)), rule(true));
    assert_eq!(at(Some(1)), rule(false));
}

#[test]
fn a_value_can_also_switch_on_when_it_is_low() {
    let (board, mut node) = device();
    let cold = When::Measured {
        address: 0x5F,
        what: "temperature".try_into().unwrap(),
        on: 20_000,
        off: 60_000,
    };
    set(&mut node, rule(cold, None));
    for (warm, on) in [(2, false), (1, true), (2, true), (3, false), (2, false)] {
        board.0.borrow_mut().warm = Some(warm);
        node.work();
        node.work();
        node.run();
        assert_eq!(is_on(&board), on, "{warm}");
    }
}

#[test]
fn the_longest_time_holds_for_everybody() {
    let (board, mut node) = device();
    let mut limited = rule(blink(5000, 1000), Some(2000));
    set(&mut node, limited.clone());
    assert_eq!(
        changes(&board, &mut node, 8500),
        [(0, true), (2000, false), (6000, true), (8000, false)]
    );
    // Also for a person, and also while the rule does not run.
    limited.runs = false;
    set(&mut node, limited);
    assert_eq!(changes(&board, &mut node, 7000), []);
    assert_eq!(switch(&mut node, "light", true), Reply::State { on: true });
    assert_eq!(changes(&board, &mut node, 1000), []);
    switch(&mut node, "light", true);
    assert_eq!(changes(&board, &mut node, 2000), [(1000, false)]);
    let stopped = (true, By::Request, false, Some(Stopped::Longest));
    assert_eq!(status(&mut node), stopped);
    let still = Reply::State { on: false };
    assert_eq!(switch(&mut node, "light", true), still);
    switch(&mut node, "light", false);
    assert_eq!(switch(&mut node, "light", true), Reply::State { on: true });
}

#[test]
fn a_person_comes_before_the_rule_until_it_goes_on() {
    let (board, mut node) = device();
    assert_eq!(status(&mut node), (false, By::Start, false, None));
    let resume = Request::Resume(name("light"));
    let none = Reply::Refused(Refusal::NoRule);
    assert_eq!(ask(&mut node, resume.clone()), none);
    set(&mut node, rule(blink(1000, 1000), None));
    node.run();
    assert_eq!(status(&mut node), (true, By::Rule, true, None));
    switch(&mut node, "light", false);
    assert_eq!(changes(&board, &mut node, 4000), []);
    assert_eq!(status(&mut node), (false, By::Request, false, None));
    assert!(matches!(ask(&mut node, resume), Reply::Status(_)));
    assert_eq!(status(&mut node), (true, By::Rule, true, None));
}

#[test]
fn what_is_desired_and_what_is_reported_can_differ() {
    let (board, mut node) = device();
    board.0.borrow_mut().forced.insert(LIGHT, false);
    switch(&mut node, "light", true);
    assert_eq!(status(&mut node), (true, By::Request, false, None));
    let input = Reply::Status(Status {
        desired: None,
        reported: false,
        stopped: None,
    });
    let button = Request::Status(name("button"));
    assert_eq!(ask(&mut node, button), input);
}

#[test]
fn a_rule_never_switches_something_new_with_an_old_name() {
    let (board, mut node) = device();
    set(&mut node, rule(pressed(1000), None));
    let kept = |node: &mut Node<Fake>| match ask(node, Request::Rules) {
        Reply::Rules(rules) => rules.len(),
        other => panic!("{other:?}"),
    };
    let button = button("button", BUTTON);
    let light = output("light", LIGHT, false, false);
    describe(&mut node, &[button.clone(), light.clone()]);
    assert_eq!(kept(&mut node), 1);
    describe(&mut node, &[light, output("button", BUTTON, true, false)]);
    assert_eq!(kept(&mut node), 0);
    set(&mut node, rule(blink(100, 100), None));
    describe(&mut node, &[button, output("light", 7, false, false)]);
    assert_eq!(kept(&mut node), 0);
    assert_eq!(kept(&mut board.restart()), 0);
}

#[test]
fn wrong_rules_change_nothing() {
    let (_, mut node) = device();
    set(&mut node, rule(blink(100, 100), None));
    let before = ask(&mut node, Request::Rules);
    let named = |text| Rule {
        output: name(text),
        ..rule(blink(100, 100), None)
    };
    let from = |text| When::Pressed {
        input: name(text),
        time: 100,
    };
    let same = When::Measured {
        address: 0x5F,
        what: "temperature".try_into().unwrap(),
        on: 5,
        off: 5,
    };
    for (rule, refusal) in [
        (named("lamp"), Refusal::UnknownName),
        (named("button"), Refusal::NotAnOutput),
        (named("parts"), Refusal::Bus),
        (rule(from("switch"), None), Refusal::UnknownName),
        (rule(from("light"), None), Refusal::NotAnInput),
        (rule(from("parts"), None), Refusal::NotAnInput),
        (rule(blink(0, 0), None), Refusal::Time),
        (rule(blink(100, 99), None), Refusal::Time),
        (rule(pressed(TIMES.end() + 1), None), Refusal::Time),
        (rule(hot(), Some(u32::MAX)), Refusal::Time),
        (rule(same, None), Refusal::SameValues),
    ] {
        let reply = ask(&mut node, Request::SetRule(rule));
        assert_eq!(reply, Reply::Refused(refusal));
    }
    assert_eq!(ask(&mut node, Request::Rules), before);
}

#[test]
fn a_device_keeps_only_so_many_rules() {
    let mut node = Fake::new().restart();
    let outputs: Vec<_> = (0..9)
        .map(|pin| output(&format!("light {pin}"), pin, false, false))
        .collect();
    describe(&mut node, &outputs);
    for (count, output) in outputs.iter().enumerate() {
        let rule = Rule {
            output: output.name.clone(),
            ..rule(blink(100, 100), None)
        };
        let reply = ask(&mut node, Request::SetRule(rule));
        let full = reply == Reply::Refused(Refusal::TooManyRules);
        assert_eq!(full, count == 8, "{reply:?}");
    }
}

#[test]
fn forgetting_and_damage_leave_no_rule() {
    let (_, mut node) = device();
    set(&mut node, rule(blink(100, 100), None));
    ask(&mut node, Request::Forget);
    let none = Reply::Rules(Rules::new());
    assert_eq!(ask(&mut node, Request::Rules), none);

    let (board, mut node) = device();
    set(&mut node, rule(blink(100, 100), None));
    for slot in [12, 13] {
        board.0.borrow_mut().slots[slot][20] ^= 1;
    }
    assert_eq!(changes(&board, &mut board.restart(), 1000), []);
}
