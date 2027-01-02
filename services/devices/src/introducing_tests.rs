//! Two devices with the code of real ones get to know each other, and forget
//! each other again, whatever breaks on the way.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use evolos_device::{
    Access, Addresses, Function, Functions, Kind, Owner, Password, Permit, Permits, PublicKey,
    Pull, Refusal, Reply, Request, Right, Rights, Rule, Target, Targets, When,
    frame::{self, MAX_PACKED},
};
use evolos_fake_device::{Place, random};
use evolos_protocol::{
    Changing, DeviceListRequest, DeviceProblem, DevicesEvent, DevicesRequest, Introduction,
    IntroductionInfo, IntroductionState, Update, Updates,
};
use evolos_secure::{Call, EXTRA, SECOND};

use crate::{
    Input, Output,
    managers_tests::Home,
    saved::{SavedIntroduction, SavedList, SavedState},
    tests::{address, output},
};

const PIN: u8 = 8;
const NO_RIGHTS: Rights = Rights {
    observe: false,
    control: false,
    develop: false,
};
/// The device with the button, and the one with the lamp.
const ASKS: usize = 0;
const ACTS: usize = 1;
const BEGINNING: IntroductionState = IntroductionState::Beginning;
const KNOWN: IntroductionState = IntroductionState::Known;
const LOST: IntroductionState = IntroductionState::Lost;

fn ending(asks: bool, acts: bool) -> IntroductionState {
    IntroductionState::Ending { asks, acts }
}

fn button(name: &str) -> Function {
    Function {
        name: name.try_into().unwrap(),
        pin: 9,
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    }
}

fn place(thing: usize) -> SocketAddr {
    address(&format!("192.168.1.{}:48630", 40 + thing))
}

/// Of which requests the answers get lost.
type Silence = fn(&Request) -> bool;

type Answer = Result<(), (Option<PublicKey>, DeviceProblem)>;

impl Home {
    fn thing_key(&self, thing: usize) -> PublicKey {
        self.things[thing].0.key()
    }

    fn what(&self, asks: usize, name: &str, acts: usize) -> Introduction {
        Introduction {
            asks: self.thing_key(asks),
            name: name.into(),
            acts: self.thing_key(acts),
            function: "light".into(),
        }
    }

    fn begin(&mut self, what: &Introduction) {
        self.pcs[0].events.clear();
        let introduction = what.clone();
        self.ask(
            0,
            DevicesRequest::Introduce {
                id: 3,
                introduction,
            },
        );
    }

    /// `None` as long as a person has to wait.
    fn answer(&self) -> Option<Answer> {
        self.pcs[0].events.iter().find_map(|event| match event {
            DevicesEvent::Done { id: 3 } => Some(Ok(())),
            DevicesEvent::NotIntroduced {
                id: 3,
                device,
                problem,
            } => Some(Err((*device, problem.clone()))),
            _ => None,
        })
    }

    fn introduce(&mut self, what: &Introduction) -> Answer {
        self.begin(what);
        for _ in 0..60 {
            if let Some(answer) = self.answer() {
                return answer;
            }
            self.pass(1);
        }
        panic!("no answer");
    }

    fn end(&mut self, what: &Introduction) -> bool {
        self.pcs[0].events.clear();
        let introduction = what.clone();
        self.ask(
            0,
            DevicesRequest::EndIntroduction {
                id: 4,
                introduction,
            },
        );
        self.pcs[0].events.contains(&DevicesEvent::Done { id: 4 })
    }

    /// The states that the chat was told since the last wish.
    fn told(&self) -> Vec<IntroductionState> {
        let events = self.pcs[0].events.iter();
        let states = events.filter_map(|event| match event {
            DevicesEvent::Introduced(info) => Some(info.state),
            _ => None,
        });
        states.collect()
    }

    fn all_states(&self, at: usize) -> Vec<(Introduction, IntroductionState)> {
        let all = self.pcs[at].center.devices.introducing.show();
        let all = all.map(|event| match event {
            DevicesEvent::Introduced(info) => (info.introduction, info.state),
            other => panic!("{other:?}"),
        });
        all.collect()
    }

    fn states(&self, at: usize) -> Vec<IntroductionState> {
        let all = self.all_states(at).into_iter();
        all.map(|(_, state)| state).collect()
    }

    fn permits(&mut self, thing: usize) -> Vec<Permit> {
        match self.things[thing].0.over_cable(Request::Permits) {
            Reply::Permits(all) => all.into_iter().collect(),
            other => panic!("{other:?}"),
        }
    }

    fn targets(&mut self, thing: usize) -> Vec<Target> {
        match self.things[thing].0.over_cable(Request::Targets) {
            Reply::Targets(all) => all.into_iter().collect(),
            other => panic!("{other:?}"),
        }
    }

    /// How many permits and targets the two devices have.
    fn there(&mut self) -> (usize, usize) {
        (self.targets(ASKS).len(), self.permits(ACTS).len())
    }

    /// Somebody made this target with the cable.
    fn target_by_cable(&mut self, thing: usize, name: &str, key: PublicKey) {
        self.things[thing].0.over_cable(Request::SetTarget(Target {
            name: name.try_into().unwrap(),
            key,
            ipv6: None,
            ipv4: Some([192, 168, 1, 99].into()),
            function: "light".try_into().unwrap(),
            safe: false,
        }));
    }

    /// One device calls the other one, as the firmware does it. `None` if it
    /// does not get in.
    fn call(&mut self, from: usize, to: usize, request: Request) -> Option<Reply> {
        let there = self.thing_key(to);
        let me = self.things[from].0.node.identity()?;
        let (call, first) = Call::new(me, &there.0, random).ok()?;
        let (device, mut place) = (&mut self.things[to].0, Place::default());
        let second = device.arrived(&mut place, &first)?;
        let second: [u8; SECOND] = second.try_into().ok()?;
        let mut connection = call.answered(&second).ok()?;
        let (mut plain, mut sent) = ([0; MAX_PACKED], [0; MAX_PACKED + EXTRA]);
        let plain = frame::pack(1, &request, &mut plain)?;
        let message = connection.write(plain, &mut sent).ok()?;
        let mut data = Vec::from((message.len() as u16).to_be_bytes());
        data.extend_from_slice(message);
        let answer = device.arrived(&mut place, &data)?;
        let mut plain = [0; MAX_PACKED + EXTRA];
        let answer = connection.read(&answer[2..], &mut plain).ok()?;
        frame::unpack::<Reply>(answer)?.content
    }

    /// A rule on the first device wants the lamp on.
    fn rule_wants_light(&mut self, name: &str) {
        self.things[ASKS].0.over_cable(Request::SetRule(Rule {
            output: name.try_into().unwrap(),
            runs: true,
            when: When::Repeat {
                on: 60_000,
                off: 100,
            },
            longest: None,
        }));
    }

    /// Lets the rules of the first device run. Returns the answer of the other
    /// one, if it was asked at all.
    fn run_rules(&mut self) -> Option<Option<Reply>> {
        self.things[ASKS].0.node.run();
        let order = self.things[ASKS].0.node.order()?;
        assert_eq!(order.key, self.thing_key(ACTS));
        let reply = self.call(ASKS, ACTS, order.request.clone());
        self.things[ASKS].0.node.answered(&order, reply.as_ref());
        Some(reply)
    }

    fn has_light(&self) -> bool {
        self.things[ACTS].0.board.pin(PIN) == Some(true)
    }

    /// With this introduction, and nobody waits.
    fn introduced() -> (Home, Introduction) {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        assert_eq!(home.introduce(&what), Ok(()));
        (home, what)
    }

    fn describe(&mut self, thing: usize, functions: Vec<Function>) {
        let device = self.thing_key(thing);
        self.ask(
            0,
            DevicesRequest::Describe {
                id: 9,
                device,
                functions,
            },
        );
        self.pass(3);
    }

    fn allow(&mut self, thing: usize, rights: Rights) {
        let device = self.thing_key(thing);
        self.ask(0, DevicesRequest::Allow { device, rights });
    }

    fn saved_list(&self) -> Vec<u8> {
        self.pcs[0].center.devices.save()
    }

    /// Whether the cell can sleep now.
    fn rests(&self) -> bool {
        let deadline = self.pcs[0].center.deadline(self.now);
        deadline.is_none_or(|due| due > self.now)
    }

    fn restart(&mut self, list: &[u8]) {
        self.switch_on_with(0, list);
        self.connect_things(0);
    }
}

#[test]
fn a_device_uses_the_output_of_another_one_until_it_ends() {
    let mut home = Home::with_things(2, true);
    let light = |on| Request::Switch {
        name: "light".try_into().unwrap(),
        on,
    };
    assert_eq!(home.call(ASKS, ACTS, light(true)), None, "nobody knows it");
    let what = home.what(ASKS, "lamp", ACTS);
    home.begin(&what);
    assert_eq!(home.told(), [BEGINNING]);
    assert_eq!(home.there(), (0, 0));
    home.pass(3);
    assert_eq!(home.answer(), Some(Ok(())));
    assert_eq!(home.told(), [BEGINNING, KNOWN]);
    assert!(home.rests());
    let target = &home.targets(ASKS)[0];
    assert_eq!(target.ipv4, Some([192, 168, 1, 41].into()));

    home.rule_wants_light("lamp");
    let reply = home.run_rules();
    assert_eq!(reply, Some(Some(Reply::State { on: true })));
    assert!(home.has_light());
    // One function, and only in this direction.
    let refused = |reply| matches!(reply, Some(Reply::Refused(Refusal::NotAllowed(_))));
    assert!(refused(home.call(ASKS, ACTS, Request::Permits)));
    assert_eq!(home.call(ACTS, ASKS, light(true)), None);

    assert!(home.end(&what));
    assert_eq!(home.told(), [ending(true, true)]);
    home.pass(3);
    let ended = DevicesEvent::IntroductionEnded(what);
    assert!(home.pcs[0].events.contains(&ended));
    assert_eq!(home.there(), (0, 0));
    assert_eq!(home.states(0), []);
    assert_eq!(home.call(ASKS, ACTS, light(false)), None);
    assert_eq!(home.run_rules(), None, "its rule is gone too");
    assert!(home.has_light(), "the output stays as it is");
}

#[test]
fn nothing_begins_without_what_it_needs() {
    let mut home = Home::with_things(2, true);
    home.describe(ACTS, vec![output("light", PIN), button("button")]);
    let (asks, acts) = (Some(home.thing_key(ASKS)), Some(home.thing_key(ACTS)));
    let good = home.what(ASKS, "lamp", ACTS);
    let nobody = PublicKey([5; 32]);
    let refused = DeviceProblem::Refused;
    let of = |change: fn(&mut Introduction)| {
        let mut what = good.clone();
        change(&mut what);
        what
    };
    for (what, device, problem) in [
        (of(|it| it.acts = it.asks), None, DeviceProblem::SameDevice),
        (
            of(|it| it.asks = PublicKey([5; 32])),
            Some(nobody),
            DeviceProblem::UnknownDevice,
        ),
        (
            of(|it| it.acts = PublicKey([5; 32])),
            Some(nobody),
            DeviceProblem::UnknownDevice,
        ),
        (of(|it| it.name.clear()), asks, refused(Refusal::Name)),
        (
            of(|it| it.name = "a\nb".into()),
            asks,
            refused(Refusal::Name),
        ),
        (
            of(|it| it.name = "a name that is far too long".into()),
            asks,
            refused(Refusal::Name),
        ),
        (
            of(|it| it.name = "LIGHT".into()),
            asks,
            DeviceProblem::NameTaken,
        ),
        (
            of(|it| it.function = "heater".into()),
            acts,
            DeviceProblem::UnknownFunction,
        ),
        (
            of(|it| it.function = "button".into()),
            acts,
            DeviceProblem::NotAnOutput,
        ),
    ] {
        home.begin(&what);
        assert_eq!(home.answer(), Some(Err((device, problem))), "{what:?}");
        assert_eq!(home.told(), []);
    }
    for (thing, device) in [(ASKS, asks), (ACTS, acts)] {
        let rights = Rights {
            develop: false,
            ..Rights::ALL
        };
        home.allow(thing, rights);
        home.begin(&good);
        let missing = DeviceProblem::Missing(Right::Develop);
        assert_eq!(home.answer(), Some(Err((device, missing))));
        home.allow(thing, Rights::ALL);
    }
    home.pass(5);
    assert_eq!(home.there(), (0, 0));
    let unknown = DevicesEvent::Failed {
        id: 4,
        problem: DeviceProblem::UnknownIntroduction,
    };
    assert!(!home.end(&good));
    assert!(home.pcs[0].events.contains(&unknown));
    // All of this was no harm.
    assert_eq!(home.introduce(&good), Ok(()));
}

#[test]
fn both_devices_need_a_firmware_that_can_do_it() {
    for thing in [ASKS, ACTS] {
        for (version, is_fine) in [("0.6.3", false), ("0.6.4", true), ("new", false)] {
            let mut home = Home::with_things(2, true);
            let what = home.what(ASKS, "lamp", ACTS);
            home.things[thing].0.board.set_firmware(version);
            // After a restart, EvolOS hears of it only when it is connected.
            let list = home.saved_list();
            home.restart(&list);
            home.begin(&what);
            assert_eq!(home.answer(), None, "nobody knows it yet");
            home.pass(12);
            let device = Some(home.thing_key(thing));
            let problem = DeviceProblem::OldFirmware;
            let expected = if is_fine {
                Ok(())
            } else {
                Err((device, problem))
            };
            assert_eq!(home.answer(), Some(expected.clone()), "{version}");
            if !is_fine {
                assert_eq!(home.states(0), [], "{version}");
                assert_eq!(home.there(), (0, 0));
                // Now it is known, so nobody is asked.
                home.begin(&what);
                assert_eq!(home.answer(), Some(expected));
            }
        }
    }
}

#[test]
fn a_device_that_is_away_gets_nothing() {
    for thing in [ASKS, ACTS] {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        home.move_thing(thing, None);
        let device = Some(home.thing_key(thing));
        let problem = DeviceProblem::Unreachable;
        assert_eq!(home.introduce(&what), Err((device, problem)));
        assert_eq!(home.told(), [BEGINNING]);
        let ended = DevicesEvent::IntroductionEnded(what);
        let events = &home.pcs[0].events;
        let at = |wanted: &DevicesEvent| events.iter().position(|event| event == wanted);
        let answer = events
            .iter()
            .position(|event| matches!(event, DevicesEvent::NotIntroduced { .. }));
        assert!(at(&ended).unwrap() < answer.unwrap());
        home.move_thing(thing, Some(place(thing)));
        home.pass(30);
        assert_eq!(home.there(), (0, 0));
        assert_eq!(home.states(0), []);
    }
}

#[test]
fn what_somebody_did_with_the_cable_stays() {
    let mut home = Home::with_things(2, true);
    let asks = Some(home.thing_key(ASKS));
    let what = home.what(ASKS, "lamp", ACTS);
    // The name belongs to something else.
    let lamp = home.thing_key(ACTS);
    home.target_by_cable(ASKS, "Lamp", PublicKey([9; 32]));
    let taken = Err((asks, DeviceProblem::NameTaken));
    assert_eq!(home.introduce(&what), taken);
    assert_eq!(home.there(), (1, 0));
    assert_eq!(home.states(0), []);
    // It uses this output already, under another name.
    home.target_by_cable(ASKS, "my lamp", lamp);
    let before = home.targets(ASKS);
    let second = home.what(ASKS, "third", ACTS);
    let known = Err((asks, DeviceProblem::AlreadyIntroduced));
    assert_eq!(home.introduce(&second), known);
    assert_eq!(home.targets(ASKS), before);
}

#[test]
fn a_full_device_says_so() {
    let mut home = Home::with_things(2, true);
    let (asks, acts) = (Some(home.thing_key(ASKS)), Some(home.thing_key(ACTS)));
    let what = home.what(ASKS, "lamp", ACTS);
    for at in 0..4 {
        home.things[ACTS].0.over_cable(Request::Permit(Permit {
            key: PublicKey([20 + at; 32]),
            function: "light".try_into().unwrap(),
        }));
    }
    let full = DeviceProblem::Refused(Refusal::TooManyPermits);
    assert_eq!(home.introduce(&what), Err((acts, full)));
    assert_eq!(home.states(0), []);
    assert_eq!(home.there(), (0, 4));
    for name in ["one", "two", "three"] {
        home.target_by_cable(ASKS, name, PublicKey([9; 32]));
    }
    let full = DeviceProblem::Refused(Refusal::TooManyTargets);
    assert_eq!(home.introduce(&what), Err((asks, full)));
    assert_eq!(home.there(), (3, 4));
}

#[test]
fn a_device_with_other_functions_does_not_begin() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    // Another pin has this name now, and EvolOS has not seen it yet.
    let functions = Functions::from_slice(&[output("light", 3)]).unwrap();
    let acts = home.thing_key(ACTS);
    home.things[ACTS].0.over_cable(Request::Describe(functions));
    let changed = Err((Some(acts), DeviceProblem::Changed));
    assert_eq!(home.introduce(&what), changed);
    assert_eq!(home.there(), (0, 0));
    home.begin(&what);
    assert_eq!(home.answer(), Some(changed));
}

#[test]
fn a_device_that_does_not_allow_it_leaves_nothing_behind() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    let me = home.own_key(0);
    let own = |rights| {
        Request::AddOwner(Owner {
            key: me,
            name: "EvolOS".try_into().unwrap(),
            rights,
        })
    };
    let rights = Rights {
        develop: false,
        ..Rights::ALL
    };
    home.things[ACTS].0.over_cable(own(rights));
    let (asks, acts) = (home.thing_key(ASKS), home.thing_key(ACTS));
    let refused = DeviceProblem::Refused(Refusal::NotAllowed(Right::Develop));
    let no = |device| Err((Some(device), refused.clone()));
    assert_eq!(home.introduce(&what), no(acts));
    assert_eq!(home.states(0), []);
    home.things[ACTS].0.over_cable(own(Rights::ALL));
    home.things[ASKS].0.over_cable(own(rights));
    assert_eq!(home.introduce(&what), no(asks));
    assert_eq!(home.there(), (0, 0));
    assert_eq!(home.states(0), []);
}

#[test]
fn both_devices_get_a_line_although_others_wait() {
    let mut home = Home::with_things(20, true);
    home.pass(120);
    for thing in [2, 17] {
        let (device, functions) = (home.thing_key(thing), vec![output("light", PIN)]);
        home.ask(0, DevicesRequest::Accept { device, functions });
    }
    // At least one of them has no line now.
    home.pass(30);
    let what = home.what(2, "lamp", 17);
    assert_eq!(home.introduce(&what), Ok(()));
    home.pass(300);
    assert_eq!(home.states(0), [KNOWN]);
    assert!(home.end(&what));
    home.pass(200);
    assert_eq!(home.states(0), []);
    assert_eq!((home.targets(2), home.permits(17)), (vec![], vec![]));
}

#[test]
fn a_right_that_is_taken_back_in_the_middle_ends_it() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    home.things[ACTS].0.is_silent = |request| matches!(request, Request::Permit(_));
    home.begin(&what);
    home.pass(2);
    assert_eq!(home.there(), (0, 1));
    for thing in [ASKS, ACTS] {
        home.allow(thing, NO_RIGHTS);
    }
    home.things[ACTS].0.is_silent = |_| false;
    home.pass(30);
    let missing = DeviceProblem::Missing(Right::Develop);
    let acts = Some(home.thing_key(ACTS));
    assert_eq!(home.answer(), Some(Err((acts, missing))));
    // To take it back needs no right.
    assert_eq!(home.there(), (0, 0));
    assert_eq!(home.states(0), []);
}

#[test]
fn a_lost_answer_is_asked_for_again() {
    let silent: [(usize, Silence); 3] = [
        (ACTS, |request| matches!(request, Request::Permit(_))),
        (ASKS, |request| matches!(request, Request::SetTarget(_))),
        // Only the first look at the functions.
        (ACTS, |request| matches!(request, Request::Functions)),
    ];
    for (number, (thing, is_silent)) in silent.into_iter().enumerate() {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        home.things[thing].0.is_silent = is_silent;
        home.begin(&what);
        home.pass(3);
        assert_eq!(home.answer(), None);
        home.things[thing].0.is_silent = |_| false;
        home.pass(20);
        if number < 2 {
            assert_eq!(home.answer(), Some(Ok(())), "{number}");
            assert_eq!(home.there(), (1, 1));
            assert_eq!(home.states(0), [KNOWN]);
        } else {
            // It never left, so nothing has to be taken back.
            let answer = home.answer();
            assert!(matches!(answer, Some(Err(_))), "{number}: {answer:?}");
            assert_eq!(home.there(), (0, 0));
            assert_eq!(home.states(0), []);
        }
    }
}

#[test]
fn a_lost_line_does_not_end_it() {
    let silent: [(usize, Silence); 2] = [
        (ACTS, |request| matches!(request, Request::Permit(_))),
        (ASKS, |request| matches!(request, Request::SetTarget(_))),
    ];
    for (thing, is_silent) in silent {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        home.things[thing].0.is_silent = is_silent;
        home.begin(&what);
        home.pass(1);
        home.move_thing(thing, None);
        assert_eq!(home.answer(), None);
        home.things[thing].0.is_silent = |_| false;
        home.move_thing(thing, Some(place(thing)));
        home.pass(8);
        assert_eq!(home.answer(), Some(Ok(())));
        assert_eq!(home.there(), (1, 1));
    }
}

#[test]
fn a_new_function_can_have_the_name_already() {
    let mut home = Home::with_things(2, true);
    let functions = Functions::from_slice(&[output("light", PIN), button("Lamp")]).unwrap();
    home.things[ASKS].0.over_cable(Request::Describe(functions));
    let what = home.what(ASKS, "lamp", ACTS);
    let taken = Err((Some(home.thing_key(ASKS)), DeviceProblem::NameTaken));
    assert_eq!(home.introduce(&what), taken);
    home.pass(5);
    assert_eq!(home.there(), (0, 0), "the permit was taken back");
    assert_eq!(home.states(0), []);
}

#[test]
fn whatever_stays_unclear_is_taken_back() {
    let silent: [(usize, Silence, IntroductionState); 2] = [
        (
            ACTS,
            |request| matches!(request, Request::Permit(_) | Request::Forbid(_)),
            ending(false, true),
        ),
        (
            ASKS,
            |request| {
                matches!(
                    request,
                    Request::SetTarget(_) | Request::RemoveTarget(_) | Request::Targets
                )
            },
            ending(true, true),
        ),
    ];
    for (thing, is_silent, state) in silent {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        home.begin(&what);
        home.things[thing].0.is_silent = is_silent;
        if thing == ASKS {
            // The first look at the targets still works.
            home.things[thing].0.is_silent = |request| matches!(request, Request::SetTarget(_));
        }
        let mut waited = 0;
        while home.answer().is_none() {
            home.pass(1);
            waited += 1;
            assert!(waited < 40, "a person does not wait for ever");
            if thing == ASKS && home.targets(ASKS).len() == 1 {
                home.things[thing].0.is_silent = is_silent;
            }
        }
        let device = Some(home.thing_key(thing));
        let problem = DeviceProblem::Unconfirmed;
        assert_eq!(home.answer(), Some(Err((device, problem))));
        assert_eq!(home.told()[..2], [BEGINNING, state]);
        home.pass(60);
        assert_eq!(home.states(0).len(), 1, "it never said that it is over");
        home.things[thing].0.is_silent = |_| false;
        home.pass(90);
        assert_eq!(home.there(), (0, 0));
        assert_eq!(home.states(0), []);
    }
}

#[test]
fn an_end_reaches_a_device_later() {
    for (thing, state) in [(ASKS, ending(true, false)), (ACTS, ending(false, true))] {
        let (mut home, what) = Home::introduced();
        home.move_thing(thing, None);
        assert!(home.end(&what));
        home.pass(20);
        assert_eq!(home.states(0), [state]);
        // The dead device needs no line and holds nobody up.
        let key = home.thing_key(thing);
        assert!(!home.pcs[0].center.devices.is_busy(key));
        assert!(home.rests());
        assert!(!evolos_unit::Part::has_orders(&home.pcs[0].center.devices));
        // To end it once more changes nothing.
        assert!(home.end(&what));
        assert_eq!(home.told(), []);

        let list = home.saved_list();
        home.restart(&list);
        home.pass(20);
        assert_eq!(home.states(0), [state]);
        home.move_thing(thing, Some(place(thing)));
        home.pass(40);
        assert_eq!(home.states(0), []);
        assert_eq!(home.there(), (0, 0));
        let ended = DevicesEvent::IntroductionEnded(what);
        assert!(home.pcs[0].events.contains(&ended));
    }
}

#[test]
fn an_end_needs_no_right_and_survives_lost_answers() {
    let (mut home, what) = Home::introduced();
    for thing in [ASKS, ACTS] {
        home.allow(thing, NO_RIGHTS);
        home.things[thing].0.is_silent =
            |request| matches!(request, Request::Forbid(_) | Request::RemoveTarget(_));
    }
    assert!(home.end(&what));
    home.pass(30);
    assert_eq!(home.there(), (0, 0), "both did it");
    for thing in [ASKS, ACTS] {
        home.things[thing].0.is_silent = |_| false;
    }
    home.pass(90);
    assert_eq!(home.states(0), []);
}

#[test]
fn an_end_leaves_what_somebody_else_made() {
    let (mut home, what) = Home::introduced();
    // The name is for something else now.
    home.target_by_cable(ASKS, "lamp", PublicKey([9; 32]));
    let before = home.targets(ASKS);
    assert!(home.end(&what));
    home.pass(5);
    assert_eq!(home.states(0), []);
    assert_eq!(home.targets(ASKS), before);
    assert_eq!(home.permits(ACTS), []);
}

#[test]
fn a_person_can_end_it_while_it_begins() {
    let silent: [(usize, Silence); 3] = [
        (ASKS, |request| matches!(request, Request::Targets)),
        (ACTS, |request| matches!(request, Request::Permit(_))),
        (ASKS, |request| matches!(request, Request::SetTarget(_))),
    ];
    for (thing, is_silent) in silent {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        home.things[thing].0.is_silent = is_silent;
        home.begin(&what);
        home.pass(1);
        home.things[thing].0.is_silent = |_| false;
        let introduction = what.clone();
        home.ask(
            0,
            DevicesRequest::EndIntroduction {
                id: 4,
                introduction,
            },
        );
        let stopped = Err((None, DeviceProblem::UnknownIntroduction));
        assert_eq!(home.answer(), Some(stopped));
        assert_eq!(home.told(), [BEGINNING, ending(true, true)]);
        home.pass(60);
        assert_eq!(home.states(0), []);
        assert_eq!(home.there(), (0, 0));
        assert_eq!(home.introduce(&what), Ok(()));
    }
}

#[test]
fn one_begins_at_a_time() {
    let mut home = Home::with_things(3, true);
    let first = home.what(0, "lamp", 1);
    home.begin(&first);
    let introduction = home.what(1, "lamp", 2);
    home.ask(
        0,
        DevicesRequest::Introduce {
            id: 5,
            introduction,
        },
    );
    let busy = DevicesEvent::NotIntroduced {
        id: 5,
        device: None,
        problem: DeviceProblem::Busy,
    };
    assert!(home.pcs[0].events.contains(&busy));
    home.pass(3);
    assert_eq!(home.answer(), Some(Ok(())));
    // Each device can have several, in both directions.
    for (asks, name, acts) in [(1, "lamp", 0), (0, "other", 2), (2, "lamp", 1)] {
        let what = home.what(asks, name, acts);
        assert_eq!(home.introduce(&what), Ok(()), "{asks} {acts}");
    }
    assert_eq!(home.states(0), [KNOWN; 4]);
    // The same once more, or under another name, or a name twice.
    let of = |home: &Home, name, acts| home.what(0, name, acts);
    let asks = Some(home.thing_key(0));
    for (name, acts, problem) in [
        ("LAMP", 1, DeviceProblem::AlreadyIntroduced),
        ("new", 1, DeviceProblem::AlreadyIntroduced),
    ] {
        let what = of(&home, name, acts);
        assert_eq!(home.introduce(&what), Err((asks, problem)));
    }
    let everything: Vec<Introduction> = home.all_states(0).into_iter().map(|it| it.0).collect();
    for what in &everything {
        assert!(home.end(what));
    }
    home.pass(5);
    assert_eq!(home.states(0), []);
    for thing in 0..3 {
        assert_eq!(home.targets(thing), []);
        assert_eq!(home.permits(thing), []);
    }
}

#[test]
fn a_new_one_goes_on_with_what_still_ends() {
    let (mut home, old) = Home::introduced();
    // The first device does not hear of the end.
    home.move_thing(ASKS, None);
    assert!(home.end(&old));
    home.pass(5);
    assert_eq!(home.states(0), [ending(true, false)]);
    // The same output under a new name.
    let new = home.what(ASKS, "new lamp", ACTS);
    home.begin(&new);
    home.move_thing(ASKS, Some(place(ASKS)));
    home.pass(20);
    assert_eq!(home.answer(), Some(Ok(())));
    assert_eq!(home.all_states(0), [(new.clone(), KNOWN)]);
    assert_eq!(home.targets(ASKS)[0].name, "new lamp");

    // And now the device with the output does not hear of it.
    home.move_thing(ACTS, None);
    assert!(home.end(&new));
    home.pass(5);
    assert_eq!(home.states(0), [ending(false, true)]);
    home.begin(&old);
    home.move_thing(ACTS, Some(place(ACTS)));
    home.pass(20);
    assert_eq!(home.answer(), Some(Ok(())));
    home.pass(60);
    assert_eq!(home.all_states(0), [(old.clone(), KNOWN)]);
    assert_eq!(home.there(), (1, 1), "its permit was not taken away");

    // Exactly the same again.
    home.move_thing(ACTS, None);
    assert!(home.end(&old));
    home.pass(5);
    let away = Err((Some(home.thing_key(ACTS)), DeviceProblem::Unreachable));
    assert_eq!(home.introduce(&old), away);
    assert_eq!(home.states(0), [ending(false, true)], "still not heard");
    home.move_thing(ACTS, Some(place(ACTS)));
    assert_eq!(home.introduce(&old), Ok(()));
    home.pass(60);
    assert_eq!(home.all_states(0), [(old, KNOWN)]);
    assert_eq!(home.there(), (1, 1));
}

#[test]
fn a_restart_ends_what_was_not_finished() {
    let silent: [Option<(usize, Silence)>; 3] = [
        // Nothing left yet.
        None,
        Some((ACTS, |request| matches!(request, Request::Permit(_)))),
        Some((ASKS, |request| matches!(request, Request::SetTarget(_)))),
    ];
    for (number, silent) in silent.into_iter().enumerate() {
        let mut home = Home::with_things(2, true);
        let what = home.what(ASKS, "lamp", ACTS);
        if let Some((thing, is_silent)) = silent {
            home.things[thing].0.is_silent = is_silent;
        }
        home.begin(&what);
        if silent.is_some() {
            home.pass(1);
        }
        let there = home.there();
        assert_eq!(there, [(0, 0), (0, 1), (1, 1)][number]);
        let list = home.saved_list();
        let (saved, _) = SavedList::read(&list).unwrap();
        assert_eq!(saved.introductions[0].state, SavedState::Beginning);
        for (thing, _) in &mut home.things {
            thing.is_silent = |_| false;
        }
        home.restart(&list);
        home.pass(1);
        assert!(home.told().contains(&ending(true, true)));
        home.pass(30);
        assert_eq!(home.states(0), []);
        assert_eq!(home.there(), (0, 0), "{number}");
        assert_eq!(home.introduce(&what), Ok(()));
    }
}

#[test]
fn it_is_on_the_stick_before_a_device_changes() {
    let mut home = Home::with_things(2, true);
    let save = |home: &mut Home| {
        let mut data = Vec::new();
        while let Some(request) = home.pcs[0].center.next_save() {
            if let DeviceListRequest::Save { data: more, .. } = request {
                data.extend(more);
            }
        }
        data
    };
    save(&mut home);
    let what = home.what(ASKS, "lamp", ACTS);
    // As in the cell: a round sends first and then saves.
    home.begin(&what);
    let effects = home.pcs[0].center.go_on(home.now);
    home.follow(0, effects);
    assert_eq!(home.there(), (0, 0));
    let (list, _) = SavedList::read(&save(&mut home)).unwrap();
    assert_eq!(list.introductions, [saved(&home, SavedState::Beginning)]);
    let effects = home.pcs[0].center.go_on(home.now);
    home.follow(0, effects);
    assert_eq!(home.there(), (0, 1));
}

#[test]
fn a_restart_keeps_what_is_known_and_what_is_lost() {
    let (mut home, _) = Home::introduced();
    let list = home.saved_list();
    home.move_thing(ACTS, None);
    home.restart(&list);
    home.pass(20);
    assert_eq!(home.states(0), [KNOWN], "nobody said anything else");
    let permit = home.permits(ACTS)[0].clone();
    home.things[ACTS].0.over_cable(Request::Forbid(permit));
    home.move_thing(ACTS, Some(place(ACTS)));
    home.pass(40);
    assert_eq!(home.states(0), [LOST]);
    home.move_thing(ACTS, None);
    let list = home.saved_list();
    home.restart(&list);
    home.pass(20);
    assert_eq!(home.states(0), [LOST]);
}

#[test]
fn somebody_with_a_cable_changes_it_and_a_person_repairs_it() {
    let (mut home, what) = Home::introduced();
    home.things[ASKS]
        .0
        .over_cable(Request::RemoveTarget("lamp".try_into().unwrap()));
    home.move_thing(ASKS, None);
    home.move_thing(ASKS, Some(place(ASKS)));
    home.pcs[0].events.clear();
    home.pass(20);
    assert_eq!(home.told(), [LOST]);
    // It does not work now, but the person can try it again.
    home.move_thing(ACTS, None);
    let away = Err((Some(home.thing_key(ACTS)), DeviceProblem::Unreachable));
    assert_eq!(home.introduce(&what), away);
    assert_eq!(home.states(0), [LOST]);
    home.move_thing(ACTS, Some(place(ACTS)));
    assert_eq!(home.introduce(&what), Ok(()));
    assert_eq!(home.told().last(), Some(&KNOWN));
    assert_eq!(home.there(), (1, 1));

    // Somebody makes it again with the cable, so it is known by itself.
    let permit = home.permits(ACTS)[0].clone();
    for (request, state) in [
        (Request::Forbid(permit.clone()), LOST),
        (Request::Permit(permit), KNOWN),
    ] {
        home.things[ACTS].0.over_cable(request);
        home.move_thing(ACTS, None);
        home.move_thing(ACTS, Some(place(ACTS)));
        home.pass(20);
        assert_eq!(home.states(0), [state]);
    }
}

#[test]
fn a_function_that_changes_loses_its_introduction() {
    let (mut home, what) = Home::introduced();
    home.describe(ACTS, vec![output("light", PIN), button("button")]);
    assert_eq!(home.states(0), [KNOWN], "it is the same as before");
    home.describe(ACTS, vec![output("light", 3)]);
    assert_eq!(home.states(0), [LOST]);
    assert_eq!(home.there(), (1, 0));
    assert_eq!(home.introduce(&what), Ok(()));
    home.describe(ACTS, vec![button("button")]);
    assert_eq!(home.states(0), [LOST]);
    let unknown = DeviceProblem::UnknownFunction;
    let acts = Some(home.thing_key(ACTS));
    assert_eq!(home.introduce(&what), Err((acts, unknown)));
    assert_eq!(home.states(0), [LOST]);
    assert!(home.end(&what));
    home.pass(5);
    assert_eq!(home.states(0), []);
    assert_eq!(home.there(), (0, 0));
}

#[test]
fn a_function_changed_with_the_cable_is_noticed_and_can_end() {
    let (mut home, what) = Home::introduced();
    let functions = Functions::from_slice(&[output("heater", PIN)]).unwrap();
    home.things[ACTS].0.over_cable(Request::Describe(functions));
    home.pass(30);
    assert_eq!(home.states(0), [LOST]);
    // Nobody has accepted the new functions, and still it can end.
    assert!(home.end(&what));
    home.pass(5);
    assert_eq!(home.states(0), []);
    assert_eq!(home.there(), (0, 0));
}

#[test]
fn without_the_right_the_last_state_stays() {
    let (mut home, _) = Home::introduced();
    home.allow(ASKS, NO_RIGHTS);
    home.things[ASKS]
        .0
        .over_cable(Request::RemoveTarget("lamp".try_into().unwrap()));
    home.move_thing(ASKS, None);
    home.move_thing(ASKS, Some(place(ASKS)));
    home.pass(30);
    assert_eq!(home.states(0), [KNOWN]);
    home.allow(ASKS, Rights::ALL);
    home.pass(3);
    assert_eq!(home.states(0), [LOST]);
}

#[test]
fn a_removed_device_is_forgotten_by_the_other_one() {
    for gone in [ASKS, ACTS] {
        for is_known in [true, false] {
            let mut home = Home::with_things(2, true);
            let what = home.what(ASKS, "lamp", ACTS);
            if !is_known {
                home.things[ACTS].0.is_silent = |request| matches!(request, Request::Permit(_));
            }
            home.begin(&what);
            home.pass(2);
            home.things[ACTS].0.is_silent = |_| false;
            let device = home.thing_key(gone);
            home.ask(0, DevicesRequest::Remove { device });
            let state = ending(gone != ASKS, gone != ACTS);
            assert_eq!(home.told().last(), Some(&state));
            if !is_known {
                let problem = DeviceProblem::UnknownDevice;
                assert_eq!(home.answer(), Some(Err((Some(device), problem))));
            }
            home.pass(20);
            assert_eq!(home.states(0), []);
            let ended = DevicesEvent::IntroductionEnded(what);
            assert!(home.pcs[0].events.contains(&ended));
            let there = home.there();
            assert_eq!([there.0, there.1][1 - gone], 0, "{gone} {is_known}");
        }
    }
}

#[test]
fn nobody_is_left_to_hear_of_the_end() {
    let (mut home, what) = Home::introduced();
    home.move_thing(ACTS, None);
    let device = home.thing_key(ASKS);
    home.ask(0, DevicesRequest::Remove { device });
    home.pass(5);
    assert_eq!(home.states(0), [ending(false, true)]);
    home.pcs[0].events.clear();
    let device = home.thing_key(ACTS);
    home.ask(0, DevicesRequest::Remove { device });
    assert_eq!(home.states(0), []);
    let ended = DevicesEvent::IntroductionEnded(what);
    assert!(home.pcs[0].events.contains(&ended));
    assert_eq!(home.saved_list()[0], 3, "an older EvolOS can read it again");
}

#[test]
fn another_manager_goes_on() {
    let (mut home, what) = Home::introduced();
    home.join(1, "Kitchen");
    home.pass(30);
    assert_eq!(home.all_states(1), home.all_states(0));
    // Without a line to the first one, it changes nothing.
    home.split();
    for (request, answer) in [
        (
            DevicesRequest::Introduce {
                id: 3,
                introduction: what.clone(),
            },
            DevicesEvent::NotIntroduced {
                id: 3,
                device: None,
                problem: DeviceProblem::NotReached,
            },
        ),
        (
            DevicesRequest::EndIntroduction {
                id: 4,
                introduction: what.clone(),
            },
            DevicesEvent::Failed {
                id: 4,
                problem: DeviceProblem::NotReached,
            },
        ),
    ] {
        home.ask(1, request);
        home.pass(1);
        assert!(home.pcs[1].events.contains(&answer));
    }
    home.is_split = false;
    home.pass(60);
    assert_eq!(home.all_states(0), [(what.clone(), KNOWN)]);
    // A device that is away does not hold up the change.
    home.move_thing(ACTS, None);
    home.pcs[1].events.clear();
    home.ask(
        1,
        DevicesRequest::EndIntroduction {
            id: 5,
            introduction: what.clone(),
        },
    );
    home.pass(10);
    let done = DevicesEvent::Done { id: 5 };
    assert!(home.pcs[1].events.contains(&done), "with it, it does");
    assert_eq!(home.states(1), [ending(false, true)]);
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(10);
    let done = DevicesEvent::Changing(Changing::Done);
    assert!(home.pcs[0].events.contains(&done));
    assert_eq!(home.states(1), [ending(false, true)]);
    home.move_thing(ACTS, Some(place(ACTS)));
    home.pass(60);
    assert_eq!(home.there(), (0, 0));
    assert_eq!((home.states(0), home.states(1)), (vec![], vec![]));
    let ended = DevicesEvent::IntroductionEnded(what);
    for pc in &home.pcs {
        assert!(pc.events.contains(&ended));
    }
}

#[test]
fn a_change_of_the_manager_waits_for_an_introduction() {
    let mut home = Home::with_things(2, true);
    home.join(1, "Kitchen");
    home.pass(30);
    let what = home.what(ASKS, "lamp", ACTS);
    home.things[ACTS].0.is_silent = |request| matches!(request, Request::Permit(_));
    home.begin(&what);
    home.pass(1);
    let kitchen = home.own_key(1);
    home.ask(0, DevicesRequest::ChangeActive(kitchen));
    home.pass(1);
    assert_eq!(home.answer(), None);
    assert!(!home.pcs[0].center.devices.is_passive());
    home.things[ACTS].0.is_silent = |_| false;
    home.pass(9);
    assert_eq!(home.answer(), Some(Ok(())));
    home.pass(60);
    assert_eq!(home.states(0), [KNOWN]);
    assert_eq!(home.states(1), [KNOWN]);
}

#[test]
fn a_manager_that_takes_over_ends_what_it_does_not_know() {
    let mut home = Home::with_things(2, true);
    home.join(1, "Kitchen");
    home.pass(30);
    let what = home.what(ASKS, "lamp", ACTS);
    home.things[ACTS].0.is_silent = |request| matches!(request, Request::Permit(_));
    home.begin(&what);
    home.pass(2);
    assert_eq!(home.states(1), [BEGINNING], "it only shows the copy");
    assert_eq!(home.there(), (0, 1));
    home.split();
    home.ask(1, DevicesRequest::TakeOver);
    home.things[ACTS].0.is_silent = |_| false;
    home.is_split = false;
    home.pass(120);
    let leads = |at: usize| !home.pcs[at].center.devices.is_passive();
    assert_eq!((leads(0), leads(1)), (false, true));
    // It did not know how far this came, so both devices forgot it.
    assert_eq!((home.states(0), home.states(1)), (vec![], vec![]));
    assert_eq!(home.there(), (0, 0));
    let passive = Err((None, DeviceProblem::Passive));
    assert_eq!(home.answer(), Some(passive), "nobody waits for ever");
}

#[test]
fn whoever_leaves_the_unit_shows_nothing_any_more() {
    let (mut home, what) = Home::introduced();
    home.join(1, "Kitchen");
    home.pass(30);
    home.pcs[1].events.clear();
    home.ask(1, DevicesRequest::LeaveUnit);
    home.pass(1);
    let ended = DevicesEvent::IntroductionEnded(what);
    assert!(home.pcs[1].events.contains(&ended));
    let is_removed = |event: &&DevicesEvent| matches!(event, DevicesEvent::Removed(_));
    let removed = home.pcs[1].events.iter().filter(is_removed);
    assert_eq!(removed.count(), 2);
    home.pass(30);
    assert_eq!(home.states(0), [KNOWN]);
    assert_eq!(home.there(), (1, 1));
}

#[test]
fn a_device_that_gets_new_firmware_is_busy() {
    let mut home = Home::with_things(2, true);
    home.things[ACTS]
        .0
        .over_cable(Request::Trust(evolos_device::Publisher {
            key: evolos_fake_device::publisher(1),
            name: "somebody".try_into().unwrap(),
        }));
    let file = evolos_fake_device::firmware_file("0.8.0", 1);
    home.files.insert("Fake".into(), file);
    let list = home.saved_list();
    home.restart(&list);
    home.pass(20);
    let what = home.what(ASKS, "lamp", ACTS);
    let device = home.thing_key(ACTS);
    // An update that comes later waits until the introduction is done.
    home.things[ACTS].0.is_silent = |request| matches!(request, Request::Permit(_));
    home.begin(&what);
    home.pass(1);
    home.ask(0, DevicesRequest::Update { id: 8, device });
    home.pass(1);
    assert_eq!(home.things[ACTS].0.board.firmware(), "0.7.0");
    home.things[ACTS].0.is_silent = |request| matches!(request, Request::Part { .. });
    home.pass(12);
    assert_eq!(home.answer(), Some(Ok(())));

    let updating = |event: &DevicesEvent| matches!(event, DevicesEvent::Device(info) if matches!(info.update, Update::Sending { .. }));
    assert!(home.pcs[0].events.iter().any(updating));
    let back = home.what(ACTS, "lamp", ASKS);
    let busy = Err((Some(device), DeviceProblem::Busy));
    assert_eq!(home.introduce(&back), busy);
    home.things[ACTS].0.is_silent = |_| false;
    home.pass(60);
    assert_eq!(home.things[ACTS].0.board.firmware(), "0.8.0");
    // The introduction is still there after that.
    assert_eq!(home.states(0), [KNOWN]);
    assert_eq!(home.there(), (1, 1));
    assert_eq!(home.introduce(&back), Ok(()));
    let updates = Updates::Manual;
    home.ask(0, DevicesRequest::Updates { device, updates });
}

impl Home {
    /// The device is in the Wi-Fi with these addresses.
    fn join_wifi(&mut self, thing: usize, addresses: &[&str]) {
        let addresses = addresses.iter().map(|one| one.parse::<IpAddr>().unwrap());
        let addresses: Addresses = addresses.collect();
        let device = &mut self.things[thing].0;
        device.over_cable(Request::Join(Access {
            name: "home".try_into().unwrap(),
            password: Password("a long password".try_into().unwrap()),
        }));
        device
            .node
            .network_connected(device.node.network().0, &addresses, -50);
        let last = SocketAddr::new(addresses[0], 48630);
        self.move_thing(thing, Some(last));
    }

    /// What the first device wants there now, as it says itself.
    fn target_state(&mut self) -> Reply {
        let name = "lamp".try_into().unwrap();
        self.things[ASKS].0.over_cable(Request::Status(name))
    }
}

#[test]
fn a_new_address_is_told_only_if_it_is_needed() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    let first = "192.168.1.41";
    let moves = |home: &mut Home, addresses: &[&str]| {
        // EvolOS finds it at the first one. How is not part of this test.
        home.join_wifi(ACTS, addresses);
        let (key, to) = (home.thing_key(ACTS), home.things[ACTS].1);
        home.pcs[0].center.devices.with(key, |device| {
            device.reached_at(to);
            crate::device::Outcome::default()
        });
        home.pcs[0].events.clear();
        // It tries the old ones as well.
        home.pass(120);
    };
    moves(&mut home, &[first]);
    assert_eq!(home.introduce(&what), Ok(()));
    home.rule_wants_light("lamp");
    home.run_rules();
    let running = home.target_state();

    // The same address again changes nothing, and neither does one more.
    moves(&mut home, &[first]);
    moves(&mut home, &["192.168.1.77", first]);
    assert_eq!(home.targets(ASKS)[0].ipv4, Some([192, 168, 1, 41].into()));
    assert_eq!(home.target_state(), running);

    moves(&mut home, &["192.168.1.78"]);
    assert_eq!(home.targets(ASKS)[0].ipv4, Some([192, 168, 1, 78].into()));
    assert_eq!(home.told(), [], "nobody has to know");
    assert_eq!(home.states(0), [KNOWN]);

    // With IPv6, it finds the other one anyway.
    moves(&mut home, &["192.168.1.79", "fe80::41"]);
    let target = home.targets(ASKS).remove(0);
    assert_eq!(target.ipv4, Some([192, 168, 1, 79].into()));
    assert_eq!(target.ipv6, Some("fe80::41".parse().unwrap()));
    moves(&mut home, &["192.168.1.80", "fe80::41"]);
    assert_eq!(home.targets(ASKS), [target]);
}

fn saved(home: &Home, state: SavedState) -> SavedIntroduction {
    let what = home.what(ASKS, "lamp", ACTS);
    SavedIntroduction {
        asks: what.asks,
        name: what.name,
        acts: what.acts,
        function: what.function,
        state,
    }
}

#[test]
fn only_a_list_with_introductions_is_a_new_version() {
    let mut home = Home::with_things(2, true);
    let before = home.saved_list();
    assert_eq!(before[0], 3);
    let what = home.what(ASKS, "lamp", ACTS);
    assert_eq!(home.introduce(&what), Ok(()));
    let list = home.saved_list();
    assert_eq!(list[0], 6);
    let (read, unit) = SavedList::read(&list).unwrap();
    assert!(unit.is_some());
    assert_eq!(read.introductions, [saved(&home, SavedState::Known)]);
    assert_eq!(read.write(unit.as_ref()), list);
    for end in 1..list.len() {
        assert!(SavedList::read(&list[..end]).is_err(), "{end}");
    }
    // Everything that can be behind the list is still there.
    let (mut read, _) = SavedList::read(&list).unwrap();
    let device = home.thing_key(ACTS);
    read.updates.chosen.push((device, Updates::Never));
    read.publisher = Some([3; 32]);
    let list = read.write(None);
    let (read, unit) = SavedList::read(&list).unwrap();
    assert!(unit.is_none());
    assert_eq!(read.publisher, Some([3; 32]));
    assert_eq!(read.updates.chosen, [(device, Updates::Never)]);
    assert_eq!(read.introductions.len(), 1);

    home.end(&what);
    home.pass(5);
    let after = home.saved_list();
    assert_eq!(after[0], 3);
    // Only the unit behind it counts each change.
    let alone = |list: &[u8]| SavedList::read(list).unwrap().0.write(None);
    assert_eq!(alone(&after), alone(&before));
}

#[test]
fn entries_that_make_no_sense_are_dropped() {
    let home = Home::with_things(3, true);
    let good = saved(&home, SavedState::Known);
    let nobody = PublicKey([5; 32]);
    let of = |change: &dyn Fn(&mut SavedIntroduction)| {
        let mut one = good.clone();
        change(&mut one);
        one
    };
    let third = home.thing_key(2);
    let over = SavedState::Ending {
        asks: false,
        acts: false,
    };
    let both = SavedState::Ending {
        asks: true,
        acts: true,
    };
    let bad = [
        of(&|it| it.name.clear()),
        of(&|it| it.name = "a\nb".into()),
        of(&|it| it.name = "a name that is far too long".into()),
        of(&|it| it.function = " light".into()),
        of(&|it| it.acts = it.asks),
        of(&|it| (it.asks, it.acts) = (nobody, PublicKey([6; 32]))),
        of(&|it| (it.name, it.state) = ("old".into(), over)),
        // Twice, also with other letters.
        of(&|it| it.name = "LAMP".into()),
        of(&|it| it.state = both),
        // The same name or the same output twice.
        of(&|it| it.acts = third),
        of(&|it| it.name = "again".into()),
    ];
    let read = |introductions: Vec<SavedIntroduction>| {
        let (mut list, unit) = SavedList::read(&home.saved_list()).unwrap();
        list.introductions = introductions;
        let mut devices = crate::Devices::default();
        devices.load(&list.write(unit.as_ref())).unwrap();
        assert_eq!(devices.count(), 3);
        devices.introducing.to_saved()
    };
    let mut all = vec![good.clone()];
    all.extend(bad.clone());
    assert_eq!(read(all), std::slice::from_ref(&good));
    for one in &bad[..7] {
        assert_eq!(read(vec![one.clone()]), [], "{one:?}");
    }
    // Whoever is left still has to hear of the end.
    let without = |is_asks: bool| {
        let one = of(&|it| {
            *(if is_asks { &mut it.asks } else { &mut it.acts }) = nobody;
        });
        read(vec![one])[0].state
    };
    let left = |asks, acts| SavedState::Ending { asks, acts };
    assert_eq!(without(true), left(false, true));
    assert_eq!(without(false), left(true, false));

    // A device has room for so many.
    let numbered = |count: usize| {
        let many = (0..count).map(|at| {
            of(&|it| {
                it.name = format!("lamp {at}");
                it.function = format!("light {at}");
            })
        });
        many.collect::<Vec<_>>()
    };
    assert_eq!(read(numbered(5)).len(), 3);
    let mut ends = numbered(5);
    ends.iter_mut().for_each(|one| one.state = both);
    assert_eq!(read(ends).len(), 5, "what is over needs no room");
}

#[test]
fn a_new_chat_hears_of_all_after_the_devices() {
    let (mut home, introduction) = Home::introduced();
    let effects = home.pcs[0].center.chat_connected(home.now);
    let info = IntroductionInfo {
        introduction,
        state: KNOWN,
    };
    let introduced = crate::Effect::Chat(DevicesEvent::Introduced(info));
    let at = effects.iter().position(|effect| *effect == introduced);
    let is_device = |effect: &crate::Effect| {
        let crate::Effect::Chat(event) = effect else {
            return false;
        };
        matches!(
            event,
            DevicesEvent::Device(_) | DevicesEvent::Function { .. }
        )
    };
    assert!(effects.iter().rposition(is_device) < at);
    let rules = effects
        .iter()
        .position(|effect| matches!(effect, crate::Effect::Chat(DevicesEvent::WifiRules { .. })));
    assert!(at < rules, "the rules for the Wi-Fi come behind them");
}

/// Two devices that answer whatever a test wants.
struct Made {
    devices: crate::Devices,
    keys: [PublicKey; 2],
    now: Duration,
    events: Vec<DevicesEvent>,
    asked: Vec<Request>,
    permits: Permits,
    targets: Targets,
    /// The next answers to these.
    refusals: Vec<(Silence, Refusal)>,
    /// They say that they do it, and do nothing.
    lies: bool,
    /// They answer something that belongs to another question.
    is_confused: bool,
}

impl Made {
    fn new() -> Made {
        let mut made = Made {
            devices: crate::Devices::default(),
            keys: [PublicKey([1; 32]), PublicKey([2; 32])],
            now: Duration::from_secs(100),
            events: Vec::new(),
            asked: Vec::new(),
            permits: Permits::new(),
            targets: Targets::new(),
            refusals: Vec::new(),
            lies: false,
            is_confused: false,
        };
        for (at, device) in made.keys.into_iter().enumerate() {
            let (name, address) = (format!("Lamp {at}"), place(at));
            made.devices.add(device, &name, &[address]).unwrap();
            made.devices.know(device, &[Made::function(at)], "");
            let rights = Rights::ALL;
            made.chat(DevicesRequest::Allow { device, rights });
            made.input(Input::Connected { device, address });
        }
        made
    }

    fn function(at: usize) -> Function {
        output(["other light", "light"][at], PIN)
    }

    fn what(&self) -> Introduction {
        Introduction {
            asks: self.keys[ASKS],
            name: "lamp".into(),
            acts: self.keys[ACTS],
            function: "light".into(),
        }
    }

    fn chat(&mut self, request: DevicesRequest) {
        self.input(Input::Chat(request));
    }

    fn introduce(&mut self) {
        let introduction = self.what();
        self.chat(DevicesRequest::Introduce {
            id: 3,
            introduction,
        });
    }

    /// Until nothing happens any more by itself.
    fn input(&mut self, input: Input) {
        let mut waiting = self.devices.handle(input, self.now);
        let mut rounds = 0;
        loop {
            waiting.extend(self.devices.go_on_introducing(true, self.now));
            if waiting.is_empty() {
                return;
            }
            rounds += 1;
            assert!(rounds < 50, "it never ends");
            for output in core::mem::take(&mut waiting) {
                match output {
                    Output::Control { .. } => unreachable!("Automation wants nothing here"),
                    Output::Chat(event) => self.events.push(event),
                    Output::Disconnect(_)
                    | Output::HangUp(_)
                    | Output::Keys(_)
                    | Output::Leave { .. }
                    | Output::LeaveLater { .. }
                    | Output::Measured(_) => {}
                    Output::Send {
                        device,
                        number,
                        request,
                    } => {
                        let reply = Box::new(self.answer(device, &request));
                        self.asked.push(*request);
                        let input = Input::Reply {
                            device,
                            number,
                            reply,
                        };
                        waiting.extend(self.devices.handle(input, self.now));
                    }
                }
            }
        }
    }

    fn answer(&mut self, device: PublicKey, request: &Request) -> Reply {
        let refusal = self.refusals.iter().position(|(is_it, _)| is_it(request));
        if let Some(at) = refusal {
            return Reply::Refused(self.refusals.remove(at).1);
        }
        let is_about_neighbors = matches!(
            request,
            Request::Permit(_) | Request::Targets | Request::SetTarget(_)
        );
        if self.is_confused && is_about_neighbors {
            return Reply::Status(evolos_device::Status {
                desired: None,
                reported: false,
                stopped: None,
            });
        }
        let does = !self.lies;
        match request {
            Request::Permit(permit) if does => _ = self.permits.push(permit.clone()),
            Request::Forbid(permit) if does => self.permits.retain(|one| one != permit),
            Request::SetTarget(target) if does => _ = self.targets.push(target.clone()),
            Request::RemoveTarget(name) if does => self.targets.retain(|one| one.name != *name),
            _ => {}
        }
        match request {
            Request::Functions => {
                let at = usize::from(device == self.keys[ACTS]);
                Reply::Functions([Made::function(at)].into_iter().collect())
            }
            Request::Permits | Request::Permit(_) | Request::Forbid(_) => {
                Reply::Permits(self.permits.clone())
            }
            Request::Targets | Request::SetTarget(_) | Request::RemoveTarget(_) => {
                Reply::Targets(self.targets.clone())
            }
            _ => Reply::Refused(Refusal::NotUnderstood),
        }
    }

    fn pass(&mut self, seconds: u64) {
        let end = self.now + Duration::from_secs(seconds);
        while let Some(due) = self.devices.deadline().filter(|due| *due <= end) {
            assert!(due > self.now, "it never rests");
            self.now = due;
            self.input(Input::Nothing);
        }
        self.now = end;
    }

    fn has_told(&self, state: IntroductionState) -> bool {
        let introduction = self.what();
        let info = IntroductionInfo {
            introduction,
            state,
        };
        self.events.contains(&DevicesEvent::Introduced(info))
    }

    fn is_over(&self) -> bool {
        let ended = DevicesEvent::IntroductionEnded(self.what());
        self.events.contains(&ended)
    }

    fn problem(&self) -> Option<(Option<PublicKey>, DeviceProblem)> {
        self.events.iter().find_map(|event| match event {
            DevicesEvent::NotIntroduced {
                device, problem, ..
            } => Some((*device, problem.clone())),
            _ => None,
        })
    }

    fn is_done(&self) -> bool {
        self.events.contains(&DevicesEvent::Done { id: 3 })
    }
}

const PERMIT: Silence = |request| matches!(request, Request::Permit(_));
const FORBID: Silence = |request| matches!(request, Request::Forbid(_));
const SET_TARGET: Silence = |request| matches!(request, Request::SetTarget(_));
const REMOVE_TARGET: Silence = |request| matches!(request, Request::RemoveTarget(_));

#[test]
fn a_device_that_obeys_another_manager_is_asked_twice() {
    for step in [PERMIT, SET_TARGET] {
        for count in [1, 2] {
            let mut made = Made::new();
            let refusal = Refusal::NotLeading { number: 7 };
            made.refusals = vec![(step, refusal.clone()); count];
            made.introduce();
            assert_eq!(made.asked.iter().filter(|it| step(it)).count(), 2);
            assert_eq!(made.is_done(), count == 1);
            if count == 2 {
                let problem = made.problem().unwrap().1;
                assert_eq!(problem, DeviceProblem::Refused(refusal));
                assert!(made.is_over());
                assert!(made.permits.is_empty() && made.targets.is_empty());
            }
        }
    }
}

#[test]
fn a_device_that_cannot_save_it_is_asked_again_later() {
    let not_saved = || DeviceProblem::Refused(Refusal::NotSaved);
    let mut made = Made::new();
    // The target does not work, and to take the permit back does not either.
    made.refusals = vec![
        (SET_TARGET, Refusal::NotSaved),
        (FORBID, Refusal::NotSaved),
        (FORBID, Refusal::NotSaved),
    ];
    made.introduce();
    let asks = Some(made.keys[ASKS]);
    assert_eq!(made.problem(), Some((asks, not_saved())));
    assert!(made.has_told(ending(false, true)) && !made.is_over());
    assert_eq!(made.permits.len(), 1);
    made.pass(10);
    assert!(made.is_over() && made.permits.is_empty());

    // The same at the end.
    made.events.clear();
    made.introduce();
    assert!(made.is_done());
    made.refusals = vec![(REMOVE_TARGET, Refusal::NotSaved); 3];
    let introduction = made.what();
    made.chat(DevicesRequest::EndIntroduction {
        id: 4,
        introduction,
    });
    assert!(made.has_told(ending(true, false)) && !made.is_over());
    made.pass(20);
    assert!(made.is_over() && made.targets.is_empty());
}

/// The firmware itself never does this.
#[test]
fn a_device_that_lies_is_not_asked_for_ever() {
    let mut made = Made::new();
    made.lies = true;
    made.introduce();
    let acts = Some(made.keys[ACTS]);
    assert_eq!(made.problem(), Some((acts, DeviceProblem::Nonsense)));
    let mut made = Made::new();
    made.is_confused = true;
    made.introduce();
    let problem = made.problem().map(|(_, problem)| problem);
    assert_eq!(problem, Some(DeviceProblem::Nonsense));
    // It says that it still has what it should forget.
    let mut made = Made::new();
    made.introduce();
    assert!(made.is_done());
    made.lies = true;
    made.asked.clear();
    let introduction = made.what();
    made.chat(DevicesRequest::EndIntroduction {
        id: 4,
        introduction,
    });
    assert!(made.asked.len() < 5);
    made.pass(3600);
    assert!(!made.is_over());
    let count = made.asked.len();
    assert!(count < 250, "{count} questions in an hour");
}

/// What the consent for "Set up again" has to say: the rule is still there, so
/// the output is switched as soon as a person agrees. This one works as it
/// should. The text in views/devices does not say it.
#[test]
fn what_is_repaired_can_switch_at_once() {
    let (mut home, what) = Home::introduced();
    home.rule_wants_light("lamp");
    let permit = home.permits(ACTS)[0].clone();
    home.things[ACTS].0.over_cable(Request::Forbid(permit));
    home.move_thing(ACTS, None);
    home.move_thing(ACTS, Some(place(ACTS)));
    home.pass(20);
    assert_eq!(home.states(0), [LOST]);
    home.run_rules();
    assert!(!home.has_light(), "without the permit");
    assert_eq!(home.introduce(&what), Ok(()));
    // Nobody writes a new rule.
    home.run_rules();
    assert!(home.has_light());
}

/// What the consent has to say, too: once the other device has switched the
/// output, its own rule rests, and it still does after the end. This is how it
/// should work. The text in views/devices does not say it.
#[test]
fn another_device_stops_the_own_rule() {
    let (mut home, what) = Home::introduced();
    home.things[ACTS].0.over_cable(Request::SetRule(Rule {
        output: "light".try_into().unwrap(),
        runs: true,
        when: When::Repeat {
            on: 60_000,
            off: 100,
        },
        longest: None,
    }));
    home.things[ACTS].0.node.run();
    assert!(home.has_light(), "its own rule");
    let off = Request::Switch {
        name: "light".try_into().unwrap(),
        on: false,
    };
    assert_eq!(home.call(ASKS, ACTS, off), Some(Reply::State { on: false }));
    assert!(home.end(&what));
    home.pass(5);
    assert_eq!(home.there(), (0, 0));
    home.things[ACTS].0.node.run();
    assert!(!home.has_light(), "the rule does not go on by itself");
}

/// A device that was taken over has several addresses, hangs up all the time and
/// names another one each time. The other device writes each new target to its
/// memory, twice, and that wears out after about 100,000 times.
#[test]
fn a_device_that_always_moves_does_not_wear_out_the_other_one() {
    let (mut home, _) = Home::introduced();
    let key = home.thing_key(ACTS);
    let (mut writes, mut last) = (0, home.targets(ASKS));
    const ROUNDS: u64 = 300;
    for round in 0..ROUNDS {
        let said = if round % 2 == 0 {
            "192.168.1.50"
        } else {
            "192.168.1.51"
        };
        // It is reached at all of its addresses.
        let known = home.pcs[0].center.devices.addresses(key);
        let next = known[1 % known.len()];
        home.join_wifi(ACTS, &[said]);
        home.move_thing(ACTS, Some(next));
        home.pass(2);
        let now = home.targets(ASKS);
        writes += u32::from(now != last);
        last = now;
    }
    assert!(writes <= 20, "{writes} times in {} seconds", 2 * ROUNDS);
}

/// EvolOS itself connects to devices only at home, whatever they say.
#[test]
fn no_device_is_sent_into_the_internet() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    let real = home.things[ACTS].1;
    home.join_wifi(ACTS, &["203.0.113.5"]);
    home.move_thing(ACTS, Some(real));
    home.pass(60);
    let _ = home.introduce(&what);
    home.pass(5);
    for target in home.targets(ASKS) {
        let place = target.ipv4;
        assert!(place.is_none_or(|it| it.is_private()), "{place:?}");
    }
}

impl Home {
    /// The device says that it is here now, and EvolOS reaches it there.
    fn moves(&mut self, thing: usize, last: u8) {
        self.join_wifi(thing, &[&format!("192.168.1.{last}")]);
        let (key, to) = (self.thing_key(thing), self.things[thing].1);
        self.pcs[0].center.devices.with(key, |device| {
            device.reached_at(to);
            crate::device::Outcome::default()
        });
    }

    /// Until the first device looks for this one there, at most so many seconds.
    fn seconds_until(&mut self, target: usize, last: u8, most: u64) -> u64 {
        for waited in 0..most {
            if self.targets(ASKS)[target].ipv4 == Some([192, 168, 1, last].into()) {
                return waited;
            }
            self.pass(1);
        }
        most
    }
}

#[test]
fn the_pause_between_new_addresses_grows_and_shrinks_again() {
    const MOST: u64 = 2 * 60 * 60;
    let (mut home, _) = Home::introduced();
    let mut last = 100;
    let mut next = |home: &mut Home| {
        last += 1;
        home.moves(ACTS, last);
        home.seconds_until(0, last, MOST)
    };
    assert!(next(&mut home) < 20, "the first one is needed at once");
    for minutes in [1, 2, 4, 8, 16, 32, 60, 60] {
        let waited = next(&mut home);
        let expected = minutes * 60;
        assert!(waited.abs_diff(expected) < 20, "{waited} of {expected}");
    }
    // Whoever moves only now and then never waits, however long the pause is.
    for hours in [3, 25] {
        home.now += Duration::from_secs(hours * 60 * 60);
        // All lines ended in this leap.
        home.pass(120);
        // EvolOS tries the old addresses before it finds the device.
        assert!(next(&mut home) < 60, "after {hours} hours");
    }
    let waited = next(&mut home);
    assert!(waited.abs_diff(60) < 20, "{waited}");
}

#[test]
fn one_that_always_moves_does_not_hold_up_the_others() {
    const HONEST: usize = 2;
    let mut home = Home::with_things(3, true);
    for (name, acts) in [("lamp", ACTS), ("fan", HONEST)] {
        let what = home.what(ASKS, name, acts);
        assert_eq!(home.introduce(&what), Ok(()));
    }
    home.moves(ACTS, 101);
    assert!(home.seconds_until(0, 101, 60) < 20);
    home.moves(ACTS, 102);
    home.pass(20);
    assert!(home.rests(), "a pause costs nothing");
    home.moves(HONEST, 200);
    assert!(home.seconds_until(1, 200, 60) < 20);
    assert_eq!(home.targets(ASKS)[0].ipv4, Some([192, 168, 1, 101].into()));
}

#[test]
fn a_new_address_that_got_lost_is_sent_again_soon() {
    let (mut home, _) = Home::introduced();
    home.things[ASKS].0.is_silent = |request| matches!(request, Request::SetTarget(_));
    home.moves(ACTS, 101);
    assert!(home.seconds_until(0, 101, 60) < 20);
    // As if the device had not written it down either.
    home.target_by_cable(ASKS, "lamp", home.thing_key(ACTS));
    home.things[ASKS].0.is_silent = |_| false;
    assert!(home.seconds_until(0, 101, 60) < 20);
}

#[test]
fn a_device_gets_the_address_that_worked() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    let real = home.things[ACTS].1;
    // The first ones belong to somebody else.
    home.join_wifi(ACTS, &["203.0.113.5", "192.168.1.1", "192.168.1.41"]);
    home.move_thing(ACTS, Some(real));
    home.pass(60);
    assert_eq!(home.introduce(&what), Ok(()));
    assert_eq!(home.targets(ASKS)[0].ipv4, Some([192, 168, 1, 41].into()));
    // It only names one in the internet, so the last one stays.
    home.join_wifi(ACTS, &["203.0.113.5"]);
    home.move_thing(ACTS, Some(real));
    home.pass(60);
    assert_eq!(home.targets(ASKS)[0].ipv4, Some([192, 168, 1, 41].into()));
    assert_eq!(home.states(0), [KNOWN]);
}

/// An older EvolOS can have sent it.
#[test]
fn an_address_in_the_internet_is_replaced() {
    let (mut home, _) = Home::introduced();
    let real = home.things[ACTS].1;
    home.join_wifi(ACTS, &["203.0.113.5", "192.168.1.41"]);
    home.move_thing(ACTS, Some(real));
    let mut target = home.targets(ASKS).remove(0);
    target.ipv4 = Some([203, 0, 113, 5].into());
    home.things[ASKS].0.over_cable(Request::SetTarget(target));
    // The first device is asked again after a new connection.
    home.move_thing(ASKS, Some(place(ASKS)));
    assert!(home.seconds_until(0, 41, 60) < 20);
}

#[test]
fn without_an_address_at_home_nothing_stays_behind() {
    let mut home = Home::with_things(2, true);
    let what = home.what(ASKS, "lamp", ACTS);
    let real = home.things[ACTS].1;
    home.join_wifi(ACTS, &["203.0.113.5"]);
    home.move_thing(ACTS, Some(real));
    home.pass(60);
    let acts = Some(home.thing_key(ACTS));
    let unreachable = Err((acts, DeviceProblem::Unreachable));
    assert_eq!(home.introduce(&what), unreachable);
    home.pass(5);
    assert_eq!(home.there(), (0, 0));
    assert_eq!(home.states(0), []);
}
