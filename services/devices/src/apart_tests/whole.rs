//! The real Automation on each EvolOS. What it says is the line in the log that
//! the test in QEMU waits for, and in the same order.

use std::collections::BTreeMap;

use super::*;
use evolos_automate::{Automation, Note};
use evolos_protocol::{AutomationEvent, AutomationRequest, DevicesState, Thing};

struct Whole {
    home: Home,
    cells: Vec<Automation>,
    log: Vec<Vec<Note>>,
    /// What the views there show.
    lists: Vec<BTreeMap<ThingId, Thing>>,
    ends: Vec<Vec<Result<bool, ControlProblem>>>,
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
        self.home.read_files(at);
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
        while let Some(event) = cell.next_for_chat() {
            match event {
                AutomationEvent::Devices(_) | AutomationEvent::Waiting { .. } => {}
                AutomationEvent::Thing(thing) => {
                    self.lists[at].insert(thing.id.clone(), thing);
                }
                AutomationEvent::Gone(id) => {
                    self.lists[at].remove(&id);
                }
                AutomationEvent::Switched { on, .. } => self.ends[at].push(Ok(on)),
                AutomationEvent::Failed { problem, .. } => self.ends[at].push(Err(problem)),
            }
        }
        self.log[at].extend(cell.count(now));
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
        let note = self.cells[at].chat(AutomationRequest::Switch { id: 1, thing, on });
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
    let order = [Note::Remembers(1), Note::ChangedElsewhere, READY];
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
    assert!(matches!(log[..], [READY, Note::Remembers(_)]), "{log:?}");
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
