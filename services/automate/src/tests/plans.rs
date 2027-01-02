//! Plans, from what a person says until something is switched, and after a restart.

mod on_devices;

use evolos_protocol::{
    DeviceSensor, EVERY_DAY, Group, MAX_PLANS, Member, Plan, PlanDoes, PlanStart, PlanState, Side,
    Target, Tells, in_parts,
};

use super::*;
use crate::planned::{Planned, Still};

/// Monday, 11 January 2027, 06:00 in Berlin.
const MONDAY: u64 = 1_799_643_600;

fn contact(name: &str, on: Option<bool>) -> DeviceThing {
    DeviceThing {
        kind: ThingKind::Contact,
        is_reached: on.is_some(),
        may_switch: false,
        ..output(name, on)
    }
}

fn door(does: PlanDoes) -> Plan {
    Plan {
        net: 1,
        start: PlanStart::Contact {
            thing: id("door"),
            on: true,
        },
        between: None,
        target: Target::Output(id("lamp")),
        does,
        runs: true,
    }
}

fn at(minute: u16, does: PlanDoes) -> Plan {
    let days = EVERY_DAY;
    Plan {
        start: PlanStart::At { minute, days },
        ..door(does)
    }
}

/// Today at this minute.
fn once(minute: u16, does: PlanDoes) -> Plan {
    let day = (MONDAY / (24 * 60 * 60)) as u32;
    Plan {
        start: PlanStart::Once { day, minute },
        ..door(does)
    }
}

fn warm() -> Plan {
    Plan {
        start: PlanStart::Value {
            sensor: id("5F:temperature"),
            side: Side::Above,
            at: 25_000,
        },
        ..door(PlanDoes::TurnsOn)
    }
}

impl Home {
    /// A door that is off, a lamp and a fan.
    fn with_door(state: Option<&[u8]>) -> Home {
        let mut home = Home::empty();
        home.name_door(state, OFF);
        home.heard.clear();
        home
    }

    fn name_door(&mut self, state: Option<&[u8]>, lamp: Option<bool>) {
        self.automation.devices_connected(self.time);
        self.unsaved = 0;
        self.keeping.clear();
        self.tell(ControlEvent::Active(true));
        if let Some(state) = state {
            self.remember(state);
        }
        self.tell(ControlEvent::Thing(contact("door", OFF)));
        self.measure("lamp", lamp);
        self.measure("fan", OFF);
        self.tell(ControlEvent::Complete);
    }

    fn open(&mut self, on: bool) {
        self.tell(ControlEvent::Thing(contact("door", Some(on))));
    }

    fn save_plan(&mut self, id: u32, number: Option<u32>, plan: &Plan) -> Option<Note> {
        let plan = plan.clone();
        self.ask(AutomationRequest::SavePlan { id, number, plan })
    }

    /// A person made it, and it is saved.
    fn make_plan(&mut self, plan: &Plan) -> u32 {
        assert_eq!(self.save_plan(70, None, plan), None, "{plan:?}");
        assert!(matches!(self.save(true), Some(Note::Nets(..))));
        assert_eq!(self.answers().last(), Some(&(70, true)));
        *self.plans.keys().last().unwrap()
    }

    fn set_clock(&mut self, unix: u64) {
        self.ask(AutomationRequest::Zone("Europe/Berlin".into()));
        let started = unix * 1000 - self.time.as_millis() as u64;
        self.automation.set_clock(started, self.time);
        self.go_on();
    }

    /// Device management switches everything that it was asked for. Returns that.
    fn obey(&mut self) -> Vec<(String, bool)> {
        let mut done = Vec::new();
        while !self.asked.is_empty() {
            for (id, name, on) in core::mem::take(&mut self.asked) {
                self.measure(&name, Some(on));
                self.tell(ControlEvent::Switched { id, on });
                done.push((name, on));
            }
        }
        done
    }

    fn pass(&mut self, seconds: u64) -> Vec<(String, bool)> {
        let end = self.time + Duration::from_secs(seconds);
        let mut done = self.obey();
        while let Some(at) = self.automation.deadline().filter(|at| *at <= end) {
            self.time = self.time.max(at);
            self.look();
            done.extend(self.obey());
        }
        self.time = self.time.max(end);
        self.look();
        done.extend(self.obey());
        done
    }

    fn state_of(&self, number: u32) -> PlanState {
        self.plans[&number].state
    }

    fn result_of(&self, number: u32) -> Option<Option<Result<(), ControlProblem>>> {
        self.plans[&number].last.map(|last| last.result)
    }

    fn make_group_of(&mut self, names: &[&str]) {
        let mut members: Vec<_> = names.iter().map(|name| Member::Thing(id(name))).collect();
        members.sort();
        let group = Group {
            name: "Lights".into(),
            members,
            tells: Some(Tells::Never),
            turned: Vec::new(),
        };
        for (data, last) in in_parts(&group) {
            let number = None;
            self.ask(AutomationRequest::SaveGroup {
                id: 80,
                number,
                data,
                last,
            });
        }
        assert!(matches!(self.save(true), Some(Note::Groups(_))));
    }
}

fn lamp(on: bool) -> Vec<(String, bool)> {
    vec![("lamp".into(), on)]
}

#[test]
fn a_plan_counts_once_it_is_saved_and_is_there_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        assert_eq!(home.save_plan(1, None, &door(PlanDoes::TurnsOn)), None);
        let state = home.kept_once();
        assert_eq!(state[0], FORM_WITHOUT_VIEWS);
        home.open(true);
        assert!(home.asked.is_empty() && home.plans.is_empty());
        assert_eq!(home.save(true), Some(Note::Nets(1, 1)));
        let known = &home.plans[&1];
        assert_eq!(known.plan, door(PlanDoes::TurnsOn));
        assert_eq!((known.state, known.last), (PlanState::Ready, None));
        let told = |event: &AutomationEvent| matches!(event, AutomationEvent::Plan(_));
        let told = home.heard.iter().position(told);
        let answer = AutomationEvent::Chosen { id: 1 };
        let answer = home.heard.iter().position(|event| *event == answer);
        assert!(told.is_some() && answer > told);

        let mut home = Home::with_door(Some(&state));
        assert_eq!(home.plans[&1].plan, door(PlanDoes::TurnsOn));
        home.open(true);
        assert_eq!(home.result_of(1), Some(None), "it waits for the answer");
        assert_eq!(home.obey(), lamp(true));
        assert_eq!(home.result_of(1), Some(Some(Ok(()))));
        assert_eq!(home.states("lamp"), (ON, ON, false));
        home.kept.clear();
        home.ask(AutomationRequest::RemovePlan { id: 2, number: 1 });
        home.save(true);
        assert!(home.plans.is_empty() && home.answers() == [(2, true)]);
        let state = home.kept.pop().unwrap();
        assert_eq!(state[0], FORM_WITHOUT_VIEWS, "the number stays");
        let mut home = Home::with_door(Some(&state));
        assert_eq!(home.make_plan(&door(PlanDoes::TurnsOn)), 2);
    });
}

#[test]
fn a_plan_needs_its_things_in_its_net() {
    let mut home = Home::with_door(None);
    let start = |name: &str| PlanStart::Contact {
        thing: id(name),
        on: true,
    };
    let good = || door(PlanDoes::TurnsOn);
    let to = |target| Plan { target, ..good() };
    let bad = [
        Plan {
            start: start("lamp"),
            ..good()
        },
        Plan {
            start: start("nothing"),
            ..good()
        },
        to(Target::Output(id("door"))),
        to(Target::Output(id("nothing"))),
        to(Target::Group(1)),
        warm(),
        Plan { net: 2, ..good() },
        at(1440, PlanDoes::TurnsOn),
        at(0, PlanDoes::While),
    ];
    for (asked, plan) in (0..).zip(&bad) {
        let note = home.save_plan(asked, None, plan);
        assert_eq!(note, Some(Note::PlanNotSaved), "{plan:?}");
    }
    home.save_plan(9, Some(1), &good());
    home.ask(AutomationRequest::RemovePlan { id: 10, number: 1 });
    let all: Vec<_> = (0..11).map(|asked| (asked, false)).collect();
    assert_eq!(home.answers(), all);

    // What was there before can stay while a person changes the rest.
    home.make_plan(&good());
    let mut empty = Net::default();
    empty.put([7; 16], false, &[]);
    home.save_net(20, Some(1), &empty);
    home.save(true);
    assert_eq!(home.state_of(1), PlanState::NotInNet);
    home.heard.clear();
    let changed = door(PlanDoes::OnFor(5));
    assert_eq!(home.save_plan(1, Some(1), &changed), None);
    let other = to(Target::Output(id("fan")));
    assert!(home.save_plan(2, Some(1), &other).is_some());
    home.save(true);
    assert_eq!(home.plans[&1].plan, changed);
}

#[test]
fn a_net_takes_its_plans_with_it() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        let mut second = nets::kitchen();
        second.put([7; 16], true, &[]);
        assert_eq!(home.make_net(&second), 2);
        home.make_plan(&door(PlanDoes::TurnsOn));
        let other = Plan {
            net: 2,
            ..door(PlanDoes::TurnsOff)
        };
        home.make_plan(&other);
        // Before the slow chat hears that the first one is in the other net now, that one
        // is gone. The harness checks the order.
        let moved = Plan {
            net: 2,
            ..door(PlanDoes::TurnsOn)
        };
        home.automation.chat(
            AutomationRequest::SavePlan {
                id: 1,
                number: Some(1),
                plan: moved,
            },
            home.time,
        );
        let request = AutomationRequest::RemoveNet { id: 2, number: 1 };
        home.automation.chat(request, home.time);
        while home.automation.next_for_devices().is_some() {}
        home.automation.saved(true, home.time);
        home.go_on();
        assert_eq!((home.nets.len(), home.plans.len()), (1, 2));
        home.make_net(&Net::default());
        home.unsaved = 0;
        home.remove_net(3, 2);
        home.save(true);
        assert_eq!(home.plans.len(), 0);
        let state = home.kept.pop().unwrap();
        let home = Home::with_door(Some(&state));
        assert_eq!((home.nets.len(), home.plans.len()), (1, 0));
    });
}

#[test]
fn a_time_of_day_switches_and_the_zone_is_saved() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.make_plan(&at(6 * 60 + 30, PlanDoes::TurnsOn));
        assert_eq!(home.state_of(1), PlanState::NoTime);
        home.set_clock(MONDAY);
        assert_eq!(home.state_of(1), PlanState::Ready);
        assert_eq!(home.pass(29 * 60), []);
        let state = home.kept.pop().unwrap();
        assert_eq!(home.pass(60), lamp(true));

        // Without a chat, the zone is still known.
        let mut home = Home::with_door(Some(&state));
        assert_eq!(home.state_of(1), PlanState::NoTime);
        let started = MONDAY * 1000 - home.time.as_millis() as u64;
        home.automation.set_clock(started, home.time);
        assert_eq!(home.pass(31 * 60), lamp(true));
        // One that nobody knows is not taken.
        home.ask(AutomationRequest::Zone("Moon/Crater".into()));
        assert_eq!(home.state_of(1), PlanState::Ready);
    });
}

#[test]
fn a_plan_with_the_sun_needs_a_place_and_comes_back_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        let start = PlanStart::Sun {
            sets: false,
            after: 0,
            days: EVERY_DAY,
        };
        home.make_plan(&Plan {
            start,
            ..at(0, PlanDoes::TurnsOn)
        });
        home.set_clock(MONDAY);
        assert_eq!(home.state_of(1), PlanState::Ready);
        // UTC is a time, but no place.
        home.ask(AutomationRequest::Zone("UTC".into()));
        assert_eq!(home.state_of(1), PlanState::NoTime);
        home.ask(AutomationRequest::Zone("Europe/Berlin".into()));
        let state = home.kept.pop().unwrap();

        let mut home = Home::with_door(Some(&state));
        home.set_clock(MONDAY);
        assert_eq!(home.state_of(1), PlanState::Ready);
        // The sun rises at 08:12 there.
        assert_eq!(home.pass(2 * 3600), []);
        assert_eq!(home.pass(1800), lamp(true));
    });
}

#[test]
fn the_zone_is_saved_with_the_first_plan_and_not_before() {
    quiet_and_busy(|| {
        let zone = "Europe/Berlin";
        let [with, without] = [true, false].map(|has_zone| {
            let mut home = Home::with_door(None);
            if has_zone {
                home.ask(AutomationRequest::Zone(zone.into()));
                assert_eq!(home.kept, [[0; 0]; 0], "nothing else is there");
            }
            home.switch("lamp", true);
            let first = home.kept.last().unwrap().clone();
            home.make_group_of(&["lamp"]);
            (first, home.kept.last().unwrap().clone(), home)
        });
        assert_eq!((with.0[0], with.1[0]), (1, 3));
        assert_eq!((&with.0, &with.1), (&without.0, &without.1));

        let mut home = with.2;
        home.make_plan(&at(6 * 60 + 30, PlanDoes::TurnsOn));
        let state = home.kept.pop().unwrap();
        assert_eq!(state[0], 4);
        let has_zone = |state: &[u8]| {
            state
                .windows(zone.len())
                .any(|part| part == zone.as_bytes())
        };
        assert!(has_zone(&state));
    });
}

#[test]
fn a_single_time_goes_once_it_has_worked() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.set_clock(MONDAY);
        home.make_plan(&once(6 * 60 + 30, PlanDoes::TurnsOn));
        home.make_plan(&at(6 * 60 + 40, PlanDoes::TurnsOff));
        assert_eq!(home.state_of(1), PlanState::Ready);
        let before = home.kept.last().unwrap().clone();
        assert_eq!(home.pass(30 * 60), lamp(true));
        assert_eq!(
            home.plans.keys().collect::<Vec<_>>(),
            [&2],
            "the chat knows"
        );
        assert_eq!(home.pass(20 * 60), lamp(false));
        let after = home.kept.pop().unwrap();

        // It does not come back, and the number is not given again.
        let mut home = Home::with_door(Some(&after));
        home.set_clock(MONDAY + 3600);
        assert_eq!(home.plans.keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(home.make_plan(&door(PlanDoes::TurnsOn)), 3);

        // The power was gone at that time.
        let mut home = Home::with_door(Some(&before));
        assert_eq!(home.state_of(1), PlanState::NoTime);
        home.set_clock(MONDAY + 3600);
        assert_eq!(home.state_of(1), PlanState::Missed);
        assert_eq!(home.pass(3600), []);
        // Another time, and then it works.
        assert_eq!(
            home.save_plan(71, Some(1), &once(8 * 60 + 5, PlanDoes::TurnsOn)),
            None
        );
        home.save(true);
        assert_eq!(home.state_of(1), PlanState::Ready);
        assert_eq!(home.pass(300), lamp(true));
        assert_eq!(home.plans.keys().collect::<Vec<_>>(), [&2]);
    });
}

/// It needs no device, so nothing about one stands in its way.
#[test]
fn what_a_person_wants_to_hear_stays_until_they_remove_it() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.set_clock(MONDAY);
        let oven = Plan {
            target: Target::You("Look at the oven".into()),
            ..once(6 * 60 + 30, PlanDoes::Tells)
        };
        home.make_plan(&oven);
        assert_eq!(home.state_of(1), PlanState::Ready);
        assert_eq!(home.pass(3600), []);
        assert_eq!(home.state_of(1), PlanState::Ready);
        assert!(home.plans[&1].last.is_some());
        let kept = home.kept.last().unwrap().clone();
        let mut home = Home::with_door(Some(&kept));
        home.set_clock(MONDAY + 7200);
        assert_eq!(home.state_of(1), PlanState::Missed);
        assert_eq!(home.plans[&1].plan, oven);
    });
}

#[test]
fn what_is_on_goes_off_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.set_clock(MONDAY);
        home.make_plan(&door(PlanDoes::OnFor(600)));
        home.open(true);
        assert_eq!(home.obey(), lamp(true));
        assert_eq!(home.state_of(1), PlanState::Running);
        let state = home.kept.pop().unwrap();

        // A minute before its end, or long after it. The contact says the same as before.
        for (later, wait) in [(530, 100), (5000, 1)] {
            let mut home = Home::empty();
            home.time = Duration::from_secs(5);
            home.automation
                .set_clock((MONDAY + later) * 1000 - 5000, home.time);
            home.name_door(Some(&state), ON);
            assert_eq!(home.pass(wait), lamp(false), "{later}");
            assert_eq!(home.pass(3600), []);
            let state = home.kept.pop().unwrap();
            let mut home = Home::with_door(Some(&state));
            assert_eq!(home.pass(3600), [], "that is over");
        }
        // Somebody has switched it off meanwhile.
        let mut home = Home::empty();
        home.name_door(Some(&state), OFF);
        assert_eq!(home.pass(3600), []);
    });
}

/// The door is closed after the restart. Only what the plan had on goes off.
#[test]
fn a_lamp_of_a_person_stays_on_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.make_plan(&door(PlanDoes::While));
        home.save(true);
        let by_nobody = home.kept.pop().unwrap();
        home.open(true);
        assert_eq!(home.obey(), lamp(true));
        let by_plan = home.kept.pop().unwrap();
        for (state, expected) in [(by_nobody, vec![]), (by_plan, lamp(false).to_vec())] {
            let mut home = Home::empty();
            home.name_door(Some(&state), ON);
            assert_eq!(home.pass(3600), expected);
            // The line breaks as well.
            home.measure("lamp", ON);
            home.name_door(None, ON);
            assert_eq!(home.pass(3600), []);
        }
    });
}

/// The line breaks while it is on, and the state that comes back still has it.
#[test]
fn what_went_off_before_a_break_does_not_come_back() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.make_plan(&door(PlanDoes::OnFor(60)));
        home.open(true);
        home.obey();
        let state = home.kept.pop().unwrap();
        assert_eq!(home.pass(120), lamp(false));
        home.name_door(Some(&state), OFF);
        home.measure("lamp", ON);
        assert_eq!(home.pass(3600), [], "a person switched it on");
    });
}

#[test]
fn each_reason_is_told() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.make_group_of(&["lamp", "fan"]);
        home.make_plan(&door(PlanDoes::TurnsOn));
        let mut group = door(PlanDoes::TurnsOff);
        group.target = Target::Group(1);
        home.make_plan(&group);
        let states = |home: &Home| [home.state_of(1), home.state_of(2)];
        assert_eq!(states(&home), [PlanState::Ready; 2]);

        let changed = |change: &dyn Fn(&mut DeviceThing)| {
            let mut fan = output("fan", OFF);
            change(&mut fan);
            ControlEvent::Thing(fan)
        };
        home.tell(changed(&|fan| fan.is_reached = false));
        assert_eq!(states(&home), [PlanState::Ready, PlanState::TargetAway]);
        home.tell(changed(&|fan| fan.may_switch = false));
        assert_eq!(states(&home), [PlanState::Ready, PlanState::NotAllowed]);
        home.tell(changed(&|fan| fan.harm = Harm::Unknown));
        assert_eq!(states(&home), [PlanState::Ready, PlanState::MayHarm]);
        home.tell(ControlEvent::Thing(contact("door", None)));
        assert_eq!(states(&home), [PlanState::StartAway, PlanState::MayHarm]);
        home.tell(ControlEvent::Gone(id("fan")));
        home.tell(ControlEvent::Gone(id("lamp")));
        assert_eq!(states(&home), [PlanState::TargetGone; 2]);
        home.tell(ControlEvent::Gone(id("door")));
        assert_eq!(states(&home), [PlanState::StartGone; 2]);
        let mut stopped = door(PlanDoes::TurnsOn);
        stopped.runs = false;
        home.save_plan(1, Some(1), &stopped);
        home.save(true);
        assert_eq!(home.state_of(1), PlanState::Stopped);

        // Before everything was named, nothing is gone.
        let state = home.kept.pop().unwrap();
        let mut home = Home::empty();
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        home.remember(&state);
        assert_eq!(home.state_of(2), PlanState::StartAway);
        home.open(true);
        home.measure("lamp", OFF);
        assert_eq!(home.state_of(2), PlanState::Ready);
        home.tell(ControlEvent::Complete);
        assert_eq!(home.state_of(2), PlanState::Ready);
    });
}

#[test]
fn a_group_that_is_removed_ends_what_it_does() {
    let mut home = Home::with_door(None);
    home.make_group_of(&["lamp", "fan"]);
    let mut plan = door(PlanDoes::OnFor(60));
    plan.target = Target::Group(1);
    home.make_plan(&plan);
    home.open(true);
    assert_eq!(home.obey().len(), 2);
    home.ask(AutomationRequest::RemoveGroup { id: 1, number: 1 });
    home.save(true);
    assert_eq!(home.state_of(1), PlanState::TargetGone);
    assert_eq!(home.pass(120).len(), 2, "what is on still goes off");
    home.open(false);
    home.open(true);
    assert_eq!(home.obey(), []);
    assert_eq!(home.result_of(1), Some(Some(Err(ControlProblem::Unknown))));
}

#[test]
fn a_device_that_leaves_the_net_does_nothing_there() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOn));
    let mut other = output("other", OFF);
    other.id.owner = [8; 16];
    home.tell(ControlEvent::Thing(other.clone()));
    let mut to_other = door(PlanDoes::OnFor(60));
    to_other.target = Target::Output(other.id.clone());
    home.make_plan(&to_other);
    home.open(true);
    home.asked.clear();
    let mut net = Net::default();
    net.put([8; 16], false, &[]);
    home.save_net(1, Some(1), &net);
    home.save(true);
    let states = [home.state_of(1), home.state_of(2)];
    assert_eq!(states, [PlanState::Ready, PlanState::NotInNet]);
    home.pass(10);
    home.open(false);
    home.asked.clear();
    home.open(true);
    let asked: Vec<_> = home.asked.iter().map(|(_, name, _)| name.clone()).collect();
    assert_eq!(asked, ["lamp"]);
}

/// The answer to a question of a person is slow, and the queue is full.
#[test]
fn what_does_not_fit_waits_and_a_chat_that_goes_ends_no_plan() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOn));
    for asked in 0..MOST_WISHES as u32 {
        let request = AutomationRequest::Switch {
            id: asked,
            thing: id("fan"),
            on: true,
        };
        home.ask(request);
    }
    home.open(true);
    assert_eq!(home.asked.len(), MAX_WISHES);
    assert_eq!(home.result_of(1), Some(None));
    assert!(home.asked.iter().all(|(_, name, _)| name == "fan"));
    let done = home.obey();
    assert_eq!(done.len(), MOST_WISHES + 1);
    assert_eq!(done.last(), Some(&("lamp".into(), true)));
    assert_eq!(home.result_of(1), Some(Some(Ok(()))));

    home.open(false);
    for asked in 0..MAX_WISHES as u32 {
        let thing = id("fan");
        let on = false;
        home.ask(AutomationRequest::Switch {
            id: asked,
            thing,
            on,
        });
    }
    home.open(true);
    home.automation.chat_lost(home.time);
    home.go_on();
    assert_eq!(home.obey().last(), Some(&("lamp".into(), true)));
}

/// Between the start and the moment when it leaves, a person says that it can do harm.
#[test]
fn harm_is_checked_again_right_before_it_leaves() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOn));
    let open = ControlEvent::Thing(contact("door", ON));
    home.automation.devices(open, home.time);
    let mut lamp = output("lamp", OFF);
    lamp.harm = Harm::Possible;
    home.automation
        .devices(ControlEvent::Thing(lamp), home.time);
    home.go_on();
    assert!(home.asked.is_empty());
    let not_allowed = Err(ControlProblem::NotAllowed);
    assert_eq!(home.result_of(1), Some(Some(not_allowed)));
}

#[test]
fn a_person_in_between_wins() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.make_plan(&door(PlanDoes::OnFor(600)));
        home.open(true);
        home.obey();
        // By the chat, and then again.
        home.pass(5);
        home.switch("lamp", false);
        home.switch("lamp", true);
        home.asked.clear();
        assert_eq!(home.pass(3600), []);
        assert_eq!(home.state_of(1), PlanState::Ready);

        // At the lamp itself.
        home.open(false);
        home.open(true);
        home.obey();
        home.pass(5);
        home.measure("lamp", OFF);
        home.measure("lamp", ON);
        assert_eq!(home.pass(3600), []);
    });
}

#[test]
fn a_passive_evolos_starts_nothing_and_the_next_one_goes_on() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.set_clock(MONDAY);
        home.make_plan(&door(PlanDoes::OnFor(600)));
        home.make_plan(&at(6 * 60 + 5, PlanDoes::TurnsOn));
        home.open(true);
        home.obey();
        let state = home.kept.pop().unwrap();
        home.tell(ControlEvent::Active(false));
        assert!(home.plans.is_empty(), "the other EvolOS has them");
        home.open(false);
        home.open(true);
        assert_eq!(home.pass(400), []);
        home.ask(AutomationRequest::TryPlan(1));
        assert_eq!(home.obey(), []);
        // The other one was at it at 06:05. What it left on goes off here.
        home.tell(ControlEvent::Active(true));
        assert_eq!(home.obey(), [], "nobody knows the state yet");
        home.remember(&state);
        assert_eq!(home.state_of(1), PlanState::Running);
        assert!(home.plans.values().all(|known| known.last.is_none()));
        assert_eq!(home.pass(3600), lamp(false));
    });
}

#[test]
fn a_foreign_state_starts_nothing() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOn));
    home.name_door(Some(&[STATE_FORM + 1]), OFF);
    assert_eq!(home.unreadable(), [true]);
    home.open(true);
    assert_eq!(home.obey(), []);
    let refused = Some(Note::PlanNotSaved);
    assert_eq!(home.save_plan(1, None, &door(PlanDoes::TurnsOn)), refused);
}

#[test]
fn a_late_state_takes_no_plan_away() {
    let mut other = Home::with_door(None);
    let mut second = nets::kitchen();
    second.put([7; 16], true, &[]);
    let first = Net {
        name: "Everything".into(),
        ..Net::default()
    };
    other.save_net(1, Some(1), &first);
    other.save(true);
    other.make_net(&second);
    other.make_plan(&door(PlanDoes::TurnsOn));
    let state = other.kept.pop().unwrap();

    let mut home = Home::with_door(None);
    assert_eq!(home.save_plan(1, None, &door(PlanDoes::TurnsOff)), None);
    home.save_net(2, None, &nets::kitchen());
    home.remember(&state);
    home.save(true);
    assert_eq!(
        home.answers(),
        [(1, false), (2, false)],
        "the numbers are gone"
    );
    assert_eq!(home.nets, BTreeMap::from([(1, first), (2, second)]));
    assert_eq!(home.plans[&1].plan, door(PlanDoes::TurnsOn));

    // What was saved here before is newer.
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOff));
    home.remember(&state);
    assert_eq!(home.plans[&1].plan, door(PlanDoes::TurnsOff));
    assert_eq!(home.nets.len(), 2);

    // The first net was removed there, and here is a plan in it.
    other.remove_net(2, 1);
    other.save(true);
    let state = other.kept.pop().unwrap();
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::TurnsOff));
    home.remember(&state);
    assert_eq!((home.nets.len(), home.plans.len()), (2, 1));
    // If the state is not late, that is newer.
    let own = home.kept[0].clone();
    let mut home = Home::with_door(Some(&own));
    home.name_door(Some(&state), OFF);
    assert_eq!((home.nets.len(), home.plans.len()), (1, 0));
}

/// Nets, plans and groups share the same bytes.
#[test]
fn all_that_a_person_says_has_room_together() {
    let mut home = Home::with_door(None);
    let mut long = nets::kitchen();
    for number in 0..400_u16 {
        let mut owner = [1; 16];
        owner[..2].copy_from_slice(&number.to_be_bytes());
        long.put(owner, true, &[]);
    }
    let is_yes = |home: &mut Home| {
        home.save(true);
        home.answers().last().unwrap().1
    };
    home.save_net(1, None, &long);
    while is_yes(&mut home) {
        home.save_net(1, None, &long);
    }
    home.save_plan(1, None, &door(PlanDoes::TurnsOn));
    while is_yes(&mut home) && home.plans.len() < MAX_PLANS {
        home.save_plan(1, None, &door(PlanDoes::TurnsOn));
    }
    let group = Group {
        name: "x".repeat(64),
        members: vec![Member::Thing(id("lamp"))],
        tells: Some(Tells::Never),
        turned: Vec::new(),
    };
    let mut groups = 0;
    loop {
        for (data, last) in in_parts(&group) {
            let request = AutomationRequest::SaveGroup {
                id: 1,
                number: None,
                data,
                last,
            };
            home.ask(request);
        }
        if !is_yes(&mut home) {
            break;
        }
        groups += 1;
    }
    let state = home.kept.last().unwrap();
    assert!(state.len() <= 44_000 - 100 * 43 + 200, "{}", state.len());
    let home = Home::with_door(Some(state));
    assert_eq!(home.groups.len(), groups);
    assert!(groups < 50 && home.nets.len() > 3 && !home.plans.is_empty());
}

#[test]
fn older_states_stay_as_they_are() {
    // A group, and no net.
    let mut home = Home::with_door(None);
    home.make_group_of(&["lamp", "fan"]);
    let state = home.kept.pop().unwrap();
    assert_eq!(state[0], 3);
    let mut home = Home::with_door(Some(&state));
    home.kept.clear();
    home.switch("fan", true);
    home.switch("fan", false);
    let next = home.kept.pop().unwrap();
    assert_eq!(next[0], 3);
    let groups = |state: &[u8]| state[state.len() - 57..].to_vec();
    assert_eq!(groups(&next), groups(&state));
}

/// Saved on sticks, so these bytes never change.
#[test]
fn what_is_saved_of_nets_keeps_its_form() {
    let mut home = Home::with_door(None);
    home.set_clock(MONDAY);
    home.make_plan(&at(390, PlanDoes::OnFor(600)));
    let state = home.kept.pop().unwrap();
    let mut data = vec![4, 0, 0, 0, 0];
    // The net 1, that takes in everything, and the last number of a net.
    data.extend(b"\x01\x01\x03All\x01\x00\x00\x01");
    // The plan 1 in the net 1 at 06:30, on all days, and the last number of a plan.
    data.extend(b"\x01\x01\x01\x00\x86\x03\x7F\x00\x00");
    data.extend([7; 16]);
    data.extend(b"\x04lamp\x03\xD8\x04\x01\x01\x0DEurope/Berlin\x00");
    assert_eq!(state, data);
    // The fourth kind of start, on day 20829 at 06:30.
    let start = postcard::to_allocvec(&once(390, PlanDoes::TurnsOn).start);
    assert_eq!(start.unwrap(), [3, 0xDD, 0xA2, 0x01, 0x86, 0x03]);

    let still = Still {
        plan: 1,
        ends: MONDAY,
        lasts: 600,
    };
    let bytes = |still: &Still| {
        let planned = Planned {
            still: BTreeMap::from([(id("lamp"), *still)]),
            ..Planned::default()
        };
        crate::planned::bytes(&planned)
    };
    assert_eq!(bytes(&still), 14 + 16 + 5 + 1 + 5 + 2);
}

#[test]
fn a_damaged_state_is_not_believed() {
    let mut home = Home::with_door(None);
    home.set_clock(MONDAY);
    home.make_net(&nets::kitchen());
    home.make_plan(&door(PlanDoes::OnFor(600)));
    home.open(true);
    home.obey();
    let good = home.kept.pop().unwrap();
    assert_eq!(Home::with_door(Some(&good)).plans.len(), 1);
    let is_damaged = |state: &[u8]| {
        let mut home = Home::empty();
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        home.remember(state) == Some(Note::CannotRemember)
    };
    for end in 1..good.len() {
        assert!(is_damaged(&good[..end]), "{end}");
    }
    assert!(is_damaged(&[&good[..], &[0]].concat()));

    let mut random = 0x1234_5679_u32;
    for _ in 0..3000 {
        let mut state = good.clone();
        for _ in 0..2 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = 1 + (random >> 8) as usize % (state.len() - 1);
            state[at] = random as u8;
        }
        let mut home = Home::empty();
        home.name_door(Some(&state), OFF);
        assert!(!home.nets.is_empty());
        home.pass(5);
    }
}

#[test]
fn a_flood_of_plans_has_an_end() {
    let mut home = Home::with_door(None);
    for asked in 0..MAX_PLANS as u32 + 40 {
        home.save_plan(asked, None, &door(PlanDoes::OnFor(60)));
        if asked % 9 == 0 {
            home.save(true);
        }
    }
    home.save(true);
    assert_eq!(home.plans.len(), MAX_PLANS);
    let state = home.kept.pop().unwrap();
    let mut home = Home::with_door(Some(&state));
    assert_eq!(home.plans.len(), MAX_PLANS);
    // All of them want the same, so it is only switched once.
    home.open(true);
    assert_eq!(home.obey(), lamp(true));
    assert_eq!(home.pass(3600), lamp(false));
}

#[test]
fn a_try_says_what_came_of_it() {
    let mut home = Home::with_door(None);
    let mut stopped = at(0, PlanDoes::Turns);
    stopped.runs = false;
    home.make_plan(&stopped);
    home.ask(AutomationRequest::TryPlan(1));
    let (number, ..) = home.asked.pop().unwrap();
    home.fail(number, ControlProblem::Unreachable);
    let unreachable = Some(Some(Err(ControlProblem::Unreachable)));
    assert_eq!(home.result_of(1), unreachable);
    assert_eq!(home.state_of(1), PlanState::Stopped);
    home.pass(5);
    home.ask(AutomationRequest::TryPlan(1));
    assert_eq!(home.obey(), lamp(true));
    home.automation.devices_lost(home.time);
    home.pass(5);
    home.ask(AutomationRequest::TryPlan(1));
    assert_eq!(home.result_of(1), unreachable);
}

#[test]
fn a_value_starts_and_gets_old() {
    quiet_and_busy(|| {
        let mut home = Home::with_door(None);
        home.tell(ControlEvent::Bus {
            owner: [7; 16],
            is_accepted: true,
        });
        let sense = |home: &mut Home, value| {
            let sensor = DeviceSensor {
                id: id("5F:temperature"),
                part: "HTS221".into(),
                is_certain: true,
                what: "temperature".into(),
                unit: "°C".into(),
                thousandths: Some(value),
                measured: Some(home.time),
                device: "balcony".into(),
                room: None,
                is_reached: true,
            };
            home.tell(ControlEvent::Sensor(sensor));
        };
        sense(&mut home, 20_000);
        home.make_plan(&warm());
        assert_eq!(home.state_of(1), PlanState::Ready);
        sense(&mut home, 26_000);
        assert_eq!(home.obey(), lamp(true));
        home.pass(9 * 60);
        assert_eq!(home.state_of(1), PlanState::Ready);
        home.pass(2 * 60);
        assert_eq!(home.state_of(1), PlanState::StartAway);
        home.tell(ControlEvent::Bus {
            owner: [7; 16],
            is_accepted: false,
        });
        assert_eq!(home.state_of(1), PlanState::StartGone);
    });
}

#[test]
fn the_log_says_what_a_plan_did_without_names() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::OnFor(60)));
    home.open(true);
    let mut lines = Vec::new();
    while let Some(note) = home.automation.look(home.time) {
        lines.push(format!("{note}"));
    }
    assert_eq!(lines, ["plan 1 turns on: 1"]);
    let all = [
        Note::Nets(2, 3),
        Note::NetNotSaved,
        Note::PlanNotSaved,
        Note::PlanSwitches(1, false, 2),
        Note::PlanCannot(4),
    ];
    let lines = all.map(|note| format!("{note}"));
    let expected = [
        "nets: 2, plans: 3",
        "a net was not saved",
        "a plan was not saved",
        "plan 1 turns off: 2",
        "plan 4 may switch nothing",
    ];
    assert_eq!(lines, expected);
}

/// What a person says can need what they said right before, and only that was not saved.
#[test]
fn what_depends_on_something_that_was_not_saved_gets_a_no() {
    let is_good = |home: &Home| {
        let mut next = Home::empty();
        next.automation.devices_connected(next.time);
        next.tell(ControlEvent::Active(true));
        let note = next.remember(home.kept.last().unwrap());
        assert!(matches!(note, Some(Note::Remembers(..))), "{note:?}");
    };
    for is_late in [false, true] {
        for has_plan in [false, true] {
            let mut home = Home::with_door(None);
            home.save_net(1, None, &nets::kitchen());
            home.look();
            home.time += Duration::from_secs(30);
            if has_plan {
                let mut second = door(PlanDoes::TurnsOn);
                (second.net, second.start) = (2, at(5, PlanDoes::TurnsOn).start);
                let all = Net::default();
                home.save_net(2, Some(2), &all);
                home.save_plan(3, None, &second);
            } else {
                // One net always stays.
                home.remove_net(2, 1);
            }
            home.look();
            if is_late {
                home.time += Duration::from_secs(30);
                home.look();
            } else {
                home.unsaved -= 1;
                home.automation.saved(false, home.time);
                home.go_on();
            }
            home.save(true);
            assert_eq!((home.nets.len(), home.plans.len()), (1, 0));
            assert!(home.answers().iter().all(|(_, is_yes)| !is_yes));
            is_good(&home);
        }
    }
}

/// Twelve lamps in one group. Only four wishes leave at once.
fn many_lamps(does: PlanDoes) -> (Home, Plan) {
    let mut home = Home::with_door(None);
    let names: Vec<String> = (1..=12).map(|number| format!("l{number:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for name in &names {
        home.measure(name, OFF);
    }
    home.make_group_of(&names);
    let target = Target::Group(1);
    let plan = Plan {
        target,
        ..door(does)
    };
    home.make_plan(&plan);
    (home, plan)
}

fn only(done: Vec<(String, bool)>, wanted: &str) -> Vec<bool> {
    let own = done.into_iter().filter(|(name, _)| name == wanted);
    own.map(|(_, on)| on).collect()
}

/// The plan wanted it before the person, but its wish still waits behind others.
#[test]
fn a_person_has_the_last_word_also_if_a_plan_waits() {
    let switch = |home: &mut Home, name: &str, on| {
        let thing = id(name);
        home.ask(AutomationRequest::Switch { id: 5, thing, on });
    };
    for name in ["l06", "l12"] {
        let (mut home, _) = many_lamps(PlanDoes::OnFor(600));
        home.open(true);
        assert_eq!(home.asked.len(), MAX_WISHES);
        switch(&mut home, name, false);
        assert_eq!(only(home.obey(), name), [false]);
        assert_eq!(only(home.pass(3600), name), [false; 0]);

        // On, while its end waits.
        home.open(false);
        home.open(true);
        home.obey();
        home.time += Duration::from_secs(700);
        home.look();
        switch(&mut home, name, true);
        let done = home.pass(3600);
        assert_eq!(done.len(), 12);
        assert_eq!(only(done, name), [true]);
    }

    // At the lamp itself.
    let (mut home, _) = many_lamps(PlanDoes::OnFor(600));
    home.switch("l12", true);
    home.asked.clear();
    home.open(true);
    home.measure("l12", OFF);
    assert_eq!(only(home.pass(3600), "l12"), [false; 0]);
}

/// The lamp says something new before the answer to the wish of the plan is here.
#[test]
fn a_person_right_after_the_plan_wins() {
    let mut home = Home::with_door(None);
    home.make_plan(&door(PlanDoes::OnFor(600)));
    home.open(true);
    let (id, ..) = home.asked.pop().unwrap();
    home.measure("lamp", ON);
    home.measure("lamp", OFF);
    home.tell(ControlEvent::Switched { id, on: true });
    assert_eq!(home.states("lamp"), (None, OFF, true));
    home.measure("lamp", ON);
    assert_eq!(home.pass(3600), [], "a person switched it on");
}

#[test]
fn what_has_not_left_yet_ends_with_its_plan() {
    let changes: [fn(&mut Home, Plan); 3] = [
        |home, _| {
            home.ask(AutomationRequest::RemovePlan { id: 1, number: 1 });
        },
        |home, plan| {
            let runs = false;
            home.save_plan(1, Some(1), &Plan { runs, ..plan });
        },
        |home, _| {
            let mut net = Net::default();
            net.put([7; 16], false, &[]);
            home.save_net(1, Some(1), &net);
        },
    ];
    for change in changes {
        let (mut home, plan) = many_lamps(PlanDoes::TurnsOn);
        home.open(true);
        change(&mut home, plan);
        home.save(true);
        assert_eq!(home.obey().len(), MAX_WISHES);
        assert_eq!(home.pass(3600), []);
    }
}

/// All that stood in the queue was replaced before the channel had room for it.
#[test]
fn a_full_channel_holds_up_no_plan() {
    let (mut home, _) = many_lamps(PlanDoes::OnFor(600));
    for on in [false, true, false, true, false, true] {
        home.time += Duration::from_secs(3);
        let door = ControlEvent::Thing(contact("door", Some(on)));
        home.automation.devices(door, home.time);
    }
    home.go_on();
    assert_eq!(home.pass(5).len(), 12);
    assert_eq!(home.pass(3600).len(), 12);
}

#[test]
fn what_left_the_net_is_not_tried_again() {
    let mut home = Home::with_door(None);
    let mut other = output("other", OFF);
    other.id.owner = [8; 16];
    home.tell(ControlEvent::Thing(other.clone()));
    let mut plan = door(PlanDoes::While);
    plan.target = Target::Output(other.id);
    home.make_plan(&plan);
    home.open(true);
    let (number, ..) = home.asked.pop().unwrap();
    home.fail(number, ControlProblem::Unreachable);
    let mut net = Net::default();
    net.put([8; 16], false, &[]);
    home.save_net(1, Some(1), &net);
    home.save(true);
    assert_eq!(home.state_of(1), PlanState::NotInNet);
    assert_eq!(home.pass(600), []);
}

/// Whatever is saved, or not, or late: each request gets one answer, one net always stays,
/// and every state can be read again.
#[test]
fn every_request_gets_one_answer_and_every_state_can_be_read() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) % limit
    };
    for round in 0..150 {
        let mut home = Home::with_door(None);
        let mut stick: Option<Vec<u8>> = None;
        let mut asked = 0;
        for _ in 0..60 {
            let (number, net) = (1 + random(4) as u32, 1 + random(4) as u32);
            let old = [None, Some(number)][random(2) as usize];
            let what = random(12);
            asked += u32::from(what < 7);
            match what {
                0..=1 => {
                    let new = [Net::default(), nets::kitchen()][random(2) as usize].clone();
                    home.save_net(asked, old, &new);
                }
                2..=3 => _ = home.remove_net(asked, number),
                4..=5 => {
                    let plan = door(PlanDoes::OnFor(5));
                    home.save_plan(asked, old, &Plan { net, ..plan });
                }
                6 => _ = home.ask(AutomationRequest::RemovePlan { id: asked, number }),
                7 => {
                    home.time += Duration::from_secs(random(70));
                    home.look();
                }
                8 if random(3) == 0 => {
                    home.name_door(stick.as_deref(), OFF);
                    home.kept.clear();
                }
                _ if !home.kept.is_empty() => {
                    let state = home.kept.remove(0);
                    let mut next = Home::empty();
                    next.automation.devices_connected(next.time);
                    next.tell(ControlEvent::Active(true));
                    let note = next.remember(&state);
                    assert!(
                        matches!(note, Some(Note::Remembers(..))),
                        "{round}: {note:?}"
                    );
                    let is_saved = random(3) > 0;
                    if is_saved {
                        stick = Some(state);
                    }
                    home.automation.saved(is_saved, home.time);
                    home.go_on();
                }
                _ => {}
            }
            assert!(!home.nets.is_empty(), "{round}");
        }
        home.look();
        home.time += Duration::from_secs(60);
        home.look();
        let mut answers: Vec<u32> = home.answers().iter().map(|(id, _)| *id).collect();
        answers.sort();
        assert_eq!(answers, (1..=asked).collect::<Vec<_>>(), "{round}");
    }
}
