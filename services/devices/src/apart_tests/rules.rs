//! What devices do by themselves, for Automation on another EvolOS.

use evolos_protocol::RuleWhen;

use super::{alone::Alone, *};
use crate::apart::{FromLeader, ToLeader};

fn blinks() -> OutputRule {
    OutputRule {
        runs: true,
        when: RuleWhen::Repeat { on: 500, off: 500 },
        longest: None,
    }
}

impl Apart {
    fn rule(&mut self, at: usize, id: u32, rule: Option<OutputRule>) {
        let output = self.light(0);
        let known = self.minds[at].rules.get(&output);
        let instead_of = known.and_then(|(rule, _)| rule.clone());
        self.minds[at].open.insert(id);
        let request = ControlRequest::KeepRule {
            id,
            output,
            rule,
            instead_of,
        };
        self.tell(at, request);
        self.settle();
    }

    fn resume(&mut self, at: usize, id: u32) {
        let output = self.light(0);
        self.minds[at].open.insert(id);
        self.tell(at, ControlRequest::Resume { id, output });
        self.settle();
    }

    fn does(&self, at: usize) -> Option<&(Option<OutputRule>, bool)> {
        self.minds[at].rules.get(&self.light(0))
    }
}

#[test]
fn a_device_gets_its_rule_from_another_evolos() {
    let mut apart = Apart::new(2, 1);
    apart.home.things[0].0.board.set_firmware("0.10.1");
    apart.restart(0);
    apart.pass(20);
    apart.run_on(0, 1);
    apart.pass(15);
    assert_eq!(apart.does(1), Some(&(None, false)));
    apart.rule(1, 1, Some(blinks()));
    apart.pass(1);
    assert!(apart.minds[1].open.is_empty());
    assert_eq!(apart.minds[1].ends(), []);
    assert_eq!(apart.does(1), Some(&(Some(blinks()), false)));
    assert_eq!(apart.does(0), None, "it runs nothing here");

    apart.wish(1, 2, 0, true);
    assert_eq!(apart.minds[1].ends(), [(2, Ok(true))]);
    assert_eq!(apart.does(1), Some(&(Some(blinks()), true)));
    apart.resume(1, 3);
    assert_eq!(apart.does(1), Some(&(Some(blinks()), false)));

    // The next one that runs Automation hears it too.
    apart.run_on(0, 0);
    apart.pass(15);
    assert_eq!(apart.does(0), Some(&(Some(blinks()), false)));
    apart.rule(0, 4, None);
    apart.pass(1);
    assert!(apart.minds[0].open.is_empty() && apart.minds[0].ends().is_empty());
    assert_eq!(apart.does(0), Some(&(None, false)));
}

fn is_about_rules(event: &ControlEvent) -> bool {
    matches!(
        event,
        ControlEvent::Rule { .. } | ControlEvent::Ruled { .. }
    )
}

/// It could not read them, and then nothing would be on its way any more.
#[test]
fn an_older_evolos_hears_nothing_of_rules() {
    let mut alone = Alone::leader();
    let about = |said: &[FromLeader]| {
        let about = said.iter().filter(|message| match message {
            FromLeader::Event { event, .. } => is_about_rules(event),
            message => matches!(message, FromLeader::Rules { .. }),
        });
        about.count()
    };
    assert_eq!(about(&alone.begin(1)), 0);
    alone.send(&ToLeader::Rules { stream: 2 });
    // The word itself, and one for each of the two lights.
    assert_eq!(about(&alone.begin(2)), 3);
    assert_eq!(about(&alone.begin(3)), 0);
}

#[test]
fn an_older_evolos_with_the_devices_is_asked_for_no_rule() {
    let mut alone = Alone::member();
    let event = |event| FromLeader::Event {
        stream: 1,
        sent: Duration::ZERO,
        event,
    };
    alone.send(&event(ControlEvent::Active(true)));
    alone.apart.settle();
    let said = |alone: &mut Alone, id| {
        alone.apart.rule(1, id, Some(blinks()));
        let said = alone.go_on();
        let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
        let said = said.filter(|said| matches!(said, ToLeader::KeepRule { .. }));
        said.count()
    };
    assert_eq!(said(&mut alone, 1), 0);
    let ends = alone.apart.minds[1].ends();
    assert_eq!(ends, [(1, Err(ControlProblem::TooOld))]);

    alone.send(&FromLeader::Rules { stream: 7 });
    assert_eq!(said(&mut alone, 2), 0, "this belongs to another visit");
    alone.send(&FromLeader::Rules { stream: 1 });
    assert_eq!(said(&mut alone, 3), 1);
}
