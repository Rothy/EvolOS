use evolos_device::{By, Desired, Event, Permit, Rule, Status, Stopped, Target, When};

use super::*;

const LIGHT: u8 = 3;
const BUTTON: u8 = 4;

fn key(node: &Node<Fake>) -> PublicKey {
    PublicKey(*node.identity().unwrap().public())
}

fn random(bytes: &mut [u8]) -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static NEXT: AtomicU8 = AtomicU8::new(1);
    bytes.fill(NEXT.fetch_add(1, Ordering::Relaxed));
    true
}

/// A switch with a button, and a lamp somewhere else that it may use.
struct Two {
    switch: Fake,
    lamp: Fake,
    button: Node<Fake>,
    light: Node<Fake>,
    lamp_is_on_line: bool,
}

impl Two {
    fn new() -> Self {
        let (switch, lamp) = (Fake::new(), Fake::new());
        let (mut button_node, mut light) = (switch.restart(), lamp.restart());
        button_node.make_identity(random);
        light.make_identity(random);
        describe(&mut button_node, &[button("button", BUTTON)]);
        describe(&mut light, &[output("light", LIGHT, false, false)]);
        let permit = Permit {
            key: key(&button_node),
            function: name("light"),
        };
        ask(&mut light, Request::Permit(permit));
        let target = Target {
            name: name("lamp"),
            key: key(&light),
            ipv6: Some("fe80::1".parse().unwrap()),
            ipv4: Some("192.168.1.40".parse().unwrap()),
            function: name("light"),
            safe: false,
        };
        let reply = ask(&mut button_node, Request::SetTarget(target));
        assert!(matches!(reply, Reply::Targets(_)), "{reply:?}");
        Self {
            switch,
            lamp,
            button: button_node,
            light,
            lamp_is_on_line: true,
        }
    }

    fn rule(&mut self, when: When) {
        let rule = Rule {
            output: name("lamp"),
            runs: true,
            when,
            longest: None,
        };
        let reply = ask(&mut self.button, Request::SetRule(rule));
        assert!(matches!(reply, Reply::Rules(_)), "{reply:?}");
    }

    /// Both devices run. Returns how often one called the other.
    fn pass(&mut self, milliseconds: u64) -> usize {
        let mut calls = 0;
        for _ in 0..milliseconds / 10 {
            self.button.run();
            self.light.run();
            if let Some(order) = self.button.order() {
                calls += 1;
                assert_eq!(order.key, key(&self.light));
                assert!(order.places[0].is_ipv6());
                let me = key(&self.button);
                let reply = (self.lamp_is_on_line && self.light.knows(&me))
                    .then(|| ask_as(&mut self.light, Asker::Owner(me), order.request.clone()));
                self.button.answered(&order, reply.as_ref());
            }
            for board in [&self.switch, &self.lamp] {
                board.0.borrow_mut().milliseconds += 10;
            }
        }
        calls
    }

    fn press(&mut self, down: bool) {
        let mut world = self.switch.0.borrow_mut();
        world.forced.insert(BUTTON, !down);
    }

    fn is_on(&self) -> bool {
        self.lamp.pin(LIGHT) == Some(Pin::Output(true))
    }

    fn status(&mut self) -> (bool, bool, Option<Stopped>) {
        let reply = ask(&mut self.button, Request::Status(name("lamp")));
        let Reply::Status(Status {
            desired: Some(Desired { on, .. }),
            reported,
            stopped,
        }) = reply
        else {
            panic!("{reply:?}");
        };
        (on, reported, stopped)
    }
}

fn pressed(time: u32) -> When {
    When::Pressed {
        input: name("button"),
        time,
    }
}

fn events(node: &mut Node<Fake>, after: u32) -> Vec<Event> {
    match ask(node, Request::Events(after)) {
        Reply::Events(events) => events.iter().cloned().collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_button_switches_a_lamp_of_another_device() {
    let mut two = Two::new();
    assert_eq!(two.pass(5000), 0, "nothing to say yet");
    two.rule(pressed(3000));
    two.pass(1000);
    two.press(true);
    two.pass(50);
    assert!(two.is_on());
    assert_eq!(two.status(), (true, true, None));
    let reply = ask(&mut two.light, Request::Status(name("light")));
    let by = Desired {
        on: true,
        by: By::Neighbor,
    };
    assert!(matches!(reply, Reply::Status(status) if status.desired == Some(by)));
    two.pass(3000);
    assert!(!two.is_on());
    assert_eq!(two.status(), (false, false, None));
    assert!(two.pass(120_000) <= 3, "it does not talk all the time");
}

#[test]
fn a_permit_is_for_one_function_and_one_device() {
    let mut two = Two::new();
    describe(
        &mut two.light,
        &[
            output("light", LIGHT, false, false),
            output("heater", 5, false, false),
        ],
    );
    let me = Asker::Owner(key(&two.button));
    let switch = |text| Request::Switch {
        name: name(text),
        on: true,
    };
    let on = Reply::State { on: true };
    assert_eq!(ask_as(&mut two.light, me, switch("Light")), on);
    for (request, right) in [
        (switch("heater"), Right::Control),
        (Request::Status(name("heater")), Right::Observe),
        (Request::Rules, Right::Observe),
        (Request::About, Right::Observe),
        (Request::Functions, Right::Observe),
        (Request::Resume(name("light")), Right::Control),
        (Request::Permits, Right::Develop),
    ] {
        let refused = Reply::Refused(Refusal::NotAllowed(right));
        assert_eq!(ask_as(&mut two.light, me, request), refused);
    }
    let stranger = PublicKey([9; 32]);
    assert!(!two.light.knows(&stranger));
    let reply = ask_as(&mut two.light, Asker::Owner(stranger), switch("light"));
    assert!(matches!(reply, Reply::Refused(_)));

    // Something else gets the name.
    describe(&mut two.light, &[output("light", 6, false, false)]);
    assert!(!two.light.knows(&key(&two.button)));
}

#[test]
fn only_the_newest_wish_arrives_late() {
    let mut two = Two::new();
    two.rule(pressed(3000));
    two.pass(1000);
    two.lamp_is_on_line = false;
    two.press(true);
    two.pass(2000);
    assert_eq!(two.status(), (true, false, Some(Stopped::NoAnswer)));
    // It is over before the lamp is back.
    let calls = two.pass(60_000);
    assert!((10..20).contains(&calls), "{calls}");
    two.lamp_is_on_line = true;
    let before = events(&mut two.light, 0).len();
    two.pass(6000);
    assert_eq!(two.status(), (false, false, None));
    let new = events(&mut two.light, 0);
    assert!(new[before..].iter().all(|event| !event.desired));
}

#[test]
fn a_lamp_that_starts_again_gets_the_wish_again() {
    let mut two = Two::new();
    let long = 86_000_000;
    two.rule(When::Repeat {
        on: long,
        off: long,
    });
    two.pass(1000);
    assert!(two.is_on());
    two.light = two.lamp.restart();
    assert!(!two.is_on());
    two.pass(61_000);
    assert!(two.is_on());
    // But what a person did there stays.
    switch(&mut two.light, "light", false);
    two.pass(130_000);
    assert!(!two.is_on());
    assert_eq!(two.status(), (true, false, None));
}

#[test]
fn a_lamp_keeps_its_state_if_the_switch_fails() {
    let mut two = Two::new();
    two.rule(pressed(5000));
    two.pass(1000);
    two.press(true);
    two.pass(100);
    assert!(two.is_on());
    for _ in 0..1000 {
        two.light.run();
        two.lamp.0.borrow_mut().milliseconds += 1000;
    }
    assert!(two.is_on());
    // When it starts again, its rule wants nothing any more.
    two.button = two.switch.restart();
    two.pass(1000);
    assert!(!two.is_on());
}

#[test]
fn a_removed_permit_is_noticed_and_a_removed_target_leaves_no_rule() {
    let mut two = Two::new();
    two.rule(When::Repeat { on: 500, off: 500 });
    two.pass(1000);
    let permit = Permit {
        key: key(&two.button),
        function: name("light"),
    };
    let heater = Permit {
        function: name("heater"),
        ..permit.clone()
    };
    let two_lights = [
        output("light", LIGHT, false, false),
        output("heater", 5, false, false),
    ];
    describe(&mut two.light, &two_lights);
    ask(&mut two.light, Request::Permit(heater));
    ask(&mut two.light, Request::Forbid(permit));
    two.pass(1000);
    assert_eq!(two.status().2, Some(Stopped::Refused));
    let reply = ask(&mut two.button, Request::RemoveTarget(name("Lamp")));
    assert_eq!(reply, Reply::Targets(Default::default()));
    let rules = ask(&mut two.button, Request::Rules);
    assert_eq!(rules, Reply::Rules(Default::default()));
    assert_eq!(two.pass(1000), 0);
    let mut again = two.switch.restart();
    let targets = ask(&mut again, Request::Targets);
    assert_eq!(targets, Reply::Targets(Default::default()));
}

#[test]
fn a_target_is_used_only_by_rules() {
    let mut two = Two::new();
    let not_here = Reply::Refused(Refusal::NotHere);
    assert_eq!(switch(&mut two.button, "lamp", true), not_here);
    let resume = Request::Resume(name("lamp"));
    assert_eq!(ask(&mut two.button, resume), not_here);
    // It cannot pass on what belongs to somebody else.
    let permit = Permit {
        key: key(&two.light),
        function: name("lamp"),
    };
    assert_eq!(ask(&mut two.button, Request::Permit(permit)), not_here);

    let reply = describe(&mut two.button, &[output("Lamp", 7, false, false)]);
    let refusal = Refusal::Description {
        index: 0,
        problem: Problem::NameTwice,
    };
    assert_eq!(reply, Reply::Refused(refusal));
}

#[test]
fn wrong_targets_are_refused() {
    let mut two = Two::new();
    let Reply::Targets(known) = ask(&mut two.button, Request::Targets) else {
        panic!("no targets");
    };
    let good = known[0].clone();
    let me = key(&two.button);
    for (target, refusal) in [
        (
            Target {
                name: name("button"),
                ..good.clone()
            },
            Refusal::Name,
        ),
        (
            Target {
                name: name(" x"),
                ..good.clone()
            },
            Refusal::Name,
        ),
        (
            Target {
                function: name(""),
                ..good.clone()
            },
            Refusal::Name,
        ),
        (
            Target {
                key: me,
                ..good.clone()
            },
            Refusal::Key,
        ),
        (
            Target {
                key: PublicKey([0; 32]),
                ..good.clone()
            },
            Refusal::Key,
        ),
    ] {
        let reply = ask(&mut two.button, Request::SetTarget(target));
        assert_eq!(reply, Reply::Refused(refusal));
    }
    for (number, fits) in [(2, true), (3, true), (4, false)] {
        let target = Target {
            name: name(&format!("lamp {number}")),
            ..good.clone()
        };
        let reply = ask(&mut two.button, Request::SetTarget(target));
        let full = Reply::Refused(Refusal::TooManyTargets);
        assert_eq!(reply != full, fits);
    }
}

#[test]
fn everything_that_can_be_known_fits_into_the_memory() {
    let long = "x".repeat(23);
    let mut node = Fake::new().restart();
    let outputs: Vec<_> = (0..4)
        .map(|pin| output(&format!("{long}{pin}"), pin, false, false))
        .collect();
    describe(&mut node, &outputs);
    for (number, output) in outputs.iter().enumerate() {
        let permit = Permit {
            key: owner("other", Rights::ALL).key,
            function: output.name.clone(),
        };
        let reply = ask(&mut node, Request::Permit(permit));
        assert!(matches!(reply, Reply::Permits(_)), "{number} {reply:?}");
    }
    for number in 4..7 {
        let target = Target {
            name: name(&format!("{long}{number}")),
            key: owner("other", Rights::ALL).key,
            ipv6: Some("fe80::1".parse().unwrap()),
            ipv4: Some("192.168.1.40".parse().unwrap()),
            function: name(&format!("{long}{number}")),
            safe: true,
        };
        let reply = ask(&mut node, Request::SetTarget(target));
        assert!(matches!(reply, Reply::Targets(_)), "{number} {reply:?}");
    }
}

#[test]
fn events_wait_for_whoever_was_away() {
    let board = Fake::new();
    let mut node = board.restart();
    describe(&mut node, &[output("light", LIGHT, false, false)]);
    for on in [true, false, true] {
        board.0.borrow_mut().milliseconds += 1000;
        switch(&mut node, "light", on);
    }
    let all = events(&mut node, 0);
    let seen: Vec<_> = all
        .iter()
        .map(|event| (event.number, event.time, event.desired, event.reported))
        .collect();
    assert_eq!(
        seen,
        [
            (1, 1, true, Some(true)),
            (2, 2, false, Some(false)),
            (3, 3, true, Some(true))
        ]
    );
    assert_eq!(events(&mut node, 2), all[2..]);
    assert_eq!(events(&mut node, 3), []);
    // The numbers began again.
    assert_eq!(events(&mut node, 99), all);
    for _ in 0..20 {
        switch(&mut node, "light", false);
        switch(&mut node, "light", true);
    }
    let last = events(&mut node, 0);
    assert_eq!((last.len(), last[11].number), (12, 43));
}
