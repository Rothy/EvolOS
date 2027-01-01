//! The real Automation on each EvolOS. What it says is the line in the log that
//! the test in QEMU waits for, and in the same order.

use std::collections::BTreeMap;

use super::*;
use evolos_automate::{Automation, Note};
use evolos_device::{Function, Functions, Kind, Pull};
use evolos_fake_device::THERMOMETER;
use evolos_protocol::{
    AutomationEvent, AutomationRequest, DevicesState, Group, KnownGroup, Member, Parts, Sensor,
    Tells, Thing, Use, Watched, in_parts,
};

use crate::apart::ToLeader;

struct Whole {
    home: Home,
    cells: Vec<Automation>,
    log: Vec<Vec<Note>>,
    /// What the views there show.
    lists: Vec<BTreeMap<ThingId, Thing>>,
    ends: Vec<Vec<Result<bool, ControlProblem>>>,
    sensors: Vec<BTreeMap<ThingId, Sensor>>,
    groups: Vec<BTreeMap<u32, KnownGroup>>,
    /// The parts of the next one.
    arriving: Vec<Parts>,
    /// Whether each choice of a person was saved.
    chosen: Vec<Vec<bool>>,
}

impl Whole {
    /// The lights can do harm.
    fn new(pcs: usize, things: usize) -> Whole {
        let mut whole = Whole {
            home: Home::with_pcs_and_things(pcs, things, true),
            cells: (0..pcs).map(|_| Automation::default()).collect(),
            log: vec![Vec::new(); pcs],
            lists: vec![BTreeMap::new(); pcs],
            ends: vec![Vec::new(); pcs],
            sensors: vec![BTreeMap::new(); pcs],
            groups: vec![BTreeMap::new(); pcs],
            arriving: (0..pcs).map(|_| Parts::default()).collect(),
            chosen: vec![Vec::new(); pcs],
        };
        for thing in 0..things {
            let device = whole.home.things[thing].0.key();
            let harm = Harm::Possible;
            let about = "a heater".into();
            let function = LIGHT.into();
            let said = Said { about, harm };
            let request = DevicesRequest::Say {
                device,
                function,
                said,
            };
            whole.home.ask(0, request);
        }
        for at in 0..pcs {
            whole.start(at);
        }
        for (at, name) in (1..pcs).zip(["Kitchen", "Attic"]) {
            whole.home.join(at, name);
        }
        whole.pass(2);
        whole
    }

    /// The cell `automate` there is new, and the view too.
    fn start(&mut self, at: usize) {
        let now = self.home.now_of(at);
        self.cells[at] = Automation::default();
        self.cells[at].devices_connected(now);
        self.cells[at].chat_connected(now);
        self.lists[at].clear();
        self.sensors[at].clear();
        self.groups[at].clear();
        self.arriving[at] = Parts::default();
        let effects = self.home.pcs[at].center.control_connected();
        self.home.follow(at, effects);
    }

    fn switch_on(&mut self, at: usize) {
        self.home.switch_on(at);
        self.home.connect_things(at);
        self.start(at);
    }

    /// One round of the cells there. Returns whether anything was new.
    fn round(&mut self, at: usize) -> bool {
        let now = self.home.now_of(at);
        let cell = &mut self.cells[at];
        let mut is_new = false;
        let effects = self.home.pcs[at].center.go_on(now);
        let is_seen = |effect: &Effect| matches!(effect, Effect::Chat(_) | Effect::Note(_));
        is_new |= !effects.iter().all(is_seen);
        self.home.follow(at, effects);
        is_new |= self.home.read_files(at);
        while let Some(event) = self.home.pcs[at].center.next_control() {
            is_new = true;
            self.log[at].extend(cell.devices(event, now));
        }
        while self.home.pcs[at].center.hears_control()
            && let Some(request) = cell.next_for_devices()
        {
            is_new = true;
            let effects = self.home.pcs[at].center.control(request, now);
            self.home.follow(at, effects);
        }
        while let Some(event) = cell.next_for_chat(now) {
            match event {
                AutomationEvent::Devices(_)
                | AutomationEvent::Waiting { .. }
                | AutomationEvent::Unreadable(_)
                // No test here looks at the nets.
                | AutomationEvent::Net { .. }
                | AutomationEvent::NetGone(_)
                | AutomationEvent::Plan(_)
                | AutomationEvent::PlanGone(_)
                | AutomationEvent::View { .. }
                | AutomationEvent::ViewGone(_)
                | AutomationEvent::NetDevice(_)
                | AutomationEvent::NetDeviceGone(_) => {}
                AutomationEvent::Thing(thing) => {
                    self.lists[at].insert(thing.id.clone(), thing);
                }
                AutomationEvent::Gone(id) => {
                    self.lists[at].remove(&id);
                }
                AutomationEvent::Switched { on, .. } => self.ends[at].push(Ok(on)),
                AutomationEvent::Failed { problem, .. } => self.ends[at].push(Err(problem)),
                AutomationEvent::Sensor(sensor) => {
                    self.sensors[at].insert(sensor.id.clone(), sensor);
                }
                AutomationEvent::SensorGone(id) => {
                    self.sensors[at].remove(&id);
                }
                AutomationEvent::Group { data, last } => {
                    if let Some(group) = self.arriving[at].add::<KnownGroup>(&data, last) {
                        let group = group.expect("a group");
                        self.groups[at].insert(group.number, group);
                    }
                }
                AutomationEvent::GroupGone(number) => {
                    self.groups[at].remove(&number);
                }
                AutomationEvent::Chosen { .. } => self.chosen[at].push(true),
                AutomationEvent::NotChosen { .. } => self.chosen[at].push(false),
            }
        }
        self.log[at].extend(cell.look(now));
        is_new
    }

    fn settle(&mut self) {
        for _ in 0..5000 {
            let mut is_new = false;
            for at in 0..self.cells.len() {
                is_new |= self.home.pcs[at].is_on && self.round(at);
            }
            if !is_new {
                return;
            }
        }
        panic!("it never rests");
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

    /// A person presses a switch in the view there. Returns the number of the
    /// question that they see.
    fn press(&mut self, at: usize, thing: usize, on: bool) -> u32 {
        self.home.pcs[at].events.clear();
        let thing = self.light(thing);
        let now = self.home.now_of(at);
        let note = self.cells[at].chat(AutomationRequest::Switch { id: 1, thing, on }, now);
        assert_eq!(note, None);
        self.settle();
        let events = self.home.pcs[at].events.iter();
        let mut numbers = events.filter_map(|event| match event {
            DevicesEvent::Question(Some(question)) => Some(question.number),
            _ => None,
        });
        let number = numbers.next().expect("a question");
        assert_eq!(numbers.next(), None, "only one card");
        number
    }

    /// The same, and what the person says to it.
    fn switch(&mut self, at: usize, thing: usize, on: bool, agreed: bool) {
        let number = self.press(at, thing, on);
        self.ask(at, DevicesRequest::Answer { number, agreed });
    }

    fn log(&mut self, at: usize) -> Vec<Note> {
        core::mem::take(&mut self.log[at])
    }

    fn ends(&mut self, at: usize) -> Vec<Result<bool, ControlProblem>> {
        core::mem::take(&mut self.ends[at])
    }

    /// Desired and reported, and whether something else changed it.
    fn shown(&self, at: usize, thing: usize) -> (Option<bool>, Option<bool>, bool) {
        let thing = &self.lists[at][&self.light(thing)];
        let is_elsewhere = thing.changed_elsewhere.is_some();
        (thing.desired, thing.reported, is_elsewhere)
    }
}

const READY: Note = Note::Devices(DevicesState::Active, 1);
const NOT_HERE: Note = Note::Devices(DevicesState::Passive, 1);

/// The same as `tests/qemu/apart.py`.
#[test]
fn another_computer_runs_automation_and_is_switched_off() {
    let mut whole = Whole::new(2, 1);
    assert_eq!(whole.log(0).last(), Some(&READY));
    assert_eq!(whole.log(1).last(), Some(&NOT_HERE));
    whole.run_on(0, 1);
    assert_eq!(whole.log(0), [NOT_HERE]);
    assert_eq!(whole.log(1).last(), Some(&READY));

    whole.switch(1, 0, true, false);
    assert_eq!(whole.ends(1), [Err(ControlProblem::Declined)]);
    assert!(!whole.is_on(0));
    assert_eq!(whole.shown(1, 0), (None, Some(false), false));
    whole.log(1);
    whole.switch(1, 0, true, true);
    assert_eq!(whole.ends(1), [Ok(true)]);
    assert_eq!(whole.log(1), [Note::Waiting, Note::Measured(true)]);
    assert!(whole.is_on(0));
    assert_eq!(whole.shown(1, 0), (Some(true), Some(true), false));
    assert_eq!(whole.shown(0, 0), (None, None, false), "it runs there");
    whole.pass(15);
    assert_eq!(whole.home.record(0), whole.home.record(1));

    // It loses its power while the card is open.
    let number = whole.press(1, 0, false);
    whole.home.switch_off(1);
    whole.pass(1);
    let agreed = true;
    whole.ask(0, DevicesRequest::Answer { number, agreed });
    assert!(whole.is_on(0), "nobody agreed");

    // The devices never need Automation.
    let device = whole.home.things[0].0.key();
    let function = LIGHT.into();
    let order = DevicesRequest::Switch {
        id: 5,
        device,
        function,
        on: false,
        agreed,
    };
    whole.ask(0, order);
    assert!(!whole.is_on(0));

    whole.log(1);
    whole.switch_on(1);
    whole.pass(60);
    let log = whole.log(1);
    let order = [Note::Remembers(1, 0), Note::ChangedElsewhere, READY];
    let known: Vec<_> = log.iter().filter(|note| order.contains(note)).collect();
    assert_eq!(known, order.iter().collect::<Vec<_>>(), "{log:?}");
    assert!(!log.contains(&Note::Waiting), "it only compares");
    assert_eq!(whole.shown(1, 0), (None, Some(false), true));
    assert!(!whole.is_on(0));

    whole.home.switch_off(1);
    whole.pass(1);
    whole.log(0);
    whole.run_on(0, 0);
    let log = whole.log(0);
    assert!(matches!(log[..], [READY, Note::Remembers(..)]), "{log:?}");
    assert!(!whole.is_on(0));
    whole.switch(0, 0, true, true);
    assert_eq!(whole.ends(0), [Ok(true)]);
    assert!(whole.is_on(0));

    // It was named still when it lost its power.
    whole.log(1);
    whole.switch_on(1);
    whole.pass(60);
    let log = whole.log(1);
    assert_eq!(log.last(), Some(&NOT_HERE));
    assert!(!log.contains(&READY) && !log.contains(&Note::Waiting));
    assert!(whole.is_on(0), "it switches nothing");
    assert_eq!(whole.shown(0, 0), (Some(true), Some(true), false));
}

/// What was wanted goes along with the devices and with Automation, and after a
/// restart of either cell it is there again.
#[test]
fn what_was_wanted_goes_wherever_automation_goes() {
    let mut whole = Whole::new(3, 2);
    whole.switch(0, 0, true, true);
    let wanted = (Some(true), Some(true), false);
    assert_eq!(whole.shown(0, 0), wanted);
    let [_, kitchen, attic] = [0, 1, 2].map(|at| whole.home.own_key(at));

    // With the devices, planned.
    whole.ask(0, DevicesRequest::ChangeActive(kitchen));
    whole.pass(10);
    assert_eq!(whole.shown(1, 0), wanted);
    assert_eq!(whole.shown(0, 0), (None, None, false));
    // Apart from them.
    whole.run_on(1, 2);
    whole.pass(10);
    assert_eq!(whole.shown(2, 0), wanted);
    assert_eq!(whole.shown(1, 0), (None, None, false));
    whole.switch(2, 1, true, true);
    assert_eq!(whole.ends(2), [Ok(true)]);
    whole.pass(15);
    // The cell there starts again.
    whole.start(2);
    whole.pass(1);
    assert_eq!([0, 1].map(|thing| whole.shown(2, thing)), [wanted; 2]);
    // The one with the devices has no power any more.
    whole.home.switch_off(1);
    whole.pass(60);
    assert_eq!(whole.shown(2, 0), (Some(true), None, false));
    whole.ask(2, DevicesRequest::TakeOver);
    whole.pass(30);
    assert_eq!([0, 1].map(|thing| whole.shown(2, thing)), [wanted; 2]);
    // And it comes back.
    whole.switch_on(1);
    whole.pass(60);
    let runs_on = |at: usize| whole.home.pcs[at].center.devices.seat().runs_on();
    assert_eq!([0, 1, 2].map(runs_on), [Some(attic); 3]);
    assert_eq!([0, 1].map(|thing| whole.shown(2, thing)), [wanted; 2]);
    assert_eq!(whole.shown(1, 0), (None, None, false));
    assert!(whole.is_on(0) && whole.is_on(1));
}

impl Whole {
    /// The PC starts, and its stick is too slow for the second file.
    fn restart_without_record(&mut self, at: usize) {
        self.home.switch_off(at);
        self.home.switch_on_without_record(at);
        self.home.connect_things(at);
        self.start(at);
        self.pass(5);
    }

    /// What the stick has for Automation is there after all.
    fn read_late(&mut self, at: usize, record: &[u8]) {
        let center = &mut self.home.pcs[at].center;
        assert_eq!(center.automation_loaded(record, true), Ok(true));
        self.pass(15);
    }

    fn restart(&mut self, at: usize) {
        self.home.switch_off(at);
        self.switch_on(at);
        self.pass(5);
    }

    /// Whoever took over the cell `automate` there wants this to be kept.
    fn keep(&mut self, at: usize, data: &[u8]) {
        let now = self.home.now_of(at);
        let data = data.into();
        let keep = ControlRequest::Keep {
            data,
            last: true,
            at_once: false,
        };
        let effects = self.home.pcs[at].center.control(keep, now);
        self.home.follow(at, effects);
        self.pass(15);
    }

    /// Another EvolOS says this to the first one, whatever its own cells say.
    fn claim(&mut self, from: usize, message: &ToLeader) {
        let leader = self.home.own_key(0);
        let data = postcard::to_allocvec(message).unwrap();
        let effects = self.home.pcs[from].center.say(leader, &data);
        assert!(!effects.is_empty(), "there is a line");
        self.home.follow(from, effects);
        self.settle();
    }

    /// A person switches the light on, and after a restart it is still wanted.
    fn assert_remembers(&mut self, at: usize) {
        self.switch(at, 0, true, true);
        self.pass(15);
        self.restart(at);
        assert_eq!(self.shown(at, 0), WANTED);
    }
}

/// The form of a version that this one cannot read.
const NEWER: u8 = STATE_FORM + 1;
const WANTED: (Option<bool>, Option<bool>, bool) = (Some(true), Some(true), false);

/// The storage tries again for as long as the stick is there, and a person does not
/// wait for that.
#[test]
fn what_is_read_late_is_known_and_nothing_is_written_over_it() {
    let mut whole = Whole::new(1, 2);
    whole.switch(0, 0, true, true);
    whole.switch(0, 1, true, true);
    whole.pass(15);
    let record = whole.home.record(0);
    whole.restart_without_record(0);
    assert_eq!(whole.shown(0, 0), (None, Some(true), false));
    whole.switch(0, 1, false, true);
    whole.read_late(0, &record);
    let off = (Some(false), Some(false), false);
    let shown = |whole: &Whole| [0, 1].map(|thing| whole.shown(0, thing));
    assert_eq!(shown(&whole), [WANTED, off], "the last switch is newer");
    whole.restart(0);
    assert_eq!(shown(&whole), [WANTED, off]);

    // The same if the stick has nothing yet.
    whole.restart_without_record(0);
    whole.switch(0, 1, true, true);
    whole.read_late(0, &[]);
    whole.restart(0);
    let expected = [(None, Some(true), false), WANTED];
    assert_eq!(shown(&whole), expected);
}

/// Nobody can say then that nothing was saved, and Automation still knows it.
#[test]
fn without_a_readable_stick_automation_keeps_what_it_knows() {
    let mut whole = Whole::new(1, 1);
    whole.restart_without_record(0);
    whole.switch(0, 0, true, true);
    whole.pass(15);
    // Only the cell `devices` starts again.
    whole.home.switch_off(0);
    whole.home.switch_on_without_record(0);
    whole.home.connect_things(0);
    let now = whole.home.now_of(0);
    whole.cells[0].devices_connected(now);
    let effects = whole.home.pcs[0].center.control_connected();
    whole.home.follow(0, effects);
    whole.pass(15);
    assert_eq!(whole.shown(0, 0), WANTED);
}

#[test]
fn a_late_record_that_names_another_evolos_keeps_its_notes() {
    let mut whole = Whole::new(2, 2);
    whole.run_on(0, 1);
    whole.switch(1, 0, true, true);
    whole.pass(15);
    let record = whole.home.record(0);
    whole.home.switch_off(1);
    whole.restart_without_record(0);
    // Nobody knows better, so it runs with the devices.
    whole.switch(0, 1, true, true);
    whole.read_late(0, &record);
    assert_eq!(whole.home.record(0), record);
    whole.switch_on(1);
    whole.pass(60);
    assert_eq!(whole.shown(1, 0), WANTED);
}

/// It would look like the state of a newer version, and nothing is written over
/// one.
#[test]
fn a_taken_over_automation_cannot_keep_the_next_one_from_remembering() {
    let mut whole = Whole::new(2, 1);
    whole.keep(0, &[NEWER]);
    whole.assert_remembers(0);
    whole.run_on(0, 1);
    whole.keep(1, &[NEWER, 0]);
    whole.assert_remembers(1);
}

/// The way out of a member that lies is to remove it, and then a person starts over.
#[test]
fn a_member_that_lied_cannot_block_automation_for_ever() {
    for is_moved_first in [false, true] {
        let mut whole = Whole::new(2, 1);
        whole.run_on(0, 1);
        whole.pass(5);
        let seat = whole.home.pcs[0].center.devices.seat();
        let number = seat.follower().unwrap().number();
        let stream = 700;
        whole.claim(1, &ToLeader::Begin { number, stream });
        let data = vec![NEWER];
        let last = true;
        whole.claim(1, &ToLeader::State { stream, data, last });
        whole.pass(15);
        if is_moved_first {
            whole.run_on(0, 0);
            whole.pass(5);
        }
        let kitchen = whole.home.own_key(1);
        whole.ask(0, DevicesRequest::RemoveManager(kitchen));
        whole.pass(5);
        let state = |whole: &Whole| {
            let seat = whole.home.pcs[0].center.devices.seat();
            seat.follower().unwrap().state().to_vec()
        };
        whole.switch(0, 0, true, true);
        whole.pass(15);
        assert_eq!(state(&whole), [NEWER], "nobody has given it up");
        whole.switch(0, 0, false, true);
        whole.ask(0, DevicesRequest::StartAutomationOver);
        assert_ne!(state(&whole), [NEWER]);
        whole.assert_remembers(0);
        // What can be read is not thrown away by that.
        let before = state(&whole);
        whole.ask(0, DevicesRequest::StartAutomationOver);
        assert_eq!(state(&whole), before);
        whole.restart(0);
        assert_eq!(whole.shown(0, 0), WANTED);
    }
}

/// It can be from an EvolOS that is only newer, and it is needed once this one is
/// updated.
#[test]
fn a_state_of_a_newer_version_stays_also_if_a_member_leaves() {
    let mut whole = Whole::new(3, 1);
    let attic = whole.home.own_key(2);
    whole.home.switch_off(1);
    let newer = [&[1, 0, 0][..], &[2, NEWER, 9]].concat();
    whole.home.switch_off(0);
    let list = whole.home.pcs[0].center.devices.save();
    whole.home.switch_on_from(0, &list, &newer);
    whole.home.connect_things(0);
    whole.start(0);
    whole.pass(30);
    whole.switch(0, 0, true, true);
    whole.pass(15);
    assert_eq!(whole.home.record(0), newer);
    whole.ask(0, DevicesRequest::RemoveManager(attic));
    whole.switch(0, 0, false, true);
    whole.pass(15);
    assert_eq!(whole.home.record(0), newer);
}

const COLD: i32 = -18_000;

impl Whole {
    /// A person puts the first device into the freezer and accepts its sensor.
    fn with_thermometer(pcs: usize) -> Whole {
        let mut whole = Whole::new(pcs, 1);
        let board = &whole.home.things[0].0.board;
        board.plug(THERMOMETER);
        board.warm(COLD);
        whole.accept(Function {
            name: "sensors".try_into().unwrap(),
            pin: 4,
            kind: Kind::Bus { clock: 5 },
        });
        whole
    }

    /// The first device gets this function too, and a person accepts it.
    fn accept(&mut self, function: Function) {
        let functions = vec![crate::tests::output(LIGHT, PIN), function];
        let thing = &mut self.home.things[0].0;
        let described = Functions::from_slice(&functions).unwrap();
        thing.over_cable(Request::Describe(described));
        thing.board.set_firmware("0.8.0");
        thing.node.work();
        thing.node.work();
        let device = thing.key();
        self.pass(15);
        self.ask(0, DevicesRequest::Accept { device, functions });
        self.pass(35);
    }

    fn sensor(&self, at: usize) -> &Sensor {
        let mut asked = self.sensors[at].values().filter(|one| one.is_asked);
        let sensor = asked.next().expect("a sensor");
        assert!(asked.next().is_none(), "one question for a device");
        sensor
    }

    /// The driver of the sensor rounds.
    fn is_cold(&self, at: usize) -> bool {
        let value = self.sensor(at).thousandths;
        value.is_some_and(|value| value.abs_diff(COLD) <= 10)
    }

    /// Returns what the person hears within the seconds.
    fn choose(&mut self, at: usize, what_for: Option<Use>, seconds: u64) -> Vec<bool> {
        let sensor = self.sensor(at).id.clone();
        let choose = AutomationRequest::Choose {
            id: 7,
            sensor,
            what_for,
        };
        self.cells[at].chat(choose, self.home.now_of(at));
        self.pass(seconds);
        core::mem::take(&mut self.chosen[at])
    }
}

/// From the answer of a person to the stick and back, and to another EvolOS.
#[test]
fn what_a_sensor_is_for_is_saved_and_goes_along() {
    let mut whole = Whole::with_thermometer(2);
    assert!(whole.is_cold(0));
    assert_eq!(whole.sensor(0).what_for, None);
    assert_eq!(whole.choose(0, Some(Use::Freezer), 3), [true], "at once");
    assert_eq!(whole.sensor(0).what_for, Some(Use::Freezer));
    whole.restart(0);
    whole.pass(35);
    assert_eq!(whole.sensor(0).what_for, Some(Use::Freezer));
    assert_eq!(whole.sensor(0).watched, Watched::Well);

    whole.run_on(0, 1);
    whole.pass(35);
    assert_eq!(whole.sensor(1).what_for, Some(Use::Freezer));
    assert!(whole.is_cold(1));
    assert_eq!(whole.choose(1, None, 5), [true]);
    whole.restart(1);
    whole.pass(35);
    assert_eq!(whole.sensor(1).what_for, None);
}

#[test]
fn a_freezer_that_thaws_is_seen_from_the_other_evolos_too() {
    let mut whole = Whole::with_thermometer(2);
    whole.run_on(0, 1);
    whole.pass(35);
    assert_eq!(whole.choose(1, Some(Use::Freezer), 5), [true]);
    whole.home.things[0].0.board.warm(4_000);
    let minutes = (0..60).find(|_| {
        let device = &mut whole.home.things[0].0;
        for _ in 0..6 {
            device.board.pass(Duration::from_secs(10));
            device.node.work();
        }
        whole.pass(60);
        matches!(whole.sensor(1).watched, Watched::Alert { .. })
    });
    // The value has to stay for 20 minutes.
    let minutes = minutes.expect("an alert");
    assert!((19..=22).contains(&minutes), "{minutes}");
}

const WINDOW: &str = "window";
const WINDOW_PIN: u8 = 9;

impl Whole {
    /// The first device has a contact at a window, and the window is closed.
    fn with_window(pcs: usize) -> Whole {
        let mut whole = Whole::new(pcs, 1);
        whole.open_window(false);
        whole.accept(Function {
            name: WINDOW.try_into().unwrap(),
            pin: WINDOW_PIN,
            kind: Kind::Input {
                active_low: true,
                pull: Pull::Up,
            },
        });
        whole
    }

    /// A closed contact leads to the ground.
    fn open_window(&mut self, is_open: bool) {
        self.home.things[0].0.board.force(WINDOW_PIN, is_open);
    }

    /// Returns what the person hears within the seconds.
    fn say(&mut self, at: usize, request: AutomationRequest, seconds: u64) -> Vec<bool> {
        let now = self.home.now_of(at);
        let note = self.cells[at].chat(request, now);
        self.log[at].extend(note);
        self.pass(seconds);
        core::mem::take(&mut self.chosen[at])
    }

    fn save_group(&mut self, at: usize, number: Option<u32>, group: &Group) -> Vec<bool> {
        let parts = in_parts(group).into_iter();
        let requests = parts.map(|(data, last)| AutomationRequest::SaveGroup {
            id: 8,
            number,
            data,
            last,
        });
        requests.flat_map(|part| self.say(at, part, 5)).collect()
    }
}

/// From what a person says to the stick and back, and to another EvolOS.
#[test]
fn a_group_is_saved_and_watched_wherever_automation_goes() {
    let mut whole = Whole::with_window(2);
    let owner = whole.light(0).owner;
    let mut group = Group {
        name: "Downstairs".into(),
        members: vec![Member::Device(owner)],
        tells: Some(Tells::AfterAWhile),
        turned: Vec::new(),
    };
    let known = |whole: &Whole, at: usize| {
        let all = whole.groups[at].values();
        let all = all.map(|one| (one.number, one.group.clone(), one.watched));
        all.collect::<Vec<_>>()
    };
    assert_eq!(whole.save_group(0, None, &group), [true]);
    let expected = [(1, group.clone(), Watched::Well)];
    assert_eq!(known(&whole, 0), expected);
    assert!(whole.groups[1].is_empty(), "it runs with the devices");
    whole.restart(0);
    whole.pass(35);
    assert_eq!(known(&whole, 0), expected);

    // The other one takes it over, and changes it.
    whole.run_on(0, 1);
    whole.pass(35);
    assert!(whole.groups[0].is_empty());
    assert_eq!(known(&whole, 1), expected);
    whole.open_window(true);
    whole.pass(5 * 60);
    let watched = whole.groups[1][&1].watched;
    assert!(matches!(watched, Watched::Beyond { .. }), "{watched:?}");
    whole.pass(11 * 60);
    let watched = whole.groups[1][&1].watched;
    assert!(matches!(watched, Watched::Alert { .. }), "{watched:?}");
    whole.open_window(false);
    whole.pass(60);
    group.name = "Upstairs".into();
    assert_eq!(whole.save_group(1, Some(1), &group), [true]);
    whole.restart(1);
    whole.pass(35);
    assert_eq!(known(&whole, 1), [(1, group.clone(), Watched::Well)]);

    // Its number is never used again, wherever that is.
    let remove = AutomationRequest::RemoveGroup { id: 9, number: 1 };
    assert_eq!(whole.say(1, remove, 5), [true]);
    whole.run_on(0, 0);
    whole.pass(35);
    assert!(whole.groups.iter().all(BTreeMap::is_empty));
    assert_eq!(whole.save_group(0, None, &group), [true]);
    assert_eq!(known(&whole, 0), [(2, group, Watched::Well)]);
}
