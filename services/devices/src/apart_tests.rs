//! One EvolOS has the devices and another one runs Automation, with the code of
//! real devices and lines that break.

mod alone;
mod hostile;
mod kept;
mod moving;
mod names;
mod old;
mod rules;
mod sensors;
mod shown;
mod sleeping;
mod whole;

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use evolos_device::{MAX_FUNCTIONS, PublicKey, Request};
use evolos_fake_device::random;
use evolos_protocol::{
    ControlEvent, ControlProblem, ControlRequest, DeviceSensor, DeviceThing, DevicesEvent,
    DevicesRequest, Harm, MAX_DEVICES, MAX_TEXT, MAX_WISHES, NetDevice, NotKept, OLDEST_STATE_FORM,
    OutputRule, Question, STATE_FORM, Said, Saving, ThingId,
};
use evolos_unit::{Follower, Part, Unit};

use crate::{
    Center, Effect, apart::ON_WAY, control_tests::full_center, device::things::owner,
    managers_tests::Home, tests::load,
};

const LIGHT: &str = "light";
const PIN: u8 = 8;
const STEP: Duration = Duration::from_millis(250);
const WAY: u32 = 70;

/// In place of the messages between two EvolOS, to say word for word what one of
/// them would never say, or to look at each one.
#[derive(Default)]
pub struct FakeLine {
    ways: Vec<(PublicKey, u32)>,
    pub said: Vec<(PublicKey, Vec<u8>)>,
}

impl FakeLine {
    pub fn way(&self, to: PublicKey) -> Option<u32> {
        let mut ways = self.ways.iter();
        ways.find(|(key, _)| *key == to).map(|(_, line)| *line)
    }
}

/// A state as the cell `automate` of this version writes it. The tests look only at
/// what comes after the first byte.
fn written(state: &[u8]) -> Vec<u8> {
    [&[STATE_FORM], state].concat()
}

/// Without the first byte, unless somebody else has written it.
fn unwritten(state: &[u8]) -> Vec<u8> {
    state.strip_prefix(&[STATE_FORM]).unwrap_or(state).into()
}

/// What the cell `automate` knows, and a check of what it is told.
#[derive(Default)]
struct Mind {
    is_stuck: bool,
    active: Option<bool>,
    is_complete: bool,
    things: BTreeMap<ThingId, DeviceThing>,
    sensors: BTreeMap<ThingId, DeviceSensor>,
    /// The owners with a bus.
    buses: BTreeSet<[u8; 16]>,
    devices: BTreeMap<[u8; 16], NetDevice>,
    /// What each output does by itself, and whether that waits.
    rules: BTreeMap<ThingId, (Option<OutputRule>, bool)>,
    /// The output with a new rule, whose state has to come next.
    ruled: Option<ThingId>,
    parts: Vec<u8>,
    state: Option<Vec<u8>>,
    /// Wishes without an end.
    open: BTreeSet<u32>,
    ends: Vec<(u32, Result<bool, ControlProblem>)>,
    heard: Vec<ControlEvent>,
    /// The state that it is sending.
    keeping: Vec<u8>,
    /// All that it wanted to be kept, and what became of the first ones.
    wanted: Vec<Vec<u8>>,
    answers: Vec<Result<(), NotKept>>,
}

impl Mind {
    fn hear(&mut self, event: ControlEvent) {
        self.heard.push(event.clone());
        if let Some(ruled) = self.ruled.take() {
            assert!(matches!(&event, ControlEvent::Thing(thing) if thing.id == ruled));
        }
        match event {
            ControlEvent::Active(is_active) => {
                self.active = Some(is_active);
                if !is_active {
                    self.state = None;
                    self.rules.clear();
                }
            }
            ControlEvent::Thing(thing) => {
                self.things.insert(thing.id.clone(), thing);
            }
            ControlEvent::Gone(thing) => {
                self.things.remove(&thing);
                self.rules.remove(&thing);
            }
            ControlEvent::Sensor(sensor) => {
                self.sensors.insert(sensor.id.clone(), sensor);
            }
            ControlEvent::SensorGone(sensor) => {
                self.sensors.remove(&sensor);
            }
            ControlEvent::Bus { owner, is_accepted } => {
                let is_new = match is_accepted {
                    true => self.buses.insert(owner),
                    false => self.buses.remove(&owner),
                };
                assert!(is_new, "only a change is told");
            }
            ControlEvent::Complete => self.is_complete = true,
            ControlEvent::Waiting { id } => assert!(self.open.contains(&id)),
            ControlEvent::Switched { id, on } => self.end(id, Ok(on)),
            ControlEvent::Failed { id, problem } => self.end(id, Err(problem)),
            ControlEvent::State { data, last } => {
                assert_eq!(self.active, Some(true));
                self.parts.extend(data);
                if last {
                    self.state = Some(unwritten(&core::mem::take(&mut self.parts)));
                }
            }
            ControlEvent::Kept(result) => {
                assert!(self.parts.is_empty(), "half a state");
                self.answers.push(result);
                assert!(self.answers.len() <= self.wanted.len(), "nobody asked");
            }
            ControlEvent::Device(device) => {
                let old = self.devices.insert(device.owner, device.clone());
                assert_ne!(old, Some(device), "only a change is told");
            }
            ControlEvent::DeviceGone(owner) => {
                assert!(self.devices.remove(&owner).is_some(), "nobody named it");
            }
            ControlEvent::Rule {
                output,
                rule,
                waits,
            } => {
                self.ruled = Some(output.clone());
                self.rules.insert(output, (rule, waits));
            }
            ControlEvent::Ruled { id } => {
                assert!(self.open.remove(&id), "{id} has two ends");
            }
            ControlEvent::Away => {
                assert!(self.parts.is_empty(), "half a state");
                self.active = None;
                self.is_complete = false;
                self.things.clear();
                self.sensors.clear();
                self.buses.clear();
                self.devices.clear();
                self.rules.clear();
                for id in core::mem::take(&mut self.open) {
                    self.ends.push((id, Err(ControlProblem::Unconfirmed)));
                }
            }
        }
    }

    fn end(&mut self, id: u32, result: Result<bool, ControlProblem>) {
        assert!(self.open.remove(&id), "{id} has two ends");
        self.ends.push((id, result));
    }

    /// A yes counts for this one, or for one that came later.
    fn is_true(&self, sticks: &[Vec<u8>]) -> bool {
        let since = self.answers.len() - 1;
        let mut meant = self.wanted[since..].iter();
        self.answers[since].is_err() || meant.any(|state| sticks.contains(state))
    }

    fn ends(&mut self) -> Vec<(u32, Result<bool, ControlProblem>)> {
        core::mem::take(&mut self.ends)
    }
}

/// The first PC has the devices and started the unit. All others are members.
struct Apart {
    home: Home,
    minds: Vec<Mind>,
}

impl Apart {
    fn new(pcs: usize, things: usize) -> Apart {
        let mut apart = Apart {
            home: Home::with_pcs_and_things(pcs, things, true),
            minds: (0..pcs).map(|_| Mind::default()).collect(),
        };
        for at in 0..pcs {
            apart.start(at);
        }
        for (at, name) in (1..pcs).zip(["Kitchen", "Attic"]) {
            apart.home.join(at, name);
        }
        apart.pass(1);
        apart
    }

    /// The second PC runs Automation.
    fn separated(pcs: usize, things: usize) -> Apart {
        let mut apart = Apart::new(pcs, things);
        apart.run_on(0, 1);
        apart.pass(1);
        for at in 0..pcs {
            apart.questions(at);
            apart.minds[at].heard.clear();
        }
        apart
    }

    /// As before, but the lights can do harm.
    fn with_harm(pcs: usize, things: usize) -> Apart {
        let mut apart = Apart::separated(pcs, things);
        for thing in 0..things {
            apart.say(thing, "a heater", Harm::Possible);
        }
        apart.pass(1);
        apart
    }

    fn center(&mut self, at: usize) -> &mut Center {
        &mut self.home.pcs[at].center
    }

    /// The cell `automate` there is new.
    fn start(&mut self, at: usize) {
        self.minds[at] = Mind::default();
        let effects = self.center(at).control_connected();
        self.home.follow(at, effects);
    }

    fn restart(&mut self, at: usize) {
        self.home.switch_off(at);
        self.home.switch_on(at);
        self.home.connect_things(at);
        self.start(at);
    }

    fn listen(&mut self, at: usize) -> bool {
        let mut has_heard = false;
        while !self.minds[at].is_stuck
            && let Some(event) = self.center(at).next_control()
        {
            let is_answer = matches!(event, ControlEvent::Kept(_));
            self.minds[at].hear(event);
            if is_answer {
                let sticks: Vec<_> = (0..self.minds.len()).map(|at| self.on_stick(at)).collect();
                assert!(self.minds[at].is_true(&sticks), "a wrong yes");
            }
            has_heard = true;
        }
        has_heard
    }

    /// What its stick has for Automation, word for word.
    fn on_stick(&self, at: usize) -> Vec<u8> {
        let record = Follower::read(&self.home.pcs[at].stick.written);
        record.map_or(Vec::new(), |record| record.state().into())
    }

    /// Everybody does what there is to do, without any time passing.
    fn settle(&mut self) {
        for _ in 0..5000 {
            let mut is_quiet = true;
            for at in 0..self.minds.len() {
                if self.home.pcs[at].is_on {
                    let now = self.home.now_of(at);
                    let effects = self.center(at).go_on(now);
                    let is_seen =
                        |effect: &Effect| matches!(effect, Effect::Chat(_) | Effect::Note(_));
                    is_quiet &= effects.iter().all(is_seen);
                    self.home.follow(at, effects);
                    is_quiet &= !self.home.read_files(at);
                    is_quiet &= !self.listen(at);
                }
            }
            if is_quiet {
                return;
            }
        }
        panic!("it never rests");
    }

    /// One PC does what there is to do, and the others get to know it.
    fn go_on(&mut self, at: usize) {
        let now = self.home.now_of(at);
        let effects = self.center(at).go_on(now);
        self.home.follow(at, effects);
    }

    fn pass(&mut self, seconds: u64) {
        let end = self.home.now + Duration::from_secs(seconds);
        while self.home.now < end {
            self.home.now += STEP;
            self.settle();
        }
    }

    fn ask(&mut self, at: usize, request: DevicesRequest) {
        self.home.ask(at, request);
        self.settle();
    }

    /// A person at the first one wants the second one to run Automation.
    fn run_on(&mut self, at: usize, who: usize) {
        let key = self.home.own_key(who);
        self.ask(at, DevicesRequest::RunAutomation(key));
    }

    fn light(&self, thing: usize) -> ThingId {
        ThingId {
            owner: owner(&self.home.things[thing].0.key()),
            name: LIGHT.into(),
        }
    }

    fn is_on(&self, thing: usize) -> bool {
        self.home.things[thing].0.board.pin(PIN) == Some(true)
    }

    fn tell(&mut self, at: usize, request: ControlRequest) {
        if let ControlRequest::Keep { data, last, .. } = &request {
            let mind = &mut self.minds[at];
            mind.keeping.extend(data);
            if *last {
                mind.wanted.push(core::mem::take(&mut mind.keeping));
            }
        }
        let now = self.home.now_of(at);
        let effects = self.center(at).control(request, now);
        self.home.follow(at, effects);
    }

    fn wish(&mut self, at: usize, id: u32, thing: usize, on: bool) {
        assert!(self.center(at).hears_control());
        self.minds[at].open.insert(id);
        let thing = self.light(thing);
        self.tell(at, ControlRequest::Switch { id, thing, on });
        self.settle();
    }

    fn keep(&mut self, at: usize, state: &[u8]) {
        self.keep_as(at, state, false);
    }

    /// The same, but a person wrote something in it.
    fn write(&mut self, at: usize, state: &[u8]) {
        self.keep_as(at, state, true);
    }

    fn keep_as(&mut self, at: usize, state: &[u8], at_once: bool) {
        let state = written(state);
        let parts: Vec<&[u8]> = state.chunks(MAX_TEXT).collect();
        for (number, part) in parts.iter().enumerate() {
            let last = number + 1 == parts.len();
            let keep = ControlRequest::Keep {
                data: part.to_vec(),
                last,
                at_once,
            };
            self.tell(at, keep);
        }
    }

    fn kept(&mut self, at: usize) -> Vec<u8> {
        let seat = self.center(at).devices.seat();
        unwritten(seat.follower().unwrap().state())
    }

    fn say(&mut self, thing: usize, about: &str, harm: Harm) {
        let device = self.home.things[thing].0.key();
        self.ask(
            0,
            DevicesRequest::Say {
                device,
                function: LIGHT.into(),
                said: Said {
                    about: about.into(),
                    harm,
                },
            },
        );
    }

    /// What the chat there heard of questions, since the last time.
    fn questions(&mut self, at: usize) -> Vec<Option<Question>> {
        let events = &mut self.home.pcs[at].events;
        let questions = events.extract_if(.., |event| matches!(event, DevicesEvent::Question(_)));
        let questions = questions.map(|event| match event {
            DevicesEvent::Question(question) => question,
            _ => unreachable!(),
        });
        questions.collect()
    }

    /// The one question that is there now, and only there.
    fn question(&mut self, at: usize) -> Question {
        for other in (0..self.minds.len()).filter(|other| *other != at) {
            assert_eq!(self.questions(other), [], "{other}");
        }
        let questions = self.questions(at);
        assert_eq!(questions.iter().flatten().count(), 1, "{questions:?}");
        questions
            .into_iter()
            .next_back()
            .unwrap()
            .expect("a question")
    }

    fn answer(&mut self, at: usize, number: u32, agreed: bool) {
        self.ask(at, DevicesRequest::Answer { number, agreed });
    }

    /// What the log says about Automation.
    fn notes(&mut self, at: usize) -> Vec<&'static str> {
        let mut notes = core::mem::take(&mut self.home.pcs[at].notes);
        notes.retain(|note| note.starts_with("automation"));
        notes
    }

    /// Who believes to have the devices and to run Automation.
    fn active_minds(&self) -> Vec<usize> {
        let all = self.minds.iter().enumerate();
        let active = all.filter(|(_, mind)| mind.active == Some(true));
        active.map(|(at, _)| at).collect()
    }
}

#[test]
fn what_was_wanted_comes_back_and_switches_nothing() {
    let mut apart = Apart::new(1, 1);
    let list = apart.center(0).devices.save();
    apart.wish(0, 1, 0, true);
    assert_eq!(apart.minds[0].ends(), [(1, Ok(true))]);
    let state = [&[1], &[7; 2000][..]].concat();
    apart.keep(0, &state);
    apart.settle();
    assert_eq!(apart.kept(0), state);
    assert_eq!(apart.center(0).devices.save(), list, "a file of its own");
    apart.home.things[0].0.start();
    assert!(!apart.is_on(0));
    apart.restart(0);
    apart.pass(20);
    let first: Vec<_> = apart.minds[0].heard.iter().take(7).cloned().collect();
    assert_eq!(first[0], ControlEvent::Active(true));
    for part in &first[1..4] {
        assert!(matches!(part, ControlEvent::State { .. }), "{part:?}");
    }
    assert!(matches!(first[4], ControlEvent::Device(_)));
    assert!(matches!(first[5], ControlEvent::Rule { rule: None, .. }));
    assert!(matches!(first[6], ControlEvent::Thing(_)));
    assert_eq!(apart.minds[0].state, Some(state));
    assert!(!apart.is_on(0));
    assert_eq!(apart.notes(0), ["automation: runs here"]);
    // Also if only the cell starts again.
    apart.keep(0, b"newer");
    apart.start(0);
    apart.settle();
    assert_eq!(apart.minds[0].state.as_deref(), Some(&b"newer"[..]));
}

#[test]
fn whoever_separates_nothing_gets_no_notes_and_the_devices_take_it_along() {
    let mut apart = Apart::new(2, 1);
    assert_eq!(apart.notes(0), Vec::<&str>::new());
    assert_eq!(apart.notes(1), Vec::<&str>::new());
    apart.keep(0, b"first");
    apart.settle();
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(5);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"first"[..]));
    assert_eq!(apart.minds[0].active, Some(false));
    apart.wish(1, 1, 0, true);
    apart.pass(5);
    assert_eq!(apart.minds[1].ends(), [(1, Ok(true))]);
}

/// What waits for the stick goes along, because the library sends the newest copy
/// before it hands over.
#[test]
fn the_next_active_manager_gets_the_last_notes() {
    let mut apart = Apart::new(2, 1);
    apart.keep(0, b"first");
    apart.settle();
    apart.keep(0, b"second");
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(5);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"second"[..]));
}

#[test]
fn the_other_one_sees_and_switches_the_things() {
    let mut apart = Apart::new(2, 2);
    let list = apart.center(0).devices.save();
    apart.notes(0);
    apart.keep(0, b"notes");
    apart.settle();
    apart.keep(0, b"the last ones");
    apart.run_on(0, 1);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"the last ones"[..]));
    assert_eq!(
        apart.notes(0),
        ["automation: another EvolOS uses the devices here"]
    );
    assert_eq!(
        apart.notes(1),
        ["automation: uses the devices of another EvolOS"]
    );
    assert_eq!(apart.center(0).devices.save(), list);
    assert!(apart.center(1).is_through() && !apart.center(0).is_through());
    let light = apart.light(1);
    let there = &apart.minds[1].things[&light];
    assert!(there.may_switch && there.is_reached);
    assert_eq!((there.on, &*there.device), (Some(false), "Lamp 1"));
    let here = &apart.minds[0].things[&light];
    assert_eq!(
        (here.on, here.may_switch, here.is_reached),
        (None, false, false)
    );

    apart.wish(1, 7, 1, true);
    assert!(apart.is_on(1) && !apart.is_on(0));
    assert_eq!(apart.minds[1].ends(), [(7, Ok(true))]);
    assert_eq!(apart.minds[1].things[&light].on, Some(true));
    assert_eq!(apart.minds[0].things[&light].on, None);
    assert_eq!((apart.questions(0), apart.questions(1)), (vec![], vec![]));
    // The own one has no say any more.
    apart.wish(0, 7, 1, false);
    assert_eq!(apart.minds[0].ends(), [(7, Err(ControlProblem::Passive))]);
    apart.keep(0, b"nobody asked");
    apart.pass(20);
    assert!(apart.is_on(1));
    assert_eq!(apart.kept(0), b"the last ones");

    // What it has to remember gets to the stick with the devices, and back.
    apart.keep(1, b"from the kitchen");
    apart.pass(1);
    assert_eq!(apart.kept(0), b"from the kitchen");
    assert_eq!(apart.kept(1), b"from the kitchen");
}

#[test]
fn a_person_at_the_other_one_decides() {
    let mut apart = Apart::with_harm(3, 1);
    apart.notes(0);
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    assert_eq!(question.thing, apart.light(0));
    assert_eq!(question.device, apart.home.things[0].0.key());
    assert_eq!(
        apart.notes(0),
        ["automation: the other EvolOS gets a question"]
    );
    apart.pass(5);
    // Nobody else can say yes.
    for at in [0, 2] {
        apart.answer(at, question.number, true);
        apart.answer(at, question.number.wrapping_sub(1 << 31), true);
    }
    assert!(!apart.is_on(0));
    apart.answer(1, question.number.wrapping_add(1), true);
    assert_eq!(apart.minds[1].ends(), []);
    apart.answer(1, question.number, false);
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].ends(), [(1, Err(ControlProblem::Declined))]);
    apart.answer(1, question.number, true);
    assert!(!apart.is_on(0));

    apart.wish(1, 2, 0, true);
    let question = apart.question(1);
    apart.answer(1, question.number, true);
    assert!(apart.is_on(0));
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].ends(), [(2, Ok(true))]);

    apart.wish(1, 3, 0, false);
    let question = apart.question(1);
    apart.pass(59);
    assert_eq!(apart.minds[1].ends(), []);
    apart.pass(2);
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].ends(), [(3, Err(ControlProblem::Declined))]);
    apart.answer(1, question.number, true);
    assert!(apart.is_on(0), "too late");
    assert_eq!(apart.questions(0), []);
}

#[test]
fn a_new_chat_gets_the_question_of_the_other_one() {
    let mut apart = Apart::with_harm(2, 1);
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    let now = apart.home.now_of(1);
    let effects = apart.center(1).chat_connected(now);
    let last = effects.last().unwrap();
    let again = DevicesEvent::Question(Some(question));
    assert_eq!(*last, Effect::Chat(again));
}

#[test]
fn the_age_of_a_state_is_right_although_the_clocks_differ() {
    let day = Duration::from_secs(86400);
    for (first, second) in [(Duration::ZERO, 3 * day), (3 * day, day)] {
        // More devices than lines, so some of them wait for their next visit.
        let mut apart = Apart::new(2, 9);
        for (at, ahead) in [(0, first), (1, second)] {
            apart.home.pcs[at].ahead = ahead;
            apart.restart(at);
        }
        apart.pass(120);
        apart.run_on(0, 1);
        apart.pass(5);
        let measured = |apart: &Apart, at: usize| {
            let now = apart.home.now_of(at);
            let things = apart.minds[at].things.values();
            let ago = things.filter_map(|thing| Some(now - thing.measured?));
            ago.collect::<Vec<_>>()
        };
        let there = measured(&apart, 1);
        assert!(!there.is_empty());
        apart.run_on(0, 0);
        assert_eq!(measured(&apart, 0), there);
        assert!(there.iter().all(|ago| *ago < Duration::from_secs(300)));
    }
}

thread_local! {
    // Clippy overlooks the `const` where the source of `std` is installed.
    #[allow(clippy::missing_const_for_thread_local)]
    static SWITCHED: Cell<usize> = const { Cell::new(0) };
}

fn count_switches(request: &Request) -> bool {
    if matches!(request, Request::Switch { .. }) {
        SWITCHED.set(SWITCHED.get() + 1);
    }
    false
}

/// The other one has not said yet that its Automation took the last events, so the
/// word that a person has to decide cannot leave.
#[test]
fn a_fourth_wish_gets_its_answer_too() {
    let mut apart = Apart::with_harm(2, 2);
    apart.say(1, "a lamp", Harm::Harmless);
    apart.home.things[1].0.is_silent = |_| true;
    let device = apart.home.things[1].0.key();
    for round in 0..ON_WAY {
        let about = format!("a lamp {round}");
        let harm = Harm::Harmless;
        let function = LIGHT.into();
        let said = Said { about, harm };
        let request = DevicesRequest::Say {
            device,
            function,
            said,
        };
        apart.home.ask(0, request);
        apart.go_on(0);
    }
    apart.listen(1);
    let last = &apart.minds[1].things[&apart.light(1)];
    assert_eq!(last.about, "a lamp 31");
    for (id, thing) in [(101, 0), (102, 1), (103, 1), (104, 1)] {
        assert!(apart.center(1).hears_control());
        apart.minds[1].open.insert(id);
        let thing = apart.light(thing);
        apart.tell(
            1,
            ControlRequest::Switch {
                id,
                thing,
                on: true,
            },
        );
        apart.go_on(0);
    }
    assert!(!apart.center(1).hears_control());
    apart.pass(120);
    let mut ends = apart.minds[1].ends();
    ends.sort_by_key(|(id, _)| *id);
    let ids: Vec<u32> = ends.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [101, 102, 103, 104], "{ends:?}");
    assert_eq!(ends[0].1, Err(ControlProblem::Declined));
    assert!(apart.center(1).hears_control());
}

/// The line breaks at each message, in both directions.
#[test]
fn a_line_that_breaks_at_any_moment_leaves_nothing_open() {
    let mut last = 0;
    for from in [0, 1] {
        for count in 0..200 {
            let mut apart = Apart::with_harm(2, 1);
            apart.home.things[0].0.is_silent = count_switches;
            SWITCHED.set(0);
            apart.home.breaks = Some((from, count));
            apart.wish(1, 1, 0, true);
            for question in apart.questions(1).into_iter().flatten() {
                apart.answer(1, question.number, true);
            }
            apart.keep(1, b"notes");
            apart.pass(80);
            let was_whole = apart.home.breaks.take().is_some();
            let ends = apart.minds[1].ends();
            assert_eq!(ends.len(), 1, "{from} {count}: {ends:?}");
            assert!(SWITCHED.get() <= 1, "{from} {count}");
            if ends[0].1.is_ok() {
                assert!(apart.is_on(0));
            }
            let questions = apart.questions(1);
            assert!(questions.last().is_none_or(Option::is_none));
            assert_eq!(apart.questions(0), []);
            assert_eq!(apart.kept(0), b"notes", "{from} {count}");
            // It works again.
            apart.wish(1, 2, 0, false);
            let question = apart.question(1);
            apart.answer(1, question.number, true);
            assert_eq!(apart.minds[1].ends(), [(2, Ok(false))]);
            last = count;
            if was_whole {
                break;
            }
        }
        assert!((3..199).contains(&last), "{last}");
    }
}

#[test]
fn a_question_comes_after_the_newest_list_and_ends_if_something_changes() {
    let mut apart = Apart::with_harm(2, 1);
    let device = apart.home.things[0].0.key();
    let name = "Pump".into();
    apart.home.pcs[1].events.clear();
    // Both in the same moment.
    apart.home.ask(0, DevicesRequest::Rename { device, name });
    apart.wish(1, 1, 0, true);
    let events = &apart.home.pcs[1].events;
    let named = events
        .iter()
        .position(|event| matches!(event, DevicesEvent::Device(info) if info.name == "Pump"));
    let asked = events
        .iter()
        .position(|event| matches!(event, DevicesEvent::Question(Some(_))));
    assert!(named.unwrap() < asked.unwrap());
    let question = apart.question(1);

    apart.say(0, "a pump", Harm::Possible);
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].ends(), [(1, Err(ControlProblem::Declined))]);
    apart.answer(1, question.number, true);
    assert!(!apart.is_on(0));
}

#[test]
fn an_automation_that_crashes_does_not_end_the_wishes_of_the_other_one() {
    let mut apart = Apart::with_harm(2, 2);
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    for id in 0..20 {
        apart.wish(0, id, 1, true);
        apart.start(0);
        apart.settle();
        assert_eq!(apart.minds[0].active, Some(false));
    }
    assert_eq!((apart.questions(0), apart.questions(1)), (vec![], vec![]));
    apart.answer(1, question.number, true);
    assert!(apart.is_on(0));
    assert_eq!(apart.minds[1].ends(), [(1, Ok(true))]);

    // This one waits for its device meanwhile.
    apart.say(1, "a lamp", Harm::Harmless);
    let place = apart.home.things[1].1;
    apart.home.move_thing(1, None);
    apart.wish(1, 2, 1, true);
    for _ in 0..3 {
        apart.start(0);
        apart.settle();
    }
    apart.home.move_thing(1, Some(place));
    apart.pass(5);
    assert_eq!(apart.minds[1].ends(), [(2, Ok(true))]);
    apart.wish(1, 3, 1, false);
    assert_eq!(apart.minds[1].ends(), [(3, Ok(false))]);
    apart.say(1, "a heater", Harm::Possible);

    // The one that wanted it crashes: its question goes, and the next one starts
    // from the beginning.
    apart.wish(1, 1, 1, true);
    let question = apart.question(1);
    apart.start(1);
    apart.settle();
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].heard[0], ControlEvent::Away);
    assert!(apart.minds[1].is_complete && apart.minds[1].active == Some(true));
    apart.answer(1, question.number, true);
    assert!(!apart.is_on(1));
    apart.wish(1, 1, 1, true);
    let next = apart.question(1);
    assert_ne!(next.number, question.number);
}

#[test]
fn moving_it_ends_what_is_open() {
    let mut apart = Apart::with_harm(2, 2);
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    apart.run_on(0, 0);
    assert_eq!(apart.active_minds(), [0]);
    assert_eq!(apart.questions(1), [None]);
    let ends = apart.minds[1].ends();
    assert_eq!(ends, [(1, Err(ControlProblem::Unconfirmed))]);
    for at in [0, 1] {
        apart.answer(at, question.number, true);
    }
    assert!(!apart.is_on(0));

    // The device is slow, and it moves away and back on the same line.
    apart.wish(0, 1, 0, true);
    let question = apart.question(0);
    apart.home.things[0].0.is_silent = |_| true;
    apart.answer(0, question.number, true);
    apart.questions(0);
    apart.run_on(0, 1);
    let ends = apart.minds[0].ends();
    assert_eq!(ends, [(1, Err(ControlProblem::Unconfirmed))]);
    assert_eq!(
        (apart.active_minds(), apart.minds[1].ends()),
        (vec![1], vec![])
    );
    apart.home.things[0].0.is_silent = |_| false;
    apart.run_on(0, 0);
    apart.run_on(0, 1);
    apart.pass(30);
    assert_eq!(apart.active_minds(), [1]);
    apart.wish(1, 9, 1, true);
    let question = apart.question(1);
    apart.answer(1, question.number, true);
    assert_eq!(apart.minds[1].ends(), [(9, Ok(true))]);
}

#[test]
fn whoever_gets_automation_gets_the_last_notes_with_it() {
    let mut apart = Apart::new(2, 1);
    apart.keep(0, b"first");
    apart.settle();
    apart.keep(0, b"second");
    apart.settle();
    assert_eq!(apart.kept(0), b"first", "the stick has time");
    let kitchen = apart.home.own_key(1);
    apart.home.ask(0, DevicesRequest::RunAutomation(kitchen));
    // A message of the kitchen could take the record along right now.
    assert_eq!(apart.kept(0), b"second");
    apart.run_on(0, 1);
    apart.pass(5);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"second"[..]));
}

#[test]
fn it_goes_on_with_the_next_active_manager() {
    let mut apart = Apart::with_harm(3, 1);
    apart.keep(1, b"first");
    apart.pass(3);
    apart.wish(1, 1, 0, true);
    apart.question(1);
    apart.keep(1, b"second");
    let attic = apart.home.own_key(2);
    apart.notes(1);
    apart.ask(0, DevicesRequest::ChangeActive(attic));
    apart.pass(40);
    assert_eq!(apart.questions(1), [None]);
    assert_eq!(apart.minds[1].ends().len(), 1);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(
        apart.notes(1),
        ["automation: uses the devices of another EvolOS"]
    );
    apart.pass(20);
    for at in 0..3 {
        assert_eq!(apart.kept(at), b"second", "{at}");
    }
    apart.wish(1, 2, 0, true);
    let question = apart.question(1);
    apart.answer(1, question.number, true);
    assert_eq!(apart.minds[1].ends(), [(2, Ok(true))]);

    // The one with the devices is gone, and the one with Automation takes both.
    apart.home.switch_off(2);
    apart.keep(1, b"third");
    apart.pass(30);
    assert_eq!(apart.minds[1].active, None);
    apart.wish(1, 3, 0, false);
    let ends = apart.minds[1].ends();
    assert_eq!(ends, [(3, Err(ControlProblem::Unreachable))]);
    apart.ask(1, DevicesRequest::TakeOver);
    apart.pass(30);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.minds[1].state.as_deref(), Some(&b"third"[..]));
    assert!(!apart.center(1).is_through());
    apart.wish(1, 4, 0, false);
    let question = apart.question(1);
    apart.answer(1, question.number, true);
    assert_eq!(apart.minds[1].ends(), [(4, Ok(false))]);
    assert!(!apart.is_on(0));
}

/// Numbers that look random and are the same in each run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        (self.0 >> 33) as usize % most
    }
}

/// Whatever happens in whatever order: nothing is switched without a yes at the
/// EvolOS that runs Automation, each wish gets one end, and in the end all agree.
#[test]
fn whatever_happens_only_one_automation_switches() {
    let (mut switched, mut moved) = (0, 0);
    for seed in 0..12 {
        let mut apart = Apart::with_harm(3, 2);
        let mut chance = Chance(seed);
        let mut shown: [Option<Question>; 3] = [const { None }; 3];
        let mut may_be_on = [false; 2];
        for id in 0..80 {
            let at = chance.below(3);
            match chance.below(14) {
                0..5 => {
                    if apart.center(at).hears_control() {
                        apart.wish(at, id, chance.below(2), true);
                    }
                }
                5..8 => {
                    let asked = shown.iter().position(Option::is_some);
                    if let Some(asked) = asked {
                        let question = shown[asked].clone().unwrap();
                        // Mostly the person who sees it.
                        let at = if chance.below(3) > 0 { asked } else { at };
                        // Two EvolOS can count to the same number. Whoever has a
                        // question with it agrees to that one.
                        let own = shown[at].as_ref();
                        if let Some(own) = own.filter(|own| own.number == question.number) {
                            let thing = usize::from(own.thing == apart.light(1));
                            may_be_on[thing] = true;
                        }
                        apart.answer(at, question.number, true);
                    }
                }
                8 => {
                    let who = chance.below(3);
                    let unit = apart.center(at).devices.unit().cloned();
                    let me = apart.home.own_key(at);
                    if unit.is_some_and(|unit| unit.role.active == me) {
                        moved += 1;
                        apart.run_on(at, who);
                    }
                }
                9 => {
                    let other = apart.home.own_key(chance.below(3));
                    apart.ask(at, DevicesRequest::ChangeActive(other));
                }
                10 => {
                    let line = apart.home.pcs[at].lines.keys().next().copied();
                    if let Some(line) = line {
                        apart.home.cut(at, line);
                    }
                    if chance.below(4) == 0 {
                        apart.ask(at, DevicesRequest::TakeOver);
                    }
                }
                11 if chance.below(2) == 0 => {
                    apart.restart(at);
                    shown[at] = None;
                }
                11 => apart.start(at),
                _ => apart.pass(chance.below(15) as u64),
            }
            apart.settle();
            for (at, shown) in shown.iter_mut().enumerate() {
                for question in apart.questions(at) {
                    *shown = question;
                }
            }
            for (thing, may_be_on) in may_be_on.iter().enumerate() {
                assert!(*may_be_on || !apart.is_on(thing), "{seed}: nobody agreed");
            }
        }
        apart.pass(150);
        let has_devices = |at: &usize| !apart.home.pcs[*at].center.devices.is_passive();
        assert_eq!((0..3).filter(has_devices).count(), 1, "{seed}");
        let runs_on = |at: usize| apart.home.pcs[at].center.devices.seat().runs_on();
        assert!(
            runs_on(0) == runs_on(1) && runs_on(1) == runs_on(2),
            "{seed}"
        );
        let active = apart.active_minds();
        let keys: Vec<_> = active.iter().map(|at| apart.home.own_key(*at)).collect();
        assert_eq!(keys, [runs_on(0).unwrap()], "{seed}");
        for at in 0..3 {
            let mind = &mut apart.minds[at];
            assert!(mind.open.is_empty(), "{seed}: {:?}", mind.open);
            let results = mind.ends();
            switched += results.iter().filter(|(_, end)| end.is_ok()).count();
            let last = apart.questions(at).into_iter().next_back();
            assert!(last.unwrap_or(shown[at].take()).is_none(), "{seed}");
        }
    }
    assert!(switched > 5 && moved > 20, "{switched} and {moved}");
}

/// A wish of Automation here from before is nothing that the other one can agree
/// to.
#[test]
fn the_other_one_cannot_answer_for_somebody_else() {
    let mut apart = Apart::new(2, 1);
    apart.say(0, "a heater", Harm::Possible);
    apart.wish(0, 1, 0, true);
    let question = apart.question(0);
    apart.run_on(0, 1);
    assert_eq!(apart.questions(0), [None]);
    apart.answer(1, question.number, true);
    apart.answer(0, question.number, true);
    assert!(!apart.is_on(0));
}

#[test]
fn the_own_automation_floods_the_stick_as_little() {
    let mut apart = Apart::new(1, 1);
    let changes = |apart: &mut Apart| apart.center(0).devices.seat().changes();
    let before = changes(&mut apart);
    for second in 0..60 {
        for number in 0..20 {
            apart.keep(0, &[second, number]);
            // A crash does not help.
            apart.start(0);
        }
        apart.pass(1);
    }
    let count = changes(&mut apart) - before;
    assert!((5..=7).contains(&count), "{count}");
    apart.tell(
        0,
        ControlRequest::Keep {
            data: b"half".into(),
            last: false,
            at_once: false,
        },
    );
    apart.start(0);
    apart.keep(0, b"whole");
    apart.pass(20);
    assert_eq!(apart.kept(0), b"whole");
}

#[test]
fn an_automation_that_does_not_read_stops_only_its_own_events() {
    let mut apart = Apart::separated(2, 2);
    apart.minds[1].is_stuck = true;
    let device = apart.home.things[1].0.key();
    for round in 0..100 {
        apart.say(1, &format!("a lamp {round}"), Harm::Harmless);
    }
    apart.pass(60);
    // The devices and the list go on.
    apart.ask(
        0,
        DevicesRequest::Switch {
            id: 5,
            device,
            function: LIGHT.into(),
            on: true,
            agreed: true,
        },
    );
    assert!(apart.is_on(1));
    apart.keep(1, b"notes");
    apart.pass(3);
    assert_eq!(apart.kept(0), b"notes");
    apart.minds[1].is_stuck = false;
    apart.settle();
    let thing = &apart.minds[1].things[&apart.light(1)];
    assert_eq!((&*thing.about, thing.on), ("a lamp 99", Some(true)));
}

#[test]
fn automation_and_its_record_have_no_keys() {
    let mut apart = Apart::with_harm(2, 1);
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    apart.answer(1, question.number, true);
    apart.keep(1, b"notes");
    apart.pass(20);
    let mut private = Vec::new();
    let mut public = vec![apart.home.things[0].0.key().0];
    for at in 0..2 {
        let devices = &apart.home.pcs[at].center.devices;
        let publisher = devices.publisher().unwrap();
        private.push(devices.private_key().unwrap());
        public.extend([publisher.public(), apart.home.own_key(at).0]);
    }
    let has = |data: &[u8], key: &[u8; 32]| data.windows(32).any(|part| part == key);
    for mind in &apart.minds {
        for event in &mind.heard {
            let data = postcard::to_allocvec(event).unwrap();
            assert!(!private.iter().chain(&public).any(|key| has(&data, key)));
        }
    }
    let seat = apart.home.pcs[0].center.devices.seat();
    let record = seat.follower().unwrap().write();
    assert!(!private.iter().any(|key| has(&record, key)));
    // Only who runs it.
    let named: Vec<_> = public.iter().filter(|key| has(&record, key)).collect();
    assert_eq!(named, [&apart.home.own_key(1).0]);
}

/// As the main loop does it: nobody goes on before the next deadline.
#[test]
fn thousands_of_things_arrive_without_any_other_reason_to_wake() {
    let now = Duration::from_secs(10);
    let mut leader = full_center();
    let mut member = Center::new(random);
    load(&mut member, &[], &[]);
    let [one, two] = [&leader, &member].map(|center| center.own_key().unwrap());
    let mut unit = Unit::start("Home", [7; 16], one).unwrap();
    assert!(unit.members.add(two, "Kitchen".into()));
    for (center, other) in [(&mut leader, two), (&mut member, one)] {
        let seat = center.devices.seat_mut();
        *seat = seat.with_copy(unit.clone());
        center.fake = Some(FakeLine {
            ways: vec![(other, WAY)],
            said: Vec::new(),
        });
    }
    assert!(leader.devices.seat_mut().run_on(two));
    let record = leader.devices.seat().follower().unwrap().write();
    member
        .devices
        .seat_mut()
        .copy_follower(&record, one)
        .unwrap();
    member.control_connected();

    let mut heard = Vec::new();
    let (mut trips, mut most) = (0, 0);
    let mut has_mail = [true; 2];
    loop {
        let mut is_asleep = true;
        for at in 0..2 {
            let (from, to) = match at {
                0 => (&mut leader, &mut member),
                _ => (&mut member, &mut leader),
            };
            let is_due = from.deadline(now).is_some_and(|due| due <= now);
            if !core::mem::take(&mut has_mail[at]) && !is_due {
                continue;
            }
            is_asleep = false;
            from.go_on(now);
            while let Some(event) = from.next_control() {
                heard.push(event);
            }
            let said = core::mem::take(&mut from.fake.as_mut().unwrap().said);
            trips += usize::from(at == 0);
            most = most.max(said.len());
            has_mail[1 - at] |= !said.is_empty();
            let me = from.own_key().unwrap();
            for (_, data) in said {
                to.message(me, &data, now);
            }
        }
        if is_asleep {
            break;
        }
    }
    let things = heard
        .iter()
        .filter(|event| matches!(event, ControlEvent::Thing(_)));
    assert_eq!(things.count(), MAX_DEVICES * MAX_FUNCTIONS);
    assert_eq!(heard.last(), Some(&ControlEvent::Complete));
    // The first ones come with two words: each state gets an answer, and devices can get
    // rules.
    assert!(most <= usize::from(ON_WAY) + 2);
    assert!(trips < 300, "{trips}");
}

#[test]
fn without_a_record_everything_else_works() {
    let mut home = Home::with_pcs_and_things(2, 1, true);
    home.switch_off(0);
    home.switch_on_without_record(0);
    home.connect_things(0);
    let mut apart = Apart {
        home,
        minds: (0..2).map(|_| Mind::default()).collect(),
    };
    apart.start(0);
    apart.start(1);
    apart.pass(5);
    apart.home.join(1, "Kitchen");
    apart.pass(5);
    assert!(apart.home.manager(0, 1).unwrap().has_all);
    apart.wish(0, 1, 0, true);
    assert_eq!(apart.minds[0].ends(), [(1, Ok(true))]);
    // There is nothing to write over what may be on the stick.
    apart.keep(0, b"notes");
    apart.pass(20);
    assert_eq!(apart.center(0).devices.seat().follower(), None);
    apart.run_on(0, 1);
    assert_eq!(apart.active_minds(), [0], "it cannot be moved");
    let kitchen = apart.home.own_key(1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(10);
    assert_eq!(apart.active_minds(), [1]);
    apart.wish(1, 1, 0, false);
    apart.pass(5);
    assert!(!apart.is_on(0));
}

#[test]
fn a_record_that_cannot_be_read_stays_on_the_stick() {
    use evolos_protocol::DeviceListRequest;
    for is_readable in [true, false] {
        let mut center = Center::new(random);
        assert_eq!(center.loaded(&[], true), Ok(true));
        let record: &[u8] = if is_readable { &[] } else { &[99, 1] };
        let result = center.automation_loaded(record, true);
        assert_eq!(result.is_ok(), is_readable);
        center.control_connected();
        assert_eq!(center.next_control(), Some(ControlEvent::Active(true)));
        let nothing = ControlEvent::State {
            data: Vec::new(),
            last: true,
        };
        let next = if is_readable {
            nothing
        } else {
            ControlEvent::Complete
        };
        assert_eq!(center.next_control(), Some(next), "only what is known");
        let data = written(b"notes");
        let keep = ControlRequest::Keep {
            data,
            last: true,
            at_once: false,
        };
        center.control(keep, Duration::ZERO);
        center.go_on(Duration::from_secs(1));
        center.automation_saved(Saving::Done);
        let requests: Vec<_> = std::iter::from_fn(|| center.next_save()).collect();
        let is_record = |request: &DeviceListRequest| {
            matches!(request, DeviceListRequest::SaveAutomation { .. })
        };
        assert_eq!(requests.iter().any(is_record), is_readable);
    }
}
