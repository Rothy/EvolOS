//! Device management against an Automation that is slow, broken or taken over,
//! with the code of real devices at the other end.

mod rules;
mod sensors;

use std::{collections::BTreeMap, time::Duration};

use evolos_device::{Function, Functions, Kind, MAX_FUNCTIONS, PublicKey, Pull, Request, Rights};
use evolos_protocol::{
    ControlEvent, ControlProblem, ControlRequest, DeviceThing, DevicesEvent, DevicesRequest, Harm,
    MAX_DEVICES, MAX_WISHES, NetDevice, Question, Said, Saving, ThingId, ThingKind, read_tags,
};
use evolos_unit::Part;

use crate::{
    Center, Effect,
    center_tests::Home,
    device::things::owner,
    lines::MOST_LINES,
    managers_tests, retry_after,
    tests::{load, output},
};

const LIGHT: &str = "light";
const PIN: u8 = 8;

fn input(name: &str) -> Function {
    Function {
        name: name.try_into().unwrap(),
        pin: 9,
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    }
}

fn bus() -> Function {
    Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    }
}

fn hear(center: &mut Center) -> Vec<ControlEvent> {
    std::iter::from_fn(|| center.next_control()).collect()
}

fn things(events: &[ControlEvent]) -> Vec<&DeviceThing> {
    let things = events.iter().filter_map(|event| match event {
        ControlEvent::Thing(thing) => Some(thing),
        _ => None,
    });
    things.collect()
}

/// What a new Automation hears if there is nothing that it has to remember.
fn begin() -> [ControlEvent; 2] {
    let nothing = ControlEvent::State {
        data: Vec::new(),
        last: true,
    };
    [ControlEvent::Active(true), nothing]
}

fn named(events: &[ControlEvent]) -> Vec<&NetDevice> {
    let named = events.iter().filter_map(|event| match event {
        ControlEvent::Device(device) => Some(device),
        _ => None,
    });
    named.collect()
}

/// What only answers a wish.
fn answers(events: &[ControlEvent]) -> Vec<ControlEvent> {
    let is_answer = |event: &&ControlEvent| {
        matches!(
            event,
            ControlEvent::Waiting { .. }
                | ControlEvent::Switched { .. }
                | ControlEvent::Ruled { .. }
                | ControlEvent::Failed { .. }
        )
    };
    events.iter().filter(is_answer).cloned().collect()
}

fn failed(id: u32, problem: ControlProblem) -> ControlEvent {
    ControlEvent::Failed { id, problem }
}

impl Home {
    /// Devices with a harmless light, and an Automation that knows all of them.
    fn with_control(count: usize) -> Home {
        let mut home = Home::new(count);
        home.seconds(1);
        home.accept_all();
        home.connect_control();
        hear(&mut home.center);
        home.events.clear();
        home
    }

    /// As before, but the lights can do harm.
    fn with_harm(count: usize) -> Home {
        let mut home = Home::with_control(count);
        for number in 0..count {
            home.say(number, "a heater", Harm::Possible);
        }
        hear(&mut home.center);
        home.events.clear();
        home
    }

    fn connect_control(&mut self) {
        let effects = self.center.control_connected();
        self.follow(effects);
    }

    fn lose_control(&mut self) {
        let effects = self.center.control_lost();
        self.follow(effects);
    }

    fn key(&self, number: usize) -> PublicKey {
        self.things[number].device.key()
    }

    fn light(&self, number: usize) -> ThingId {
        ThingId {
            owner: owner(&self.key(number)),
            name: LIGHT.into(),
        }
    }

    /// As its page shows it.
    fn named(&self, number: usize) -> ControlEvent {
        let key = self.key(number);
        let mut all = self.center.devices.all.iter();
        let device = all.find(|device| device.key == key).unwrap();
        ControlEvent::Device(NetDevice {
            owner: owner(&key),
            name: device.name.clone(),
            tags: device.tags().into(),
        })
    }

    fn has_bus(&self, number: usize, is_accepted: bool) -> ControlEvent {
        let owner = owner(&self.key(number));
        ControlEvent::Bus { owner, is_accepted }
    }

    fn wish(&mut self, id: u32, thing: ThingId, on: bool) {
        let request = ControlRequest::Switch { id, thing, on };
        let effects = self.center.control(request, self.now);
        self.follow(effects);
    }

    fn wish_light(&mut self, id: u32, number: usize, on: bool) -> Vec<ControlEvent> {
        self.wish(id, self.light(number), on);
        self.hear_answers()
    }

    fn hear_answers(&mut self) -> Vec<ControlEvent> {
        answers(&hear(&mut self.center))
    }

    fn say(&mut self, number: usize, about: &str, harm: Harm) {
        self.chat(DevicesRequest::Say {
            device: self.key(number),
            function: LIGHT.into(),
            said: Said {
                about: about.into(),
                harm,
            },
        });
    }

    fn allow(&mut self, number: usize, rights: Rights) {
        let device = self.key(number);
        self.chat(DevicesRequest::Allow { device, rights });
    }

    fn answer(&mut self, number: u32, agreed: bool) {
        self.chat(DevicesRequest::Answer { number, agreed });
    }

    /// All questions that the chat heard of, since the last time.
    fn questions(&mut self) -> Vec<Option<Question>> {
        let events = self
            .events
            .extract_if(.., |event| matches!(event, DevicesEvent::Question(_)));
        let questions = events.map(|event| match event {
            DevicesEvent::Question(question) => question,
            _ => unreachable!(),
        });
        questions.collect()
    }

    /// Wants something that needs a person. Returns the number of the question.
    fn is_asked(&mut self, id: u32, number: usize) -> u32 {
        let answers = self.wish_light(id, number, true);
        assert_eq!(answers, [ControlEvent::Waiting { id }]);
        let questions = self.questions();
        let [Some(question)] = &questions[..] else {
            panic!("{questions:?}");
        };
        assert_eq!(question.device, self.key(number));
        assert_eq!(question.thing, self.light(number));
        assert_eq!((&*question.function, question.on), (LIGHT, true));
        question.number
    }

    /// The question was taken back, and the wish ended like this.
    fn assert_ended(&mut self, id: u32, question: u32, problem: ControlProblem) {
        assert_eq!(self.questions(), [None]);
        assert_eq!(self.hear_answers(), [failed(id, problem)]);
        self.answer(question, true);
        self.seconds(10);
        assert!(!self.is_on(0), "a late answer switches nothing");
        assert_eq!(self.questions(), []);
        assert_eq!(self.hear_answers(), []);
    }
}

#[test]
fn nothing_is_told_before_the_list_was_read() {
    let mut center = Center::new(evolos_fake_device::random);
    center.control_connected();
    center.go_on(Duration::from_secs(1));
    assert!(!center.hears_control());
    assert_eq!(hear(&mut center), []);
    assert_eq!(center.loaded(&[], true), Ok(true));
    center.go_on(Duration::from_secs(2));
    assert_eq!(hear(&mut center), [], "it could run on another EvolOS");
    assert!(!center.hears_control());
    // The stick has no such file, or it is broken.
    center.automation_saved(Saving::Fails);
    let events = hear(&mut center);
    let all = [ControlEvent::Active(true), ControlEvent::Complete];
    assert_eq!(events, all, "nobody knows that nothing was saved");
    assert!(center.hears_control());
    assert_eq!(hear(&mut center), []);
}

#[test]
fn a_list_that_cannot_be_read_tells_nothing() {
    let mut center = Center::new(evolos_fake_device::random);
    center.control_connected();
    assert!(center.loaded(&[0xFF; 40], true).is_err());
    center.automation_saved(Saving::Fails);
    assert_eq!(hear(&mut center), []);
    assert!(!center.hears_control());
}

#[test]
fn automation_gets_what_a_person_accepted() {
    let mut home = Home::new(1);
    let functions = vec![output(LIGHT, PIN), input("window"), bus()];
    let described = Functions::from_slice(&functions).unwrap();
    home.things[0]
        .device
        .over_cable(Request::Describe(described));
    home.seconds(1);
    home.connect_control();
    let events = hear(&mut home.center);
    let [first, second] = begin();
    let all = [first, second, home.named(0), ControlEvent::Complete];
    assert_eq!(events, all, "the device is known without its functions");

    let device = home.key(0);
    home.chat(DevicesRequest::Accept { device, functions });
    home.say(0, "the lamp at the gate", Harm::Harmless);
    let tags = read_tags("important, room: Garden").unwrap();
    home.chat(DevicesRequest::Tag { device, tags });
    let events = hear(&mut home.center);
    let light = DeviceThing {
        measured: None,
        id: home.light(0),
        kind: ThingKind::Output,
        about: "the lamp at the gate".into(),
        harm: Harm::Harmless,
        device: "Device 0".into(),
        room: Some("Garden".into()),
        on: Some(false),
        is_reached: true,
        may_switch: true,
    };
    let window = DeviceThing {
        id: ThingId {
            name: "window".into(),
            ..light.id.clone()
        },
        kind: ThingKind::Contact,
        about: String::new(),
        harm: Harm::Unknown,
        may_switch: false,
        ..light.clone()
    };
    let nothing_by_itself = ControlEvent::Rule {
        output: light.id.clone(),
        rule: None,
        waits: false,
    };
    assert_eq!(
        events,
        [
            home.named(0),
            nothing_by_itself,
            ControlEvent::Thing(light),
            ControlEvent::Thing(window),
            home.has_bus(0, true)
        ],
        "a bus is no thing"
    );
}

#[test]
fn only_what_is_new_is_told() {
    let mut home = Home::with_control(3);
    home.seconds(60);
    assert_eq!(hear(&mut home.center), []);
    let _ = home.infos();
    assert_eq!(hear(&mut home.center), [], "a new chat changes nothing");

    home.say(1, "one", Harm::Harmless);
    home.say(1, "two", Harm::Harmless);
    let events = hear(&mut home.center);
    let [ControlEvent::Thing(thing)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!((&thing.id, &*thing.about), (&home.light(1), "two"));

    home.pull_out(2);
    let events = hear(&mut home.center);
    let [thing] = things(&events)[..] else {
        panic!("{events:?}");
    };
    assert_eq!((thing.is_reached, thing.on), (false, None));
    assert_eq!(thing.id, home.light(2));

    let device = home.key(0);
    let light = home.light(0);
    home.chat(DevicesRequest::Remove { device });
    let gone = ControlEvent::DeviceGone(light.owner);
    assert_eq!(hear(&mut home.center), [ControlEvent::Gone(light), gone]);
}

#[test]
fn a_function_that_is_not_there_any_more_is_gone() {
    let mut home = Home::with_control(1);
    let functions = vec![output("lamp", PIN)];
    let described = Functions::from_slice(&functions).unwrap();
    home.things[0]
        .device
        .over_cable(Request::Describe(described));
    home.seconds(15);
    let events = hear(&mut home.center);
    let last = things(&events).pop().unwrap();
    assert_eq!((&last.id, last.may_switch), (&home.light(0), false));
    let answers = home.wish_light(1, 0, true);
    assert_eq!(answers, [failed(1, ControlProblem::NotAllowed)]);

    let device = home.key(0);
    home.chat(DevicesRequest::Accept { device, functions });
    let events = hear(&mut home.center);
    assert_eq!(events[0], ControlEvent::Gone(home.light(0)));
    assert_eq!(things(&events).last().unwrap().id.name, "lamp");
    let answers = home.wish_light(2, 0, true);
    assert_eq!(answers, [failed(2, ControlProblem::Unknown)]);
}

#[test]
fn a_harmless_light_is_switched_without_a_question() {
    let mut home = Home::with_control(2);
    home.wish(5, home.light(1), true);
    assert!(home.is_on(1) && !home.is_on(0));
    let events = hear(&mut home.center);
    let [ControlEvent::Thing(thing), switched] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!((&thing.id, thing.on), (&home.light(1), Some(true)));
    assert_eq!(*switched, ControlEvent::Switched { id: 5, on: true });
    assert_eq!(home.questions(), []);
}

#[test]
fn the_same_number_never_confuses_the_chat_and_automation() {
    let mut home = Home::with_control(2);
    let answers = home.wish_light(7, 0, true);
    assert_eq!(answers, [ControlEvent::Switched { id: 7, on: true }]);
    assert_eq!(home.outcome(), None, "the chat asked for nothing");

    let device = home.key(1);
    home.chat(DevicesRequest::Switch {
        id: 7,
        device,
        function: LIGHT.into(),
        on: true,
        agreed: true,
    });
    let state = DevicesEvent::State { id: 7, on: true };
    assert_eq!(home.outcome(), Some(&state));
    let events = hear(&mut home.center);
    assert_eq!(answers_of(&events), 0);
    assert_eq!(things(&events)[0].on, Some(true), "it sees the new state");
}

fn answers_of(events: &[ControlEvent]) -> usize {
    answers(events).len()
}

#[test]
fn a_person_comes_before_automation() {
    let mut home = Home::with_control(1);
    home.pull_out(0);
    home.wish(1, home.light(0), true);
    let device = home.key(0);
    home.chat(DevicesRequest::Switch {
        id: 2,
        device,
        function: LIGHT.into(),
        on: false,
        agreed: true,
    });
    home.things[0].is_on = true;
    home.seconds(5);
    assert!(home.is_on(0), "the wish of Automation came last");
    assert_eq!(
        home.hear_answers(),
        [ControlEvent::Switched { id: 1, on: true }]
    );
    let state = DevicesEvent::State { id: 2, on: false };
    assert_eq!(home.outcome(), Some(&state));
}

#[test]
fn what_can_do_harm_waits_for_a_person() {
    for harm in [Harm::Possible, Harm::Unknown] {
        let mut home = Home::with_control(1);
        home.say(0, "", harm);
        let question = home.is_asked(3, 0);
        assert!(!home.is_on(0));
        // An answer to something else is none.
        for wrong in [0, question.wrapping_add(1), u32::MAX] {
            home.answer(wrong, true);
        }
        assert!(!home.is_on(0));
        assert_eq!(home.questions(), []);

        home.answer(question, true);
        assert!(home.is_on(0));
        assert_eq!(home.questions(), [None]);
        let answers = home.hear_answers();
        assert_eq!(answers, [ControlEvent::Switched { id: 3, on: true }]);

        // It was for this one time.
        let answers = home.wish_light(4, 0, false);
        assert_eq!(answers, [ControlEvent::Waiting { id: 4 }]);
        assert!(home.is_on(0));
    }
}

#[test]
fn a_person_says_no() {
    let mut home = Home::with_harm(1);
    let question = home.is_asked(3, 0);
    home.answer(question, false);
    home.assert_ended(3, question, ControlProblem::Declined);
    let next = home.is_asked(4, 0);
    assert_ne!(question, next);
}

#[test]
fn a_question_waits_for_one_minute() {
    let mut home = Home::with_harm(1);
    let question = home.is_asked(3, 0);
    home.seconds(59);
    assert_eq!(home.questions(), []);
    assert_eq!(home.hear_answers(), []);
    home.seconds(1);
    home.assert_ended(3, question, ControlProblem::Declined);
}

#[test]
fn a_question_that_makes_no_sense_any_more_is_taken_back() {
    type Case = (fn(&mut Home), ControlProblem);
    let cases: [Case; 8] = [
        (
            |home| {
                let device = home.key(0);
                home.chat(DevicesRequest::Remove { device });
            },
            ControlProblem::Unknown,
        ),
        (
            |home| {
                let functions = Functions::from_slice(&[output(LIGHT, PIN + 1)]).unwrap();
                let device = &mut home.things[0].device;
                device.over_cable(Request::Describe(functions));
                home.seconds(15);
            },
            ControlProblem::NotAllowed,
        ),
        (
            |home| {
                let control = false;
                home.allow(
                    0,
                    Rights {
                        control,
                        ..Rights::ALL
                    },
                );
            },
            ControlProblem::NotAllowed,
        ),
        (
            |home| {
                let observe = false;
                home.allow(
                    0,
                    Rights {
                        observe,
                        ..Rights::ALL
                    },
                );
            },
            ControlProblem::Declined,
        ),
        (
            |home| home.say(0, "a heater", Harm::Unknown),
            ControlProblem::Declined,
        ),
        // It would be allowed now, but nobody expects it to happen.
        (
            |home| home.say(0, "a heater", Harm::Harmless),
            ControlProblem::Declined,
        ),
        (
            |home| home.say(0, "a saw", Harm::Possible),
            ControlProblem::Declined,
        ),
        (
            |home| {
                home.center.devices.seat_mut().pause(true);
                home.seconds(1);
            },
            ControlProblem::Passive,
        ),
    ];
    for (change, problem) in cases {
        let mut home = Home::with_harm(1);
        let question = home.is_asked(3, 0);
        change(&mut home);
        home.assert_ended(3, question, problem);
    }
}

#[test]
fn a_question_ends_with_the_automation_that_wanted_it() {
    let ends: [fn(&mut Home); 2] = [Home::lose_control, Home::connect_control];
    for end in ends {
        let mut home = Home::with_harm(1);
        let question = home.is_asked(3, 0);
        end(&mut home);
        assert_eq!(home.questions(), [None]);
        home.answer(question, true);
        assert!(!home.is_on(0));
        home.connect_control();
        assert_eq!(home.hear_answers(), []);
        let next = home.is_asked(3, 0);
        assert_ne!(question, next, "an old answer never fits");
    }
}

#[test]
fn a_person_is_asked_one_question_at_a_time() {
    let mut home = Home::with_harm(3);
    let question = home.is_asked(1, 0);
    assert_eq!(
        home.wish_light(2, 1, true),
        [failed(2, ControlProblem::Busy)]
    );
    // Others go on meanwhile.
    home.say(2, "", Harm::Harmless);
    let answers = home.wish_light(3, 2, true);
    assert_eq!(answers, [ControlEvent::Switched { id: 3, on: true }]);
    assert_eq!(home.questions(), []);
    home.answer(question, false);
    home.questions();
    home.hear_answers();
    home.is_asked(4, 1);
}

#[test]
fn a_new_chat_gets_the_open_question_after_the_devices() {
    let mut home = Home::with_harm(2);
    let question = home.is_asked(1, 1);
    let effects = home.center.chat_connected(home.now);
    home.follow(effects);
    let Some(DevicesEvent::Question(Some(again))) = home.events.last() else {
        panic!("{:?}", home.events.last());
    };
    assert_eq!(again.number, question);
    assert_eq!(home.questions().len(), 1);
    home.answer(question, true);
    assert!(home.is_on(1));
    home.questions();
    let effects = home.center.chat_connected(home.now);
    home.follow(effects);
    assert_eq!(home.questions(), []);
}

#[test]
fn the_rules_count_again_after_the_yes() {
    let mut home = Home::with_harm(1);
    home.pull_out(0);
    let question = home.is_asked(1, 0);
    home.answer(question, true);
    assert_eq!(home.hear_answers(), [], "the device is away");
    let control = false;
    home.allow(
        0,
        Rights {
            control,
            ..Rights::ALL
        },
    );
    home.things[0].is_on = true;
    home.seconds(10);
    assert!(!home.is_on(0));
    assert_eq!(home.hear_answers(), [failed(1, ControlProblem::NotAllowed)]);
}

#[test]
fn a_person_is_asked_if_it_became_harmful_before_it_was_sent() {
    let mut home = Home::with_control(1);
    home.pull_out(0);
    assert_eq!(home.wish_light(1, 0, true), []);
    home.say(0, "a heater", Harm::Possible);
    home.things[0].is_on = true;
    home.seconds(5);
    assert!(!home.is_on(0));
    assert_eq!(home.hear_answers(), [ControlEvent::Waiting { id: 1 }]);
    let questions = home.questions();
    let [Some(question)] = &questions[..] else {
        panic!("{questions:?}");
    };
    home.answer(question.number, true);
    assert!(home.is_on(0));
}

#[test]
fn what_cannot_be_switched_says_why() {
    let mut home = Home::with_control(2);
    let functions = vec![output(LIGHT, PIN), input("window"), bus()];
    let described = Functions::from_slice(&functions).unwrap();
    home.things[0]
        .device
        .over_cable(Request::Describe(described));
    home.seconds(15);
    let device = home.key(0);
    home.chat(DevicesRequest::Accept { device, functions });
    hear(&mut home.center);
    let of = |owner: [u8; 16], name: &str| ThingId {
        owner,
        name: name.into(),
    };
    let first = home.light(0).owner;
    let long = "x".repeat(900);
    let cases = [
        (of(first, "window"), ControlProblem::NotAnOutput),
        (of(first, "sensors"), ControlProblem::Unknown),
        (of(first, "LIGHT"), ControlProblem::Unknown),
        (of(first, ""), ControlProblem::Unknown),
        (of(first, &long), ControlProblem::Unknown),
        (of([0; 16], LIGHT), ControlProblem::Unknown),
        (
            of(*home.key(0).0.first_chunk().unwrap(), LIGHT),
            ControlProblem::Unknown,
        ),
    ];
    for (id, (thing, problem)) in (0..).zip(cases) {
        home.wish(id, thing, true);
        assert_eq!(home.hear_answers(), [failed(id, problem)]);
    }
    assert!(!home.is_on(0));
    assert_eq!(home.questions(), []);

    let control = false;
    home.allow(
        1,
        Rights {
            control,
            ..Rights::ALL
        },
    );
    let events = hear(&mut home.center);
    assert!(!things(&events)[0].may_switch);
    let answers = home.wish_light(9, 1, true);
    assert_eq!(answers, [failed(9, ControlProblem::NotAllowed)]);
}

#[test]
fn without_the_right_to_observe_no_state_looks_measured() {
    let mut home = Home::with_control(1);
    let observe = false;
    home.allow(
        0,
        Rights {
            observe,
            ..Rights::ALL
        },
    );
    let events = hear(&mut home.center);
    assert_eq!(things(&events)[0].on, None);
    // The answer to a wish is measured, but nobody looks again later.
    home.wish(1, home.light(0), true);
    assert!(home.is_on(0));
    let events = hear(&mut home.center);
    assert_eq!(events, [ControlEvent::Switched { id: 1, on: true }]);
}

#[test]
fn a_flood_of_wishes_is_refused_and_waits_for_its_answers() {
    let mut home = Home::with_control(MAX_WISHES + 1);
    for thing in &mut home.things {
        thing.device.is_silent = |request| matches!(request, Request::Switch { .. });
    }
    for number in 0..MAX_WISHES {
        assert!(home.center.hears_control());
        home.wish(number as u32, home.light(number), true);
    }
    assert!(home.center.hears_control());
    home.wish(77, home.light(MAX_WISHES), true);
    assert!(!home.center.hears_control(), "the answer comes first");
    assert_eq!(home.hear_answers(), [failed(77, ControlProblem::Busy)]);
    assert!(!home.is_on(MAX_WISHES));

    // The chat does not notice.
    home.things[MAX_WISHES].device.is_silent = |_| false;
    home.switch(MAX_WISHES, true);
    assert!(home.is_on(MAX_WISHES));

    home.seconds(10);
    let mut answers = home.hear_answers();
    answers.sort_by_key(|answer| match answer {
        ControlEvent::Failed { id, .. } => *id,
        other => panic!("{other:?}"),
    });
    let all = (0..MAX_WISHES as u32).map(|id| failed(id, ControlProblem::Unconfirmed));
    assert_eq!(answers, all.collect::<Vec<_>>());
    let answers = home.wish_light(78, MAX_WISHES, false);
    assert_eq!(answers, [ControlEvent::Switched { id: 78, on: false }]);
}

/// Each wish is one more request, but the device has answered to none of them.
#[test]
fn a_device_that_got_silent_does_not_look_connected_because_of_wishes() {
    let mut home = Home::with_control(1);
    home.things[0].device.is_silent = |_| true;
    for id in 0..15 {
        home.wish(id, home.light(0), true);
        home.seconds(1);
        home.hear_answers();
    }
    let is_lost =
        |event: &DevicesEvent| matches!(event, DevicesEvent::Device(info) if !info.is_connected);
    assert!(home.events.iter().any(is_lost));
}

#[test]
fn a_device_that_is_away_is_unreachable() {
    let mut home = Home::with_control(1);
    home.pull_out(0);
    hear(&mut home.center);
    assert_eq!(home.wish_light(1, 0, true), []);
    home.seconds(10);
    assert_eq!(
        home.hear_answers(),
        [failed(1, ControlProblem::Unreachable)]
    );
    home.things[0].is_on = true;
    home.seconds(30);
    assert!(!home.is_on(0), "it does not happen later");
}

#[test]
fn what_was_not_sent_ends_with_automation() {
    let mut home = Home::with_control(1);
    home.pull_out(0);
    home.wish(1, home.light(0), true);
    home.lose_control();
    home.things[0].is_on = true;
    home.seconds(8);
    assert!(home.infos()[0].is_connected);
    assert!(!home.is_on(0));

    // The device has this one, and only its answer is late.
    home.connect_control();
    hear(&mut home.center);
    home.things[0].device.is_silent = |request| matches!(request, Request::Switch { .. });
    home.wish(1, home.light(0), true);
    assert!(home.is_on(0));
    home.connect_control();
    home.things[0].device.is_silent = |_| false;
    home.seconds(30);
    let events = hear(&mut home.center);
    assert_eq!(answers_of(&events), 0, "nobody here asked");
    assert_eq!(things(&events).last().unwrap().on, Some(true));
    let answers = home.wish_light(1, 0, false);
    assert_eq!(answers, [ControlEvent::Switched { id: 1, on: false }]);
}

/// The first request after a while is the question for the functions.
#[test]
fn automation_can_go_while_the_device_says_what_it_can() {
    let mut home = Home::with_control(1);
    home.things[0].device.is_silent = |request| matches!(request, Request::Functions);
    home.wish(1, home.light(0), true);
    assert!(!home.is_on(0));
    home.lose_control();
    home.things[0].device.is_silent = |_| false;
    home.seconds(60);
    assert!(!home.is_on(0));
    assert!(home.infos()[0].is_connected);
    home.switch(0, true);
    assert!(home.is_on(0));
}

#[test]
fn wishes_change_nothing_in_the_saved_list() {
    let mut home = Home::with_harm(1);
    while home.center.next_save().is_some() {}
    let before = home.center.devices.save();
    let question = home.is_asked(1, 0);
    home.answer(question, true);
    home.seconds(1);
    assert!(home.is_on(0));
    assert_eq!(home.center.devices.save(), before);
}

#[test]
fn a_new_automation_gets_everything_once() {
    let mut home = Home::with_control(3);
    home.wish(1, home.light(0), true);
    for _ in 0..3 {
        // The answers of the old one are gone.
        home.connect_control();
        assert_eq!(home.center.next_control(), Some(ControlEvent::Active(true)));
        let events = hear(&mut home.center);
        assert_eq!(events[0], begin()[1]);
        assert_eq!((things(&events).len(), named(&events).len()), (3, 3));
        // And for each light, what its device does by itself.
        assert_eq!(events.len(), 11);
        assert_eq!(events[10], ControlEvent::Complete);
    }
    home.lose_control();
    assert_eq!(hear(&mut home.center), []);
    assert!(!home.center.hears_control());
}

/// The most devices with the most functions, and names as long as they can be.
pub(crate) fn full_center() -> Center {
    let mut center = Center::new(evolos_fake_device::random);
    load(&mut center, &[], &[]);
    let functions: Vec<Function> = (0..MAX_FUNCTIONS as u8)
        .map(|at| output(&format!("{at:02}{}", "x".repeat(22)), at))
        .collect();
    for at in 0..MAX_DEVICES {
        let key = managers_tests::device(at);
        let name = format!("{at:03}{}", "y".repeat(21));
        center.devices.add(key, &name, &[]).unwrap();
        center.devices.know(key, &functions, &"z".repeat(40));
    }
    center
}

#[test]
fn hundreds_of_devices_arrive_one_after_the_other() {
    let mut center = full_center();
    center.control_connected();
    let events = hear(&mut center);
    let most = MAX_DEVICES * MAX_FUNCTIONS;
    assert_eq!(events.len(), 2 + most + MAX_DEVICES + 1);
    assert_eq!(events[..2], begin());
    assert_eq!(events.last(), Some(&ControlEvent::Complete));
    let owners: std::collections::BTreeSet<_> = named(&events)
        .into_iter()
        .map(|device| device.owner)
        .collect();
    assert_eq!(owners.len(), MAX_DEVICES);
    let ids: std::collections::BTreeSet<_> =
        things(&events).into_iter().map(|thing| &thing.id).collect();
    assert_eq!(ids.len(), most);
}

#[test]
fn an_automation_that_does_not_read_gets_only_the_newest() {
    let mut center = full_center();
    center.control_connected();
    let first = center.next_control();
    assert_eq!(first, Some(ControlEvent::Active(true)));
    let now = Duration::from_secs(1);
    let key = managers_tests::device(7);
    for round in 0..50 {
        for at in 0..MAX_DEVICES {
            let device = managers_tests::device(at);
            let tags = read_tags(&format!("Room: {round}")).unwrap();
            center.chat(DevicesRequest::Tag { device, tags }, now);
        }
    }
    let device = key;
    center.chat(DevicesRequest::Remove { device }, now);
    let events = hear(&mut center);
    let left = MAX_DEVICES - 1;
    assert_eq!(events.len(), 1 + left * (1 + MAX_FUNCTIONS) + 1);
    let newest = read_tags("Room: 49").unwrap();
    assert_eq!(named(&events).len(), left);
    assert!(named(&events).iter().all(|device| device.tags == newest));
    let mut rooms = things(&events).into_iter().map(|thing| &thing.room);
    assert!(rooms.all(|room| room.as_deref() == Some("49")));
}

#[test]
fn an_answer_does_not_wait_for_all_things() {
    let mut home = Home::with_control(6);
    home.connect_control();
    home.wish(1, home.light(3), true);
    let mut before = 0;
    let last = loop {
        match home.center.next_control().expect("an answer") {
            ControlEvent::Thing(thing) => {
                before += 1;
                assert_eq!(thing.id, home.light(3));
                assert_eq!(thing.on, Some(true));
            }
            ControlEvent::Device(device) => {
                assert_eq!(device.owner, home.light(3).owner);
            }
            ControlEvent::Rule { output, .. } => assert_eq!(output, home.light(3)),
            ControlEvent::Active(true) | ControlEvent::State { .. } => {}
            other => break other,
        }
    };
    assert_eq!(
        (last, before),
        (ControlEvent::Switched { id: 1, on: true }, 1)
    );
    assert_eq!(things(&hear(&mut home.center)).len(), 5);
}

#[test]
fn a_passive_manager_shows_its_things_without_states() {
    let mut home = managers_tests::Home::with_unit(2, 3);
    for at in 0..3 {
        let key = managers_tests::device(at);
        let devices = &mut home.pcs[0].center.devices;
        devices.know(key, &[output(LIGHT, PIN)], "");
        let device = devices.all.iter_mut().find(|device| device.key == key);
        device.unwrap().rights = Rights::ALL;
    }
    home.pcs[1].center.control_connected();
    let [first, second] = begin();
    let alone = [first, second, ControlEvent::Complete];
    assert_eq!(hear(&mut home.pcs[1].center), alone);
    home.join(1, "Kitchen");
    let events = hear(&mut home.pcs[1].center);
    assert_eq!(events[0], ControlEvent::Active(false));
    let all = things(&events);
    assert_eq!(named(&events).len(), 3);
    assert_eq!((all.len(), events.len()), (3, 7));
    for thing in &all {
        assert_eq!(
            (thing.on, thing.is_reached, thing.may_switch),
            (None, false, false)
        );
    }

    let thing = all[0].id.clone();
    let wish = |id| ControlRequest::Switch {
        id,
        thing: thing.clone(),
        on: true,
    };
    let now = home.now;
    let effects = home.pcs[1].center.control(wish(1), now);
    assert_eq!(effects, []);
    let answers = hear(&mut home.pcs[1].center);
    assert_eq!(answers, [failed(1, ControlProblem::Passive)]);

    // The active one takes a device away.
    let device = managers_tests::device(1);
    home.ask(0, DevicesRequest::Remove { device });
    home.pass(1);
    let gone = ControlEvent::Gone(ThingId {
        owner: owner(&device),
        name: LIGHT.into(),
    });
    assert_eq!(
        hear(&mut home.pcs[1].center),
        [gone, ControlEvent::DeviceGone(owner(&device))]
    );

    // Now this one is the active one.
    let kitchen = home.pcs[1].center.own_key().unwrap();
    home.ask(1, DevicesRequest::ChangeActive(kitchen));
    home.pass(5);
    let events = hear(&mut home.pcs[1].center);
    assert_eq!(events[..2], begin());
    assert!(things(&events).iter().all(|thing| thing.may_switch));
    assert_eq!((things(&events).len(), events.len()), (2, 4));

    // Leaving the unit takes all of them away.
    home.pcs[0].center.control_connected();
    hear(&mut home.pcs[0].center);
    home.ask(0, DevicesRequest::LeaveUnit);
    home.pass(1);
    let events = hear(&mut home.pcs[0].center);
    let gone = |event: &&ControlEvent| matches!(event, ControlEvent::Gone(_));
    assert_eq!(events.iter().filter(gone).count(), 2);
    assert_eq!(things(&events).len(), 0);
    assert!(events.contains(&ControlEvent::Active(true)));
}

#[test]
fn a_wish_ends_if_another_list_takes_its_place() {
    let mut home = Home::with_control(1);
    home.things[0].device.is_silent = |_| true;
    assert_eq!(home.wish_light(1, 0, true), []);
    let saved = home.center.devices.save();
    home.center.devices.load(&saved).unwrap();
    home.seconds(1);
    let answers = home.hear_answers();
    assert_eq!(answers, [failed(1, ControlProblem::Unconfirmed)]);
}

#[test]
fn the_owner_says_nothing_about_the_key_and_stays() {
    let key = PublicKey([7; 32]);
    let one = owner(&key);
    // Computed with another program. A new value would make all things look new.
    let expected = [
        54, 234, 18, 187, 120, 146, 196, 252, 116, 82, 217, 251, 14, 203, 14, 46,
    ];
    assert_eq!(one, expected);
    assert_ne!(one, owner(&PublicKey([8; 32])));
    assert!(
        !key.0
            .windows(4)
            .any(|part| one.windows(4).any(|other| part == other))
    );
}

#[test]
fn an_automation_that_never_reads_costs_less_and_less() {
    let mut waiting = Duration::ZERO;
    let mut tries = 0;
    while waiting < Duration::from_secs(3600) {
        waiting += retry_after(waiting);
        tries += 1;
    }
    assert!(tries < 3700, "{tries}");
    assert!(retry_after(Duration::from_millis(3)) < Duration::from_millis(2));
}

/// Numbers that look random and are the same in each run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        (self.0 >> 33) as usize % most
    }
}

/// Whatever happens in whatever order: each wish gets one end, nothing harmful
/// happens without a yes, and there is never a second question.
#[test]
fn nothing_breaks_the_rules() {
    let (mut switched, mut refused) = (0, 0);
    for seed in 0..40 {
        let mut home = Home::with_harm(3);
        let mut chance = Chance(seed);
        let mut open = BTreeMap::<u32, bool>::new();
        let mut question: Option<Question> = None;
        // What each light may be: the last thing that somebody agreed to.
        let mut may_be_on = [false; 3];
        for id in 0..300 {
            let number = chance.below(3);
            match chance.below(12) {
                0..4 if home.center.hears_control() => {
                    open.insert(id, false);
                    home.wish(id, home.light(number), true);
                }
                4 => {
                    if let Some(question) = &question {
                        let is_asked = |at: &usize| home.key(*at) == question.device;
                        let at = (0..3).find(is_asked).unwrap();
                        may_be_on[at] = true;
                        let number = question.number;
                        home.answer(number, true);
                    }
                }
                5 => home.answer(chance.below(200) as u32 + 100_000, true),
                6 => {
                    if let Some(question) = question.as_ref().map(|one| one.number) {
                        home.answer(question, false);
                    }
                }
                7 => {
                    let control = chance.below(3) > 0;
                    home.allow(
                        number,
                        Rights {
                            control,
                            ..Rights::ALL
                        },
                    );
                }
                8 => home.pull_out(number),
                9 => home.things[number].is_on = true,
                10 if chance.below(4) == 0 => {
                    home.connect_control();
                    open.clear();
                }
                _ => home.seconds(chance.below(20) as u64),
            }
            for heard in home.questions() {
                assert!(heard.is_none() || question.is_none(), "a second question");
                question = heard;
            }
            if chance.below(3) > 0 {
                for answer in home.hear_answers() {
                    match answer {
                        ControlEvent::Waiting { id } => {
                            let was_asked = open.insert(id, true);
                            assert_eq!(was_asked, Some(false));
                        }
                        ControlEvent::Switched { id, .. } | ControlEvent::Failed { id, .. } => {
                            let is_done = matches!(answer, ControlEvent::Switched { .. });
                            *if is_done { &mut switched } else { &mut refused } += 1;
                            assert!(open.remove(&id).is_some(), "{id} has two ends");
                        }
                        other => panic!("{other:?}"),
                    }
                }
            }
            for (at, may_be_on) in may_be_on.iter().enumerate() {
                assert!(*may_be_on || !home.is_on(at), "nobody agreed");
            }
        }
        home.seconds(70);
        for answer in home.hear_answers() {
            if let ControlEvent::Switched { id, .. } | ControlEvent::Failed { id, .. } = answer {
                open.remove(&id);
            }
        }
        assert!(open.is_empty(), "{open:?} never got an answer");
        assert!(home.questions().iter().all(Option::is_none));
    }
    assert!(switched > 100 && refused > 100, "{switched} and {refused}");
}

impl Home {
    /// More devices than lines, each of them visited at least once.
    fn crowded(count: usize) -> Home {
        let mut home = Home::new(count);
        home.seconds(60);
        home.accept_all();
        home.connect_control();
        home.seconds(60);
        home
    }

    /// What a new Automation hears of all lights, in their order.
    fn lights(&mut self) -> Vec<DeviceThing> {
        self.connect_control();
        let events = hear(&mut self.center);
        let all = things(&events);
        let lights = (0..self.things.len()).map(|number| {
            let id = self.light(number);
            let mut all = all.iter();
            (*all.find(|thing| thing.id == id).unwrap()).clone()
        });
        lights.collect()
    }

    /// A device that waits for its next visit now.
    fn waiting(&mut self) -> usize {
        let lights = self.lights();
        let waiting = lights.iter().position(|light| light.measured.is_some());
        waiting.expect("not all have a line")
    }

    /// What the page of a device shows, without opening it.
    fn on_page(&mut self, number: usize) -> Option<bool> {
        let key = self.key(number);
        let effects = self.center.chat_connected(self.now);
        let mut states = effects.into_iter().filter_map(|effect| match effect {
            Effect::Chat(DevicesEvent::Function {
                device, function, ..
            }) if device == key => Some(function.on),
            _ => None,
        });
        states.next().unwrap()
    }
}

#[test]
fn an_old_state_says_when_it_was_measured() {
    let mut home = Home::crowded(12);
    let lights = home.lights();
    let is_new = |light: &&DeviceThing| light.measured.is_none();
    assert!(lights.iter().filter(is_new).count() <= MOST_LINES);
    for (number, light) in lights.iter().enumerate() {
        assert_eq!((light.is_reached, light.on), (true, Some(false)));
        let on_page = home.on_page(number);
        match light.measured {
            None => assert_eq!(on_page, Some(false)),
            Some(at) => {
                assert_eq!(on_page, None, "the page shows only what is new");
                assert!(home.now - at < Duration::from_secs(120), "{at:?}");
            }
        }
    }

    // Nobody sees this before the next visit.
    let waiting = home.waiting();
    let before = home.lights()[waiting].measured;
    let name = LIGHT.try_into().unwrap();
    let on = true;
    home.things[waiting]
        .device
        .over_cable(Request::Switch { name, on });
    let light = &home.lights()[waiting];
    assert_eq!((light.on, light.measured), (Some(false), before));
    home.seconds(120);
    let light = &home.lights()[waiting];
    assert_eq!(light.on, Some(true));
    assert!(light.measured.is_none_or(|at| Some(at) > before));
}

/// A visit is news twice: when it measured something, and when it is over.
#[test]
fn a_visit_tells_no_more_than_it_has_to() {
    let mut home = Home::crowded(30);
    hear(&mut home.center);
    let mut heard = [0; 30];
    for _ in 0..300 {
        home.seconds(1);
        for thing in things(&hear(&mut home.center)) {
            let at = (0..30).find(|at| home.light(*at) == thing.id).unwrap();
            heard[at] += 1;
        }
    }
    // Each device rests for a minute between two visits.
    assert!(heard.iter().all(|count| *count <= 10), "{heard:?}");
}

#[test]
fn a_state_is_forgotten_if_nobody_can_know_it() {
    type Case = fn(&mut Home, usize);
    let cases: [Case; 4] = [
        // The next visit fails.
        |home, number| {
            home.things[number].is_on = false;
            home.seconds(120);
        },
        |home, number| {
            let observe = false;
            home.allow(
                number,
                Rights {
                    observe,
                    ..Rights::ALL
                },
            );
        },
        // It got the wish, and its answer is lost.
        |home, number| {
            let device = &mut home.things[number].device;
            device.is_silent = |request| matches!(request, Request::Switch { .. });
            home.wish(1, home.light(number), true);
            for _ in 0..100 {
                home.now += Duration::from_millis(100);
                let effects = home.center.go_on(home.now);
                home.follow(effects);
                let answers = home.hear_answers();
                if !answers.is_empty() {
                    assert_eq!(answers, [failed(1, ControlProblem::Unconfirmed)]);
                    return;
                }
            }
            panic!("no answer");
        },
        // Nobody reads the old functions any more.
        |home, number| {
            let functions = Functions::from_slice(&[output("lamp", PIN)]).unwrap();
            let device = &mut home.things[number].device;
            device.over_cable(Request::Describe(functions));
            home.seconds(120);
        },
    ];
    for (index, case) in cases.into_iter().enumerate() {
        let mut home = Home::crowded(8);
        let number = home.waiting();
        case(&mut home, number);
        let light = &home.lights()[number];
        assert_eq!((light.on, light.measured), (None, None), "case {index}");
    }
}

/// Automation gets states, so that a person sees them. With more devices than
/// lines, most of them must not be "not known" most of the time.
#[test]
fn in_a_home_with_many_devices_the_states_stay_known() {
    let mut home = Home::new(30);
    // Each of them was visited once.
    home.seconds(60);
    home.accept_all();
    home.connect_control();
    let mut all: BTreeMap<ThingId, DeviceThing> = BTreeMap::new();
    for _ in 0..180 {
        home.seconds(1);
        for event in hear(&mut home.center) {
            if let ControlEvent::Thing(thing) = event {
                all.insert(thing.id.clone(), thing);
            }
        }
    }
    let reached = all.values().filter(|thing| thing.is_reached).count();
    let known = all.values().filter(|thing| thing.on.is_some()).count();
    assert_eq!(reached, 30, "each device answers at each visit");
    assert!(
        known > reached / 2,
        "only {known} of {reached} have a state"
    );
}
