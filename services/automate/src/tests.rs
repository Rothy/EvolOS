mod grouping;
mod nets;
mod plans;
mod remembering;
mod running;
mod sensing;
mod viewing;

use super::*;
use core::time::Duration;
use evolos_device::MAX_NAME;
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlEvent, ControlProblem, ControlRequest, DeviceThing,
    DevicesState, Harm, KnownGroup, KnownPlan, MAX_SAID, MAX_TAG, MAX_TEXT, MAX_THINGS, MAX_WISHES,
    Net, NetDevice, Parts, RoomView, STATE_FORM, Sensor, Thing, ThingId, ThingKind,
};
use std::{collections::BTreeMap, format, string::String, vec, vec::Vec};

std::thread_local! {
    /// Each new home looks after every message and every few seconds, as the cell does
    /// if there is much to do. Otherwise, it looks only when it has to.
    // Clippy overlooks the `const` where the source of `std` is installed.
    #[allow(clippy::missing_const_for_thread_local)]
    static IS_BUSY: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// The same has to come of it, however often Automation looks.
fn quiet_and_busy(story: fn()) {
    for is_busy in [false, true] {
        IS_BUSY.set(is_busy);
        std::println!("busy: {is_busy}");
        story();
    }
    IS_BUSY.set(false);
}

/// Automation between a chat and device management that both listen at once.
/// What is saved as long as there are nets but no views.
const FORM_WITHOUT_VIEWS: u8 = 4;
const FORM_WITHOUT_PLACES: u8 = 5;

struct Home {
    automation: Automation,
    time: Duration,
    /// What the chat knows.
    state: Option<DevicesState>,
    things: BTreeMap<ThingId, Thing>,
    sensors: BTreeMap<ThingId, Sensor>,
    groups: BTreeMap<u32, KnownGroup>,
    nets: BTreeMap<u32, Net>,
    plans: BTreeMap<u32, KnownPlan>,
    views: BTreeMap<u32, RoomView>,
    devices: BTreeMap<[u8; 16], NetDevice>,
    /// The parts of the next one.
    arriving: Parts,
    /// All that the chat heard since a test looked.
    heard: Vec<AutomationEvent>,
    /// What device management was asked for.
    asked: Vec<(u32, String, bool)>,
    /// The same about rules on devices.
    rules: Vec<ControlRequest>,
    /// What it had to keep, each one as a whole.
    kept: Vec<Vec<u8>>,
    /// How many of them nobody has said to be saved.
    unsaved: usize,
    /// The parts of the next one.
    keeping: Vec<u8>,
    is_busy: bool,
    /// What a busy one said while a test did not ask.
    looked: Vec<Note>,
}

fn id(name: &str) -> ThingId {
    ThingId {
        owner: [7; 16],
        name: name.into(),
    }
}

fn output(name: &str, on: Option<bool>) -> DeviceThing {
    DeviceThing {
        measured: None,
        id: id(name),
        kind: ThingKind::Output,
        about: String::new(),
        harm: Harm::Harmless,
        device: "balcony".into(),
        room: Some("Garden".into()),
        on,
        is_reached: true,
        may_switch: true,
    }
}

impl Home {
    fn empty() -> Home {
        let mut home = Home {
            automation: Automation::default(),
            time: Duration::ZERO,
            state: None,
            things: BTreeMap::new(),
            sensors: BTreeMap::new(),
            groups: BTreeMap::new(),
            nets: BTreeMap::new(),
            plans: BTreeMap::new(),
            views: BTreeMap::new(),
            devices: BTreeMap::new(),
            arriving: Parts::default(),
            heard: Vec::new(),
            asked: Vec::new(),
            rules: Vec::new(),
            kept: Vec::new(),
            unsaved: 0,
            keeping: Vec::new(),
            is_busy: IS_BUSY.get(),
            looked: Vec::new(),
        };
        home.connect_chat();
        home
    }

    /// With these outputs, all of them off.
    fn with(names: &[&str]) -> Home {
        let mut home = Home::empty();
        home.start_devices(names, Some(false));
        home.heard.clear();
        home
    }

    fn connect_chat(&mut self) {
        self.automation.chat_connected(self.time);
        self.state = None;
        self.things.clear();
        self.sensors.clear();
        self.groups.clear();
        self.nets.clear();
        self.plans.clear();
        self.views.clear();
        self.devices.clear();
        self.arriving = Parts::default();
        self.go_on();
    }

    fn start_devices(&mut self, names: &[&str], on: Option<bool>) {
        self.automation.devices_connected(self.time);
        self.tell(ControlEvent::Active(true));
        for name in names {
            self.tell(ControlEvent::Thing(output(name, on)));
        }
        self.tell(ControlEvent::Complete);
    }

    /// Each time the chat heard whether the saved state can be read.
    fn unreadable(&self) -> Vec<bool> {
        let heard = self.heard.iter().filter_map(|event| match event {
            AutomationEvent::Unreadable(is_unreadable) => Some(*is_unreadable),
            _ => None,
        });
        heard.collect()
    }

    fn go_on(&mut self) {
        while let Some(request) = self.automation.next_for_devices() {
            match request {
                ControlRequest::Switch { id, thing, on } => {
                    self.asked.push((id, thing.name, on));
                }
                ControlRequest::KeepRule { .. } | ControlRequest::Resume { .. } => {
                    self.rules.push(request);
                }
                ControlRequest::Keep { data, last, .. } => {
                    self.keeping.extend(data);
                    if last {
                        self.unsaved += 1;
                        self.kept.push(core::mem::take(&mut self.keeping));
                    }
                }
            }
        }
        let mut is_telling = false;
        while let Some(event) = self.automation.next_for_chat(self.time) {
            let is_group = matches!(
                event,
                AutomationEvent::Group { .. } | AutomationEvent::Net { .. }
            );
            assert!(is_group || !is_telling, "nothing comes in between");
            match &event {
                AutomationEvent::Group { data, last } => {
                    assert!(data.len() <= MAX_TEXT);
                    if let Some(group) = self.arriving.add::<KnownGroup>(data, *last) {
                        let group = group.expect("a group");
                        self.groups.insert(group.number, group);
                    }
                }
                AutomationEvent::GroupGone(number) => {
                    assert!(self.groups.remove(number).is_some(), "the chat knew it");
                }
                AutomationEvent::Net { data, last } => {
                    assert!(data.len() <= MAX_TEXT);
                    if let Some(net) = self.arriving.add::<(u32, Net)>(data, *last) {
                        let (number, net) = net.expect("a net");
                        self.nets.insert(number, net);
                    }
                }
                AutomationEvent::NetGone(number) => {
                    assert!(self.nets.remove(number).is_some(), "the chat knew it");
                    let mut plans = self.plans.values();
                    assert!(
                        plans.all(|known| known.plan.net != *number),
                        "they go first"
                    );
                    let mut views = self.views.values();
                    assert!(views.all(|view| view.net != *number), "they go first");
                }
                AutomationEvent::Plan(known) => {
                    assert!(
                        self.nets.contains_key(&known.plan.net),
                        "its net comes first"
                    );
                    let old = self.plans.insert(known.number, known.clone());
                    assert_ne!(old.as_ref(), Some(known), "that is no news");
                }
                AutomationEvent::PlanGone(number) => {
                    assert!(self.plans.remove(number).is_some(), "the chat knew it");
                }
                AutomationEvent::View { number, view } => {
                    assert!(self.nets.contains_key(&view.net), "its net comes first");
                    self.views.insert(*number, view.clone());
                }
                AutomationEvent::ViewGone(number) => {
                    assert!(self.views.remove(number).is_some(), "the chat knew it");
                }
                AutomationEvent::NetDevice(device) => {
                    self.devices.insert(device.owner, device.clone());
                }
                AutomationEvent::NetDeviceGone(owner) => {
                    assert!(self.devices.remove(owner).is_some(), "the chat knew it");
                }
                AutomationEvent::Devices(state) => self.state = Some(*state),
                AutomationEvent::Thing(thing) => {
                    self.things.insert(thing.id.clone(), thing.clone());
                }
                AutomationEvent::Gone(id) => {
                    assert!(self.things.remove(id).is_some(), "the chat knew it");
                }
                AutomationEvent::Sensor(sensor) => {
                    self.sensors.insert(sensor.id.clone(), sensor.clone());
                }
                AutomationEvent::SensorGone(id) => {
                    assert!(self.sensors.remove(id).is_some(), "the chat knew it");
                }
                _ => {}
            }
            self.heard.push(event);
            is_telling = self.automation.is_telling_group();
        }
    }

    fn tell(&mut self, event: ControlEvent) -> Option<Note> {
        self.time += Duration::from_secs(1);
        let note = self.automation.devices(event, self.time);
        self.go_on();
        if self.is_busy {
            self.look();
        }
        note
    }

    fn look(&mut self) {
        self.looked.extend(self.automation.look(self.time));
        self.go_on();
    }

    fn measure(&mut self, name: &str, on: Option<bool>) -> Option<Note> {
        self.tell(ControlEvent::Thing(output(name, on)))
    }

    /// The chat wants it, and device management gets this number.
    fn want(&mut self, asked: u32, name: &str, on: bool) -> u32 {
        let thing = id(name);
        let request = AutomationRequest::Switch {
            id: asked,
            thing,
            on,
        };
        assert_eq!(self.automation.chat(request, self.time), None);
        self.go_on();
        let (number, thing, wanted) = self.asked.last().unwrap();
        assert_eq!((thing.as_str(), *wanted), (name, on));
        *number
    }

    /// Switches as device management does: first the state, then the answer.
    fn switch(&mut self, name: &str, on: bool) {
        let id = self.want(1, name, on);
        self.measure(name, Some(on));
        self.tell(ControlEvent::Switched { id, on });
    }

    /// Device management answers each state that it got until now.
    fn save(&mut self, is_saved: bool) -> Option<Note> {
        let states = 0..core::mem::take(&mut self.unsaved);
        let notes = states.map(|_| self.automation.saved(is_saved, self.time));
        let note = notes.fold(None, Option::or);
        self.go_on();
        note
    }

    /// Each answer to a choice, and whether it was a yes.
    fn answers(&self) -> Vec<(u32, bool)> {
        let answers = self.heard.iter().filter_map(|event| match event {
            AutomationEvent::Chosen { id } => Some((*id, true)),
            AutomationEvent::NotChosen { id } => Some((*id, false)),
            _ => None,
        });
        answers.collect()
    }

    fn fail(&mut self, id: u32, problem: ControlProblem) {
        self.tell(ControlEvent::Failed { id, problem });
    }

    fn refused(&mut self, name: &str) -> ControlProblem {
        self.heard.clear();
        let request = AutomationRequest::Switch {
            id: 9,
            thing: id(name),
            on: true,
        };
        self.automation.chat(request, self.time);
        self.go_on();
        match self.heard.as_slice() {
            [AutomationEvent::Failed { id: 9, problem }] => *problem,
            other => panic!("{other:?}"),
        }
    }

    /// Desired, reported, and whether it was changed elsewhere, as the chat knows it.
    fn states(&self, name: &str) -> (Option<bool>, Option<bool>, bool) {
        let thing = &self.things[&id(name)];
        let is_elsewhere = thing.changed_elsewhere.is_some();
        (thing.desired, thing.reported, is_elsewhere)
    }

    fn names(&self) -> Vec<&str> {
        self.things.keys().map(|id| id.name.as_str()).collect()
    }
}

const ON: Option<bool> = Some(true);
const OFF: Option<bool> = Some(false);

#[test]
fn the_chat_hears_the_state_first_and_is_ready_after_all_things() {
    let mut home = Home::empty();
    assert_eq!(home.state, Some(DevicesState::Missing));
    home.start_devices(&["fan", "light"], OFF);
    assert_eq!(home.state, Some(DevicesState::Active));
    assert_eq!(home.states("light"), (None, OFF, false));
    let light = &home.things[&id("light")];
    assert_eq!(light.from, "balcony");
    assert_eq!(light.room.as_deref(), Some("Garden"));

    // The next chat learns the same, and that it has all things comes after them. The nets
    // and their devices follow.
    home.heard.clear();
    home.connect_chat();
    let missing = AutomationEvent::Devices(DevicesState::Missing);
    let active = AutomationEvent::Devices(DevicesState::Active);
    assert_eq!(home.heard.first(), Some(&missing));
    assert_eq!(home.heard[3], active);
    assert!(matches!(
        home.heard[4..],
        [AutomationEvent::NetDevice(_), AutomationEvent::Net { .. }]
    ));
}

#[test]
fn nothing_new_is_not_told_again() {
    let mut home = Home::with(&["light"]);
    home.measure("light", OFF);
    home.tell(ControlEvent::Complete);
    home.tell(ControlEvent::Active(true));
    assert!(home.heard.is_empty());
}

#[test]
fn a_passive_evolos_says_so_and_switches_nothing() {
    let mut home = Home::with(&["light"]);
    let note = home.tell(ControlEvent::Active(false));
    assert_eq!(note, Some(Note::Devices(DevicesState::Passive, 1)));
    assert_eq!(home.state, Some(DevicesState::Passive));
    assert_eq!(home.refused("light"), ControlProblem::Passive);
    assert!(home.asked.is_empty());
}

#[test]
fn a_wish_is_carried_out_and_its_state_comes_before_the_answer() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1 << 31, "light", true);
    home.measure("light", ON);
    home.tell(ControlEvent::Switched {
        id: number,
        on: true,
    });
    let answer = AutomationEvent::Switched {
        id: 1 << 31,
        on: true,
    };
    assert_eq!(home.heard.last(), Some(&answer));
    assert_eq!(home.states("light"), (ON, ON, false));
}

#[test]
fn an_answer_does_not_wait_for_other_things() {
    let mut home = Home::with(&["fan", "light"]);
    let number = home.want(5, "light", true);
    let (automation, now) = (&mut home.automation, home.time);
    for name in ["fan", "light"] {
        automation.devices(ControlEvent::Thing(output(name, ON)), now);
    }
    let answer = ControlEvent::Switched {
        id: number,
        on: true,
    };
    automation.devices(answer, now);
    home.heard.clear();
    home.go_on();
    let [
        AutomationEvent::Thing(light),
        AutomationEvent::Switched { id: 5, on: true },
        AutomationEvent::Thing(fan),
    ] = home.heard.as_slice()
    else {
        panic!("{:?}", home.heard);
    };
    assert_eq!((light.id.clone(), fan.id.clone()), (id("light"), id("fan")));
}

#[test]
fn what_somebody_else_switched_is_noticed_once() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    assert_eq!(home.measure("light", OFF), Some(Note::ChangedElsewhere));
    let since = home.things[&id("light")].changed_elsewhere;
    assert_eq!(since, Some(home.time));
    assert_eq!(home.states("light"), (None, OFF, true));
    // Automation wants nothing any more, so nothing else is a change.
    for on in [ON, OFF] {
        assert_eq!(home.measure("light", on), None);
        assert_eq!(home.things[&id("light")].changed_elsewhere, since);
    }
    home.switch("light", true);
    assert_eq!(home.states("light"), (ON, ON, false));
}

#[test]
fn what_automation_never_switched_was_not_changed_elsewhere() {
    let mut home = Home::with(&["light"]);
    for on in [ON, OFF, None, ON] {
        assert_eq!(home.measure("light", on), None);
        assert_eq!(home.states("light"), (None, on, false));
    }
}

#[test]
fn an_unknown_state_is_no_change() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    for on in [None, ON, None] {
        assert_eq!(home.measure("light", on), None);
        assert_eq!(home.states("light"), (ON, on, false));
    }
    // It was on before the pause, and somebody switched it meanwhile.
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (None, OFF, true));
}

/// Measured at the last visit, and nobody knows whether it is still so.
fn old(on: bool, at: u64) -> ControlEvent {
    let measured = Some(Duration::from_secs(at));
    ControlEvent::Thing(DeviceThing {
        measured,
        ..output("light", Some(on))
    })
}

#[test]
fn an_old_state_is_shown_with_its_time_and_is_never_a_change() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    // From before the wish, or from after it: only the next visit knows it.
    for on in [true, false, true] {
        assert_eq!(home.tell(old(on, 7)), None);
        assert_eq!(home.states("light"), (ON, Some(on), false));
        let light = &home.things[&id("light")];
        assert_eq!(light.measured, Some(Duration::from_secs(7)));
    }
    home.tell(old(false, 8));
    assert_eq!(home.measure("light", OFF), Some(Note::ChangedElsewhere));
    assert_eq!(home.states("light"), (None, OFF, true));
    assert_eq!(home.things[&id("light")].measured, None);
}

#[test]
fn an_old_state_says_nothing_about_a_wish() {
    // Nobody knows whether this wish worked, and the state is older.
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    home.fail(number, ControlProblem::Unconfirmed);
    home.tell(old(true, 1));
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (ON, OFF, false), "a fault");

    // It arrives while the wish is open.
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    home.tell(old(false, 1));
    let answer = ControlEvent::Switched {
        id: number,
        on: true,
    };
    assert_eq!(home.tell(answer), Some(Note::Measured(true)));
    assert_eq!(home.states("light"), (ON, OFF, false));
    // The same if a wish for it ends without anything new.
    let number = home.want(2, "light", false);
    home.fail(number, ControlProblem::Declined);
    assert_eq!(home.states("light"), (ON, OFF, false));
}

#[test]
fn no_time_is_left_if_device_management_is_gone() {
    let mut home = Home::with(&["light"]);
    home.tell(old(true, 3));
    home.automation.devices_lost(home.time);
    home.go_on();
    let light = &home.things[&id("light")];
    assert_eq!((light.reported, light.measured), (None, None));
}

#[test]
fn nothing_is_compared_while_a_wish_is_open() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    let number = home.want(2, "light", false);
    // The state comes before the answer.
    assert_eq!(home.measure("light", OFF), None);
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.tell(ControlEvent::Switched {
        id: number,
        on: false,
    });
    assert_eq!(home.states("light"), (OFF, OFF, false));

    // The same with two wishes for one thing.
    let first = home.want(3, "light", true);
    let second = home.want(4, "light", false);
    home.measure("light", OFF);
    let answer = ControlEvent::Switched {
        id: first,
        on: true,
    };
    home.tell(answer);
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.tell(ControlEvent::Switched {
        id: second,
        on: false,
    });
    assert_eq!(home.states("light"), (OFF, OFF, false));
}

#[test]
fn a_wish_that_did_not_reach_the_device_changes_nothing() {
    for problem in [
        ControlProblem::Declined,
        ControlProblem::Busy,
        ControlProblem::NotAllowed,
        ControlProblem::Passive,
        ControlProblem::Unreachable,
        ControlProblem::Refused,
    ] {
        let mut home = Home::with(&["light"]);
        home.switch("light", true);
        let number = home.want(2, "light", false);
        home.fail(number, problem);
        assert_eq!(home.states("light"), (ON, ON, false), "{problem:?}");
        let answer = AutomationEvent::Failed { id: 2, problem };
        assert_eq!(home.heard.last(), Some(&answer));
    }
}

#[test]
fn a_change_during_a_question_counts_after_it() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    let number = home.want(2, "light", true);
    home.tell(ControlEvent::Waiting { id: number });
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.fail(number, ControlProblem::Declined);
    assert_eq!(home.states("light"), (None, OFF, true));
}

#[test]
fn a_wish_that_was_not_carried_out_is_a_fault_and_not_elsewhere() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    home.measure("light", OFF);
    let note = home.tell(ControlEvent::Switched {
        id: number,
        on: false,
    });
    assert_eq!(note, Some(Note::NotAsWanted));
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.measure("light", None);
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (ON, OFF, false));
    // It worked late. From now on, another state is a change.
    home.measure("light", ON);
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (None, OFF, true));
}

#[test]
fn an_unconfirmed_wish_is_desired_until_something_was_measured() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    home.fail(number, ControlProblem::Unconfirmed);
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.measure("light", OFF);
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.measure("light", ON);
    assert_eq!(home.states("light"), (ON, ON, false));
}

#[test]
fn a_state_from_before_the_wish_is_no_change() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    // Without the state first, the old one is still on the list.
    home.tell(ControlEvent::Switched {
        id: number,
        on: true,
    });
    assert_eq!(home.states("light"), (ON, OFF, false));
    home.measure("light", ON);
    assert_eq!(home.states("light"), (ON, ON, false));
}

#[test]
fn a_change_right_after_the_wish_is_noticed() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    // A rule was faster than the answer.
    home.measure("light", OFF);
    home.tell(ControlEvent::Switched {
        id: number,
        on: true,
    });
    assert_eq!(home.states("light"), (None, OFF, true));
}

#[test]
fn a_person_is_asked_once() {
    let mut home = Home::with(&["light"]);
    let id = home.want(3, "light", true);
    home.heard.clear();
    assert_eq!(home.tell(ControlEvent::Waiting { id }), Some(Note::Waiting));
    assert_eq!(home.tell(ControlEvent::Waiting { id }), None);
    assert_eq!(home.heard, [AutomationEvent::Waiting { id: 3 }]);
}

#[test]
fn desired_survives_a_restart_of_device_management() {
    let mut home = Home::with(&["fan", "light", "pump"]);
    home.switch("fan", true);
    home.switch("light", true);
    home.automation.devices_lost(home.time);
    home.go_on();
    assert_eq!(home.state, Some(DevicesState::Missing));
    assert_eq!(home.states("light"), (ON, None, false));
    let light = &home.things[&id("light")];
    assert!(!light.is_reached && !light.may_switch);
    assert_eq!(home.refused("light"), ControlProblem::Unreachable);

    // The pump went meanwhile, and somebody switched the light.
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.measure("fan", ON);
    home.measure("light", OFF);
    assert_eq!(home.names(), ["fan", "light", "pump"]);
    assert_eq!(home.state, Some(DevicesState::Missing));
    home.tell(ControlEvent::Complete);
    assert_eq!(home.names(), ["fan", "light"]);
    assert_eq!(home.state, Some(DevicesState::Active));
    assert_eq!(home.states("fan"), (ON, ON, false));
    assert_eq!(home.states("light"), (None, OFF, true));
}

#[test]
fn each_wish_gets_an_answer_if_device_management_restarts() {
    let mut home = Home::with(&["light"]);
    let mut all = Vec::new();
    for asked in 0..MAX_WISHES as u32 + 2 {
        let request = AutomationRequest::Switch {
            id: asked,
            thing: id("light"),
            on: true,
        };
        all.push(home.automation.chat(request, home.time));
        home.go_on();
    }
    assert!(all.iter().all(Option::is_none));
    assert_eq!(home.asked.len(), MAX_WISHES);
    home.heard.clear();
    let old = home.asked[0].0;
    home.start_devices(&["light"], OFF);

    let answers = home.heard.iter().filter_map(|event| match event {
        AutomationEvent::Failed { id, problem } => Some((*id, *problem)),
        _ => None,
    });
    let expected = (0..MAX_WISHES as u32 + 2).map(|id| {
        let was_sent = id < MAX_WISHES as u32;
        let problem = if was_sent {
            ControlProblem::Unconfirmed
        } else {
            ControlProblem::Unreachable
        };
        (id, problem)
    });
    assert!(answers.eq(expected));
    // An old answer on the new channel means nothing.
    assert_eq!(
        home.tell(ControlEvent::Switched { id: old, on: true }),
        None
    );
    assert_eq!(home.states("light"), (ON, OFF, false));
}

#[test]
fn a_new_chat_gets_no_old_answers() {
    let mut home = Home::with(&["light"]);
    for asked in 0..MAX_WISHES as u32 + 2 {
        let request = AutomationRequest::Switch {
            id: asked,
            thing: id("light"),
            on: true,
        };
        home.automation.chat(request, home.time);
    }
    home.go_on();
    home.connect_chat();
    home.heard.clear();
    home.measure("light", ON);
    for (id, _, on) in home.asked.clone() {
        home.tell(ControlEvent::Switched { id, on });
    }
    // What was sent still happened, and the rest is never sent.
    assert_eq!(home.asked.len(), MAX_WISHES);
    let is_thing = |event: &AutomationEvent| matches!(event, AutomationEvent::Thing(_));
    assert!(home.heard.iter().all(is_thing));
    assert_eq!(home.states("light"), (ON, ON, false));
}

#[test]
fn more_wishes_wait_for_their_turn() {
    let mut home = Home::with(&["light"]);
    let request = |id| AutomationRequest::Switch {
        id,
        thing: self::id("light"),
        on: true,
    };
    for asked in 0..MOST_WISHES as u32 {
        assert_eq!(home.automation.chat(request(asked), home.time), None);
    }
    let busy = Note::NotSwitched(ControlProblem::Busy);
    assert_eq!(home.automation.chat(request(99), home.time), Some(busy));
    home.go_on();
    for done in 0..MOST_WISHES {
        assert_eq!(home.asked.len(), (done + MAX_WISHES).min(MOST_WISHES));
        let (id, _, on) = home.asked[done].clone();
        home.tell(ControlEvent::Switched { id, on });
    }
    let answers = home.heard.iter().filter_map(|event| match event {
        AutomationEvent::Switched { id, .. } => Some(*id),
        _ => None,
    });
    assert!(answers.eq(0..MOST_WISHES as u32));
    home.want(100, "light", false);
}

#[test]
fn a_wish_without_sense_never_reaches_device_management() {
    let mut home = Home::with(&["light"]);
    let mut contact = output("window", OFF);
    contact.kind = ThingKind::Contact;
    home.tell(ControlEvent::Thing(contact));
    assert_eq!(home.refused("window"), ControlProblem::NotAnOutput);
    assert_eq!(home.refused("door"), ControlProblem::Unknown);
    assert_eq!(home.refused(&"x".repeat(900)), ControlProblem::Unknown);
    assert!(home.asked.is_empty());
}

#[test]
fn answers_to_nothing_are_ignored() {
    let mut home = Home::with(&["light"]);
    for id in [0, 1, u32::MAX] {
        assert_eq!(home.tell(ControlEvent::Waiting { id }), None);
        assert_eq!(home.tell(ControlEvent::Switched { id, on: true }), None);
        let problem = ControlProblem::Declined;
        assert_eq!(home.tell(ControlEvent::Failed { id, problem }), None);
    }
    assert!(home.heard.is_empty());
}

#[test]
fn a_thing_can_go_and_come_back() {
    let mut home = Home::with(&["light"]);
    let number = home.want(1, "light", true);
    home.tell(ControlEvent::Gone(id("light")));
    assert!(home.names().is_empty());
    home.tell(ControlEvent::Gone(id("light")));
    home.fail(number, ControlProblem::Unknown);
    let problem = ControlProblem::Unknown;
    let answer = AutomationEvent::Failed { id: 1, problem };
    assert_eq!(home.heard.last(), Some(&answer));
    home.measure("light", ON);
    assert_eq!(home.states("light"), (None, ON, false));
}

#[test]
fn an_output_that_became_a_contact_is_not_desired() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    let mut contact = output("light", OFF);
    contact.kind = ThingKind::Contact;
    assert_eq!(home.tell(ControlEvent::Thing(contact)), None);
    assert_eq!(home.states("light"), (None, OFF, false));
}

#[test]
fn a_slow_chat_only_gets_the_newest() {
    let mut home = Home::with(&["fan", "light"]);
    let (automation, now) = (&mut home.automation, home.time);
    for round in 0..1000 {
        let on = Some(round % 2 == 0);
        automation.devices(ControlEvent::Thing(output("light", on)), now);
        // The chat never heard of this one, so it does not hear that it is gone.
        automation.devices(ControlEvent::Thing(output("pump", on)), now);
        automation.devices(ControlEvent::Gone(id("pump")), now);
        // This one it knew.
        automation.devices(ControlEvent::Gone(id("fan")), now);
        automation.devices(ControlEvent::Thing(output("fan", on)), now);
    }
    automation.devices(ControlEvent::Thing(output("light", ON)), now);
    home.go_on();
    let [
        AutomationEvent::Gone(gone),
        AutomationEvent::Thing(fan),
        AutomationEvent::Thing(light),
    ] = home.heard.as_slice()
    else {
        panic!("{:?}", home.heard);
    };
    assert_eq!((gone, &fan.id), (&id("fan"), &id("fan")));
    assert_eq!((&light.id, light.reported), (&id("light"), ON));
}

#[test]
fn texts_and_things_have_a_limit() {
    let mut home = Home::with(&[]);
    let long = "\u{1F4A1}".repeat(200);
    let mut thing = output("light", OFF);
    thing.about.clone_from(&long);
    thing.device.clone_from(&long);
    thing.room = Some(long.clone());
    home.tell(ControlEvent::Thing(thing));
    let light = &home.things[&id("light")];
    assert_eq!(light.about.chars().count(), MAX_SAID);
    assert_eq!(light.from.len(), MAX_NAME);
    assert_eq!(light.room.as_ref().unwrap().len(), MAX_TAG);

    // Half a name would be another thing.
    assert_eq!(home.measure(&long, OFF), Some(Note::Ignored));
    assert_eq!(home.measure(&long, OFF), None);
    for number in 0..MAX_THINGS + 10 {
        home.measure(&format!("{number}"), OFF);
    }
    assert_eq!(home.things.len(), MAX_THINGS);
    // The ones on the list still change.
    home.measure("light", ON);
    assert_eq!(home.states("light").1, ON);

    // After a restart, all of them have other names.
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    for number in 0..MAX_THINGS {
        home.measure(&format!("new {number}"), OFF);
    }
    home.tell(ControlEvent::Complete);
    assert_eq!(home.things.len(), MAX_THINGS);
    assert!(home.names().iter().all(|name| name.starts_with("new")));
}

#[test]
fn the_log_says_how_many_things_there_are_once_it_is_quiet() {
    let mut home = Home::with(&["light"]);
    let note = |home: &mut Home, millis: u64| {
        let now = home.time + Duration::from_millis(millis);
        home.automation.look(now)
    };
    let ready = |count| Some(Note::Devices(DevicesState::Active, count));
    assert_eq!(home.automation.deadline(), None);
    home.measure("light", ON);
    assert_eq!(home.automation.deadline(), None, "it is as many as before");

    // A person accepts the functions of a new device.
    for name in ["fan", "pump", "window"] {
        home.measure(name, OFF);
        assert_eq!(note(&mut home, 999), None);
    }
    let end = home.time + Duration::from_secs(1);
    assert_eq!(home.automation.deadline(), Some(end));
    assert_eq!(note(&mut home, 1000), ready(4));
    assert_eq!(note(&mut home, 5000), None, "once");
    assert_eq!(home.automation.deadline(), None);

    // One goes and another one comes.
    home.tell(ControlEvent::Gone(id("fan")));
    home.measure("door", OFF);
    assert_eq!(note(&mut home, 1000), None);
    home.tell(ControlEvent::Gone(id("door")));
    assert_eq!(note(&mut home, 1000), ready(3));

    // After a new start, the line comes when it knows all of them.
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.measure("new", OFF);
    assert_eq!(note(&mut home, 5000), None);
    assert_eq!(home.tell(ControlEvent::Complete), ready(1));
    assert_eq!(note(&mut home, 5000), None);
}

#[test]
fn the_log_says_what_happens_and_no_names() {
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    let mut notes = vec![
        home.tell(ControlEvent::Active(true)),
        home.measure("light", OFF),
        home.tell(ControlEvent::Complete),
    ];
    let id = home.want(1, "light", true);
    notes.push(home.tell(ControlEvent::Waiting { id }));
    home.measure("light", ON);
    notes.push(home.tell(ControlEvent::Switched { id, on: true }));
    notes.push(home.measure("light", OFF));
    let id = home.want(2, "light", true);
    let problem = ControlProblem::Declined;
    notes.push(home.tell(ControlEvent::Failed { id, problem }));
    let lines: Vec<_> = notes
        .iter()
        .flatten()
        .map(|note| format!("{note}"))
        .collect();
    assert_eq!(
        lines,
        [
            "things: 1, ready",
            "a person has to agree first",
            "measured on",
            "something was changed elsewhere",
            "not switched: Declined",
        ]
    );
}

/// Whatever comes, and however late the chat reads it, the chat ends with the same
/// list and with one answer to each wish.
#[test]
fn the_chat_always_ends_with_the_same_list() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) % limit
    };
    let names = ["fan", "light", "pump"];
    for _ in 0..300 {
        let mut home = Home::with(&names);
        let mut wanted = Vec::new();
        for step in 0..200 {
            let name = names[random(3) as usize];
            let on = [None, OFF, ON][random(3) as usize];
            let (automation, now) = (&mut home.automation, Duration::from_secs(step));
            // Some of the numbers are not in use.
            let id = random(60) as u32;
            let event = match random(12) {
                0..=2 => ControlEvent::Thing(output(name, on)),
                3 => ControlEvent::Gone(self::id(name)),
                4 => ControlEvent::Waiting { id },
                5 => ControlEvent::Switched { id, on: on == ON },
                6 => {
                    let problem = ControlProblem::Unconfirmed;
                    ControlEvent::Failed { id, problem }
                }
                7 => ControlEvent::Active(random(8) != 0),
                8 => ControlEvent::Complete,
                9 if random(8) == 0 => {
                    automation.devices_connected(now);
                    continue;
                }
                10 => {
                    home.go_on();
                    continue;
                }
                _ => {
                    let thing = self::id(name);
                    let id = step as u32;
                    let on = on == ON;
                    automation.chat(AutomationRequest::Switch { id, thing, on }, now);
                    wanted.push(id);
                    continue;
                }
            };
            automation.devices(event, now);
        }
        home.automation.devices_lost(home.time);
        home.go_on();
        let list = home.automation.list();
        assert!(list.eq(home.things.values()));
        let mut answered: Vec<u32> = home.heard.iter().filter_map(last_answer).collect();
        answered.sort_unstable();
        assert_eq!(answered, wanted);
    }
}

fn last_answer(event: &AutomationEvent) -> Option<u32> {
    match event {
        AutomationEvent::Switched { id, .. } | AutomationEvent::Failed { id, .. } => Some(*id),
        _ => None,
    }
}

/// Device management ends while its question is open. Nobody has agreed.
#[test]
fn what_waited_for_a_person_is_not_desired() {
    let mut home = Home::with(&["heater"]);
    let id = home.want(1, "heater", true);
    home.tell(ControlEvent::Waiting { id });
    home.automation.devices_lost(home.time);
    home.start_devices(&["heater"], Some(false));
    let heater = &home.things[&self::id("heater")];
    assert_eq!((heater.desired, heater.reported), (None, Some(false)));
}

#[test]
fn a_wish_after_a_yes_can_have_arrived() {
    let mut home = Home::with(&["heater"]);
    let id = home.want(1, "heater", true);
    home.tell(ControlEvent::Waiting { id });
    // Device management asks the device only after a yes.
    home.fail(id, ControlProblem::Unconfirmed);
    assert_eq!(home.states("heater"), (ON, OFF, false));

    // What was desired before stays without a yes.
    let id = home.want(2, "heater", false);
    home.tell(ControlEvent::Waiting { id });
    home.heard.clear();
    home.automation.devices_lost(home.time);
    home.start_devices(&["heater"], OFF);
    let problem = ControlProblem::Unconfirmed;
    let failed = AutomationEvent::Failed { id: 2, problem };
    assert!(
        home.heard.contains(&failed),
        "the chat still gets an answer"
    );
    assert_eq!(home.states("heater"), (ON, OFF, false));
}
