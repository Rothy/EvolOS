//! Plans with invented times and invented outputs, without device management.

use std::collections::VecDeque;

use evolos_protocol::{
    EVERY_DAY, LastRun, Plan, PlanDoes, PlanStart, Side, Target, WEEKEND, WORKDAYS,
};

use super::*;
use crate::{
    planned::Stills,
    running::{OLD, Output, Running, World},
};

/// 28 March 2027, 01:00 UTC. In Berlin, 02:00 becomes 03:00.
const SPRING: i64 = 1_806_195_600 / 60;
/// 31 October 2027, 01:00 UTC. In Berlin, 03:00 becomes 02:00.
const AUTUMN: i64 = 1_824_944_400 / 60;
/// Monday, 11 January 2027, 06:00 in Berlin.
const MONDAY: i64 = 1_799_643_600 / 60;
const DAY: u64 = 24 * 60 * 60;

/// All outputs are in one group.
#[derive(Default)]
struct Room {
    outputs: BTreeMap<ThingId, Output>,
    has_no_start: bool,
}

impl World for Room {
    fn outputs(&self, plan: &Plan) -> Vec<ThingId> {
        let all = self.outputs.keys().filter(|id| match &plan.target {
            Target::Output(target) => target == *id,
            Target::Group(_) => true,
            Target::You(_) => false,
        });
        all.cloned().collect()
    }

    fn has_start(&self, _: &Plan) -> bool {
        !self.has_no_start
    }

    fn output(&self, id: &ThingId) -> Option<Output> {
        self.outputs.get(id).copied()
    }
}

struct Stage {
    running: Running,
    room: Room,
    plans: BTreeMap<u32, Plan>,
    now: Duration,
    /// What was switched, with the seconds since the start of the test.
    did: Vec<(u64, String, bool)>,
    began: Duration,
    /// Every answer, or none while nobody answers.
    answer: Option<Result<(), ControlProblem>>,
    open: Vec<u32>,
    can_run: bool,
    /// How often it was woken.
    looks: usize,
}

fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn plan(start: PlanStart, does: PlanDoes) -> Plan {
    Plan {
        net: 1,
        start,
        between: None,
        target: Target::Output(id("lamp")),
        does,
        runs: true,
    }
}

fn at(hour: u16, minute: u16, days: u8, does: PlanDoes) -> Plan {
    let minute = hour * 60 + minute;
    plan(PlanStart::At { minute, days }, does)
}

/// Only on the day with this real minute, which is no edge of a day in Berlin.
fn once(near: i64, hour: u16, minute: u16, does: PlanDoes) -> Plan {
    let day = (near / (24 * 60)) as u32;
    let minute = hour * 60 + minute;
    plan(PlanStart::Once { day, minute }, does)
}

fn sun(sets: bool, after: i16, days: u8, does: PlanDoes) -> Plan {
    plan(PlanStart::Sun { sets, after, days }, does)
}

fn door(on: bool, does: PlanDoes) -> Plan {
    let thing = id("door");
    plan(PlanStart::Contact { thing, on }, does)
}

fn warm(side: Side, at: i32, does: PlanDoes) -> Plan {
    let sensor = id("5F:temperature");
    plan(PlanStart::Value { sensor, side, at }, does)
}

impl Stage {
    /// An hour after the start of the PC, with a lamp and a fan that are off.
    fn with(plans: impl IntoIterator<Item = Plan>) -> Stage {
        let mut stage = Stage {
            running: Running::default(),
            room: Room::default(),
            plans: (1..).zip(plans).collect(),
            now: seconds(3600),
            did: Vec::new(),
            began: seconds(3600),
            answer: Some(Ok(())),
            open: Vec::new(),
            can_run: true,
            looks: 0,
        };
        for name in ["lamp", "fan"] {
            stage.put(name, false, true);
        }
        stage.follow();
        stage
    }

    fn at(minute: i64, plans: impl IntoIterator<Item = Plan>) -> Stage {
        let mut stage = Stage::with(plans);
        stage.set_time(minute);
        stage
    }

    fn put(&mut self, name: &str, is_on: bool, is_harmless: bool) {
        let output = Output {
            is_on: Some(is_on),
            is_harmless,
        };
        self.room.outputs.insert(id(name), output);
    }

    /// The clock says that it is this minute now.
    fn set_time(&mut self, minute: i64) {
        let zone = evolos_zones::find("Europe/Berlin");
        self.running.set_zone(zone);
        let started = minute as u64 * 60_000 - self.now.as_millis() as u64;
        self.running.set_clock(started);
        self.look();
    }

    fn follow(&mut self) {
        let plans = self.plans.iter().map(|(number, plan)| (*number, plan));
        self.running.follow(plans, self.now);
        self.look();
    }

    fn look(&mut self) {
        self.looks += 1;
        self.running.look(self.can_run, self.now, &self.room);
        while self.running.next_note().is_some() {}
        while let Some(order) = self.running.next_order() {
            let since = (self.now - self.began).as_secs();
            self.did.push((since, order.thing.name.clone(), order.on));
            self.running.left(order.job);
            let Some(answer) = self.answer else {
                self.open.push(order.job);
                continue;
            };
            if answer.is_ok()
                && let Some(output) = self.room.outputs.get_mut(&order.thing)
            {
                output.is_on = Some(order.on);
            }
            self.running.result(order.job, answer, self.now);
            self.running.look(self.can_run, self.now, &self.room);
        }
    }

    /// Time goes on, and it is woken only when it wants to be.
    fn wait(&mut self, time: u64) {
        let end = self.now + seconds(time);
        while let Some(at) = self.running.deadline().filter(|at| *at <= end) {
            assert!(at > self.now, "it would never sleep");
            self.now = at;
            self.look();
        }
        self.now = end;
        self.look();
    }

    fn contact(&mut self, on: Option<bool>) {
        self.running.contact(&id("door"), on, None, self.now);
        self.look();
    }

    fn value(&mut self, value: i32) {
        let now = self.now;
        let sensor = id("5F:temperature");
        self.running.value(&sensor, value, Some(now), now);
        self.look();
    }

    fn did(&mut self) -> Vec<(u64, String, bool)> {
        core::mem::take(&mut self.did)
    }

    /// Only what the lamp was switched to.
    fn lamp(&mut self) -> Vec<bool> {
        self.did().into_iter().map(|(_, _, on)| on).collect()
    }

    fn is_on(&self, name: &str) -> bool {
        self.room.outputs[&id(name)].is_on == Some(true)
    }

    fn last(&self) -> Option<LastRun> {
        self.running.last(1)
    }

    /// EvolOS starts again, `time` seconds later. The first minutes of the steady clock are
    /// other ones then.
    fn restart(&mut self, still: Stills, minute: Option<i64>) {
        self.running = Running::default();
        self.now = seconds(20);
        self.began = self.now;
        self.did.clear();
        self.running.follow(
            self.plans.iter().map(|(number, plan)| (*number, plan)),
            self.now,
        );
        self.running.remember(still, self.now);
        if let Some(minute) = minute {
            self.set_time(minute);
        }
        self.look();
    }
}

#[test]
fn a_time_of_day_starts_on_its_days_and_wakes_nobody_before() {
    let plans = [
        at(6, 30, WORKDAYS, PlanDoes::TurnsOn),
        at(22, 0, WEEKEND, PlanDoes::TurnsOff),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    stage.looks = 0;
    stage.wait(29 * 60 + 59);
    assert_eq!((stage.lamp(), stage.looks), (vec![], 1), "only this look");
    stage.wait(1);
    assert_eq!(stage.lamp(), [true]);
    let last = LastRun {
        at: stage.now,
        result: Some(Ok(())),
    };
    assert_eq!(stage.last(), Some(last));
    stage.looks = 0;
    // Tuesday to Friday, and twice off.
    stage.wait(7 * DAY - 60);
    assert_eq!(stage.lamp(), [true, true, true, true, false, false]);
    assert!(stage.looks <= 7, "{}", stage.looks);
}

#[test]
fn the_sun_starts_its_plans_once_a_day_and_wakes_nobody_before() {
    let plans = [
        sun(true, -30, WORKDAYS, PlanDoes::TurnsOn),
        sun(false, 0, EVERY_DAY, PlanDoes::TurnsOff),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    stage.looks = 0;
    stage.wait(7 * DAY);
    let berlin = evolos_zones::find("Europe/Berlin").unwrap();
    let monday = MONDAY / (24 * 60);
    let mut expected = Vec::new();
    for day in monday..monday + 7 {
        let seconds = |sets, after| {
            let minute = berlin.sun(day, sets).unwrap() + after;
            ((minute - MONDAY) * 60) as u64
        };
        // On the first morning and on Sunday, it is off already, and is told once more.
        expected.push((seconds(false, 0), "lamp".into(), false));
        if day < monday + 5 {
            expected.push((seconds(true, -30), "lamp".into(), true));
        }
    }
    assert_eq!(stage.did(), expected);
    assert!(stage.looks <= 13, "{}", stage.looks);
}

#[test]
fn a_sunset_that_is_over_does_not_start_anything() {
    // Monday, 18:00, about two hours after it.
    let evening = MONDAY + 12 * 60;
    let mut stage = Stage::at(evening, [sun(true, 0, EVERY_DAY, PlanDoes::TurnsOn)]);
    assert_eq!(stage.lamp(), []);
    stage.wait(20 * 3600);
    assert_eq!(stage.lamp(), []);
    // Somebody plays with the clock right after it.
    stage.wait(3 * 3600);
    assert_eq!(stage.lamp(), [true]);
    stage.set_time(evening + 21 * 60);
    stage.wait(3 * 3600);
    assert_eq!(stage.lamp(), []);
    stage.wait(DAY);
    assert_eq!(stage.lamp(), [true]);
}

#[test]
fn a_place_without_a_sun_starts_the_other_plans() {
    let plans = [
        sun(true, 0, EVERY_DAY, PlanDoes::TurnsOff),
        at(7, 0, EVERY_DAY, PlanDoes::TurnsOn),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    assert!(stage.running.has_sun());
    stage.running.set_zone(evolos_zones::find("UTC"));
    assert!(stage.running.has_time() && !stage.running.has_sun());
    stage.wait(2 * DAY);
    assert_eq!(stage.lamp(), [true, true]);
}

#[test]
fn a_single_time_comes_once_and_is_finished_when_it_worked() {
    let mut stage = Stage::at(MONDAY, [once(MONDAY + 24 * 60, 6, 30, PlanDoes::TurnsOn)]);
    // A try before it is not the real start.
    stage.running.attempt(1, true, stage.now, &stage.room);
    stage.look();
    assert_eq!(stage.lamp(), [true]);
    stage.looks = 0;
    stage.wait(DAY + 30 * 60 - 1);
    assert_eq!((stage.lamp(), stage.running.finished()), (vec![], vec![]));
    assert!(
        !stage.running.is_missed(1) && stage.looks <= 2,
        "{}",
        stage.looks
    );
    stage.wait(1);
    assert_eq!(
        (stage.lamp(), stage.running.finished()),
        (vec![true], vec![1])
    );
    stage.wait(8 * DAY);
    assert_eq!(stage.lamp(), []);
    assert!(!stage.running.is_missed(1));
}

#[test]
fn a_single_time_is_finished_only_when_all_of_it_worked() {
    // It goes off again before that.
    let mut stage = Stage::at(MONDAY, [once(MONDAY, 6, 30, PlanDoes::OnFor(600))]);
    stage.wait(30 * 60);
    assert_eq!(
        (stage.lamp(), stage.running.finished()),
        (vec![true], vec![])
    );
    let still = stage.running.still();
    stage.wait(600);
    assert_eq!(
        (stage.lamp(), stage.running.finished()),
        (vec![false], vec![1])
    );
    // Also if EvolOS started again meanwhile.
    stage.restart(still, Some(MONDAY + 35));
    assert!(!stage.running.is_missed(1) && stage.running.finished().is_empty());
    stage.wait(600);
    assert_eq!(
        (stage.lamp(), stage.running.finished()),
        (vec![false], vec![1])
    );

    // What did not work stays, and a person can try it again.
    let mut stage = Stage::at(MONDAY, [once(MONDAY, 6, 30, PlanDoes::TurnsOn)]);
    stage.answer = Some(Err(ControlProblem::Unreachable));
    stage.wait(3600);
    assert!(stage.running.finished().is_empty() && !stage.running.is_missed(1));
    assert_eq!(
        stage.last().unwrap().result,
        Some(Err(ControlProblem::Unreachable))
    );
    stage.answer = Some(Ok(()));
    stage.running.attempt(1, true, stage.now, &stage.room);
    stage.look();
    assert_eq!(stage.running.finished(), [1]);
}

/// Says the words and switches nothing.
fn tells(plan: Plan) -> Plan {
    Plan {
        target: Target::You("Look at the oven".into()),
        does: PlanDoes::Tells,
        ..plan
    }
}

#[test]
fn what_a_person_wants_to_hear_switches_nothing_and_waits_for_them() {
    let plans = [
        tells(once(MONDAY, 6, 30, PlanDoes::TurnsOn)),
        tells(door(true, PlanDoes::TurnsOn)),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    stage.contact(Some(false));
    stage.wait(30 * 60);
    let last = LastRun {
        at: stage.now,
        result: Some(Ok(())),
    };
    assert_eq!((stage.last(), stage.running.last(2)), (Some(last), None));
    stage.contact(Some(true));
    let last = LastRun {
        at: stage.now,
        ..last
    };
    assert_eq!(stage.running.last(2), Some(last));
    stage.wait(DAY);
    // Only the person ends it, once they have seen it.
    assert_eq!(stage.running.finished(), []);
    assert!(!stage.running.is_missed(1) && stage.lamp().is_empty());
    assert!(!stage.running.is_running(1) && stage.running.still().is_empty());
    // They can still hear of it after a restart.
    stage.restart(Stills::new(), Some(MONDAY + 60));
    assert!(stage.running.is_missed(1) && stage.running.finished().is_empty());
}

#[test]
fn a_single_time_that_nobody_was_there_for_is_missed() {
    let plans = [once(MONDAY, 6, 30, PlanDoes::TurnsOn)];
    let mut stage = Stage::at(MONDAY, plans.clone());
    stage.restart(Stills::new(), None);
    assert!(!stage.running.is_missed(1), "nobody knows the time");
    stage.set_time(MONDAY + 60);
    assert!(stage.running.is_missed(1) && stage.running.finished().is_empty());
    stage.wait(2 * DAY);
    assert_eq!(stage.lamp(), []);
    // The PC slept over it.
    let mut stage = Stage::at(MONDAY, plans);
    stage.now += seconds(2 * 3600);
    stage.look();
    assert!(stage.running.is_missed(1) && stage.lamp().is_empty());
}

/// In spring, 02:30 never comes. In autumn, it comes twice.
#[test]
fn summer_time_starts_a_single_time_once() {
    for (change, expected) in [(SPRING, 120 * 60), (AUTUMN, 90 * 60)] {
        let mut stage = Stage::at(change - 120, [once(change, 2, 30, PlanDoes::Turns)]);
        stage.wait(DAY);
        assert_eq!(stage.did(), [(expected, "lamp".into(), true)]);
    }
}

#[test]
fn without_a_time_or_a_zone_nothing_starts() {
    let mut night = door(true, PlanDoes::TurnsOn);
    night.between = Some((0, 1439));
    let mut stage = Stage::with([at(6, 30, EVERY_DAY, PlanDoes::TurnsOn), night]);
    stage.running.set_clock(MONDAY as u64 * 60_000);
    stage.contact(Some(false));
    stage.wait(DAY);
    stage.contact(Some(true));
    assert!(!stage.running.has_time() && stage.did.is_empty());
    assert_eq!(stage.running.deadline(), None);
}

/// In spring, 02:30 never comes. In autumn, it comes twice.
#[test]
fn summer_time_starts_each_plan_once() {
    for (night, before, after) in [(SPRING, 0, 0), (AUTUMN, 30 * 60, 0)] {
        let plan = at(2, 30, EVERY_DAY, PlanDoes::Turns);
        // At midnight in the local time of the evening.
        let start = if night == SPRING {
            night - 60
        } else {
            night - 180
        };
        let mut stage = Stage::at(start, [plan]);
        stage.wait((night - start) as u64 * 60 + 4 * 3600);
        let expected = (night - start) as u64 * 60 - before + after;
        assert_eq!(stage.did(), [(expected, "lamp".into(), true)]);
        // The next night is a usual one.
        stage.wait(DAY);
        assert_eq!(stage.lamp(), [false]);
    }
}

#[test]
fn both_hours_that_come_twice_start_other_plans_once() {
    let plans = [
        at(2, 10, EVERY_DAY, PlanDoes::TurnsOn),
        at(2, 50, EVERY_DAY, PlanDoes::TurnsOff),
        at(3, 0, EVERY_DAY, PlanDoes::TurnsOn),
    ];
    let mut stage = Stage::at(AUTUMN - 120, plans.clone());
    stage.wait(5 * 3600);
    assert_eq!(stage.lamp(), [true, false, true]);
    // All of them at once, in their order. Only the last one is worth a switch.
    let mut stage = Stage::at(SPRING - 60, plans);
    stage.wait(3600);
    assert_eq!(stage.lamp(), [true]);
    assert!(stage.is_on("lamp"));
}

#[test]
fn a_clock_that_jumps_starts_nothing_twice() {
    let mut stage = Stage::at(MONDAY, [at(6, 30, EVERY_DAY, PlanDoes::Turns)]);
    stage.wait(31 * 60);
    assert_eq!(stage.lamp(), [true]);
    // The network says that it was too early, and then somebody plays with the clock.
    stage.set_time(MONDAY + 10);
    stage.wait(60 * 60);
    stage.set_time(MONDAY + 25);
    stage.wait(10 * 60);
    assert_eq!(stage.lamp(), []);
    // A little forward is as if it had been late, but far is a new time.
    stage.set_time(MONDAY + 24 * 60 + 29);
    stage.set_time(MONDAY + 24 * 60 + 35);
    assert_eq!(stage.lamp(), [false]);
    stage.set_time(MONDAY + 48 * 60 + 29);
    stage.set_time(MONDAY + 48 * 60 + 45);
    assert_eq!(stage.lamp(), []);
    stage.wait(DAY);
    assert_eq!(stage.lamp(), [true]);
}

/// The PC slept over it.
#[test]
fn after_a_long_sleep_only_the_last_minutes_count() {
    let plans = [
        at(7, 0, EVERY_DAY, PlanDoes::TurnsOn),
        at(7, 55, EVERY_DAY, PlanDoes::TurnsOff),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    stage.put("lamp", true, true);
    stage.now += seconds(2 * 3600);
    stage.look();
    assert_eq!(stage.lamp(), [false]);
}

/// Nobody looked at the clock for hours, because there was no plan.
#[test]
fn a_new_plan_does_not_start_for_a_time_that_is_over() {
    for is_stopped in [false, true] {
        let mut plan = at(6, 58, EVERY_DAY, PlanDoes::TurnsOn);
        let mut stage = Stage::at(MONDAY, []);
        if is_stopped {
            plan.runs = false;
            stage.plans.insert(1, plan.clone());
            stage.follow();
            plan.runs = true;
        }
        stage.now += seconds(3600);
        stage.plans.insert(1, plan);
        stage.follow();
        assert_eq!(stage.lamp(), []);
        stage.wait(DAY);
        assert_eq!(stage.lamp(), [true]);
    }
}

#[test]
fn a_restart_in_the_minute_of_a_plan_does_not_start_it_again() {
    let mut stage = Stage::at(MONDAY, [at(6, 30, EVERY_DAY, PlanDoes::Turns)]);
    stage.wait(30 * 60);
    assert_eq!(stage.lamp(), [true]);
    let still = stage.running.still();
    stage.restart(still, Some(MONDAY + 30));
    stage.wait(600);
    assert_eq!(stage.lamp(), []);
}

#[test]
fn a_contact_starts_only_with_a_change() {
    let plans = [
        door(true, PlanDoes::TurnsOn),
        door(false, PlanDoes::TurnsOff),
    ];
    let mut stage = Stage::with(plans);
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), [], "the first state is only learned");
    stage.wait(10);
    stage.contact(Some(true));
    stage.contact(None);
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), []);
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [false]);

    // Everything comes again, and the door is another way now.
    stage.wait(10);
    stage.running.disconnected(stage.now);
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), []);
    stage.wait(10);
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [false]);
    // It changed long ago.
    stage.wait(3600);
    let old = Some(stage.now - OLD);
    stage
        .running
        .contact(&id("door"), Some(true), old, stage.now);
    stage.look();
    assert_eq!(stage.lamp(), []);
    // Its start is not in the net any more.
    stage.room.has_no_start = true;
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), []);
}

#[test]
fn a_contact_that_trembles_switches_once_in_two_seconds() {
    let mut stage = Stage::with([door(true, PlanDoes::Turns)]);
    stage.contact(Some(false));
    for _ in 0..20 {
        stage.contact(Some(true));
        stage.contact(Some(false));
        stage.now += Duration::from_millis(100);
    }
    assert_eq!(stage.lamp(), [true], "within two seconds");
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), [false]);
}

/// The last word of the contact counts, also if it came too fast.
#[test]
fn while_a_contact_trembles_the_lamp_does_not() {
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), [true]);
    for _ in 0..5 {
        stage.contact(Some(false));
        stage.contact(Some(true));
    }
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), []);
    stage.wait(2);
    assert_eq!(stage.did(), [(2, "lamp".into(), false)]);
}

#[test]
fn a_value_starts_once_until_it_was_back_by_a_margin() {
    // 2 % of 25 degrees is half a degree.
    let mut stage = Stage::with([warm(Side::Above, 25_000, PlanDoes::Turns)]);
    let mut try_all = |values: &[i32]| {
        for value in values {
            stage.wait(60);
            stage.value(*value);
        }
        stage.lamp().len()
    };
    assert_eq!(try_all(&[26_000]), 0, "it was so before");
    assert_eq!(try_all(&[24_600, 25_100, 24_501, 25_001]), 0);
    assert_eq!(try_all(&[24_500, 25_000]), 0, "that is the limit");
    assert_eq!(try_all(&[25_001, 24_800, 25_300]), 1);
    assert_eq!(try_all(&[24_400, 25_100]), 1);

    // Near zero, the margin is a fifth of a degree.
    let mut stage = Stage::with([warm(Side::Below, 0, PlanDoes::Turns)]);
    let mut count = 0;
    for value in [100, -1, 100, -1, 199, -1, 200, -1] {
        stage.wait(60);
        stage.value(value);
        count += stage.lamp().len();
    }
    assert_eq!(count, 2);
}

#[test]
fn an_old_value_starts_nothing() {
    let mut stage = Stage::with([warm(Side::Above, 25_000, PlanDoes::TurnsOn)]);
    stage.value(20_000);
    stage.wait(3600);
    let sensor = id("5F:temperature");
    let old = Some(stage.now - OLD);
    stage.running.value(&sensor, 30_000, old, stage.now);
    stage.look();
    assert_eq!(stage.lamp(), []);
    assert!(!stage.running.knows_value(&sensor, stage.now));
    stage.value(30_000);
    assert_eq!(stage.lamp(), [true]);
    // The same one again, and an older one, are no news.
    stage.running.value(&sensor, 0, Some(stage.now), stage.now);
    assert!(stage.running.knows_value(&sensor, stage.now));
}

#[test]
fn a_heater_goes_off_if_nobody_measures_any_more() {
    let mut stage = Stage::with([warm(Side::Below, 18_000, PlanDoes::While)]);
    stage.value(17_000);
    assert_eq!(stage.lamp(), [true]);
    stage.wait(300);
    // Not back by the margin yet.
    stage.value(18_100);
    assert_eq!(stage.lamp(), []);
    stage.wait(OLD.as_secs() - 1);
    assert_eq!(stage.lamp(), []);
    stage.wait(1);
    assert_eq!(stage.lamp(), [false]);
    stage.value(17_000);
    assert_eq!(stage.lamp(), [], "at most once in two seconds");
    stage.wait(2);
    assert_eq!(stage.lamp(), [true]);
    stage.wait(60);
    stage.value(18_360);
    assert_eq!(stage.lamp(), [false]);
}

#[test]
fn it_is_over_midnight_if_the_first_time_is_the_later_one() {
    let mut night = door(true, PlanDoes::TurnsOn);
    night.between = Some((22 * 60, 6 * 60));
    let mut stage = Stage::at(MONDAY - 1, [night]);
    let mut open = |minutes: u64| {
        stage.wait(minutes * 60);
        stage.contact(Some(false));
        stage.contact(Some(true));
        stage.lamp().len()
    };
    assert_eq!(open(0), 1, "05:59");
    assert_eq!(open(1), 0, "06:00");
    assert_eq!(open(16 * 60 - 1), 0, "21:59");
    assert_eq!(open(1), 1, "22:00");
    assert_eq!(open(3 * 60), 1, "01:00");
}

#[test]
fn what_lasts_ends_with_its_time_and_has_no_say_at_others() {
    let mut night = door(true, PlanDoes::While);
    night.between = Some((7 * 60, 8 * 60));
    let mut stage = Stage::at(MONDAY, [night]);
    stage.put("lamp", true, true);
    stage.contact(Some(false));
    stage.contact(Some(true));
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [], "somebody switched it on");
    stage.put("lamp", false, true);
    stage.contact(Some(true));
    stage.wait(2 * 3600 + 60);
    let expected = [(3600, "lamp".into(), true), (7200, "lamp".into(), false)];
    assert_eq!(stage.did(), expected);
}

#[test]
fn something_goes_off_again_and_a_new_start_begins_its_time_anew() {
    let mut stage = Stage::with([door(true, PlanDoes::OnFor(600))]);
    stage.contact(Some(false));
    stage.contact(Some(true));
    assert!(stage.running.is_running(1) && stage.is_on("lamp"));
    stage.wait(300);
    stage.contact(Some(false));
    stage.contact(Some(true));
    stage.wait(599);
    let lamp = |time, on| (time, String::from("lamp"), on);
    assert_eq!(stage.did(), [lamp(0, true), lamp(300, true)]);
    stage.wait(1);
    assert_eq!(stage.did(), [lamp(900, false)]);
    assert!(!stage.running.is_running(1));
    assert!(stage.running.still().is_empty());
}

#[test]
fn what_was_on_during_a_restart_goes_off_at_its_end() {
    let start = || {
        let mut stage = Stage::at(MONDAY, [door(true, PlanDoes::OnFor(600))]);
        stage.contact(Some(false));
        stage.contact(Some(true));
        stage
    };
    let off = |time| [(time, String::from("lamp"), false)];
    let mut stage = start();
    let still = stage.running.still();
    assert_eq!(still[&id("lamp")].ends, MONDAY as u64 * 60 + 600);

    // Four minutes later, one minute after its end, and with a clock that is wrong.
    for (minute, ends) in [(4, 360), (11, 0), (-60, 600)] {
        let mut stage = start();
        stage.restart(still.clone(), Some(MONDAY + minute));
        assert!(minute == 11 || stage.running.is_running(1));
        stage.wait(3600);
        assert_eq!(stage.did(), off(ends), "{minute}");
    }
    // Without a clock, and one that comes later.
    stage.restart(still.clone(), None);
    stage.wait(100);
    assert_eq!(stage.running.still(), still, "nothing new to save");
    stage.wait(600);
    assert_eq!(stage.did(), off(600));
    stage.restart(still, None);
    stage.wait(100);
    stage.set_time(MONDAY + 9);
    stage.wait(600);
    assert_eq!(stage.did(), off(160));
}

#[test]
fn what_lasts_is_as_it_should_be_after_a_restart() {
    for (is_open, is_on, expected) in [
        (true, false, vec![true]),
        // No plan had it on.
        (false, true, vec![]),
        (true, true, vec![]),
        (false, false, vec![]),
    ] {
        let mut stage = Stage::with([door(true, PlanDoes::While)]);
        stage.put("lamp", is_on, true);
        stage.contact(Some(is_open));
        assert_eq!(stage.lamp(), expected, "{is_open} {is_on}");
        assert_eq!(stage.running.is_running(1), is_open && !is_on);
    }

    // It was on, and its contact never comes back.
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.contact(Some(true));
    let still = stage.running.still();
    stage.restart(still.clone(), None);
    stage.wait(OLD.as_secs());
    assert_eq!(stage.did(), [(OLD.as_secs(), "lamp".into(), false)]);
    // Or it does, and the door is closed or still open.
    stage.put("lamp", true, true);
    stage.restart(still.clone(), None);
    stage.wait(60);
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [false]);
    stage.put("lamp", true, true);
    stage.restart(still, None);
    stage.wait(60);
    stage.contact(Some(true));
    stage.wait(3600);
    assert_eq!(stage.lamp(), []);
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [false]);
}

#[test]
fn what_a_person_switches_in_between_stays() {
    // On again by hand while its time runs.
    let mut stage = Stage::with([door(true, PlanDoes::OnFor(600))]);
    stage.contact(Some(false));
    stage.contact(Some(true));
    let before = stage.now;
    stage.wait(60);
    stage.running.switched_elsewhere(&id("lamp"), before);
    assert!(stage.running.is_running(1), "that was not after it");
    stage.running.switched_elsewhere(&id("lamp"), stage.now);
    stage.wait(3600);
    assert_eq!(stage.lamp(), [true]);

    // Off by hand while the door is open, also after a break of the line.
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.contact(Some(false));
    stage.contact(Some(true));
    stage.wait(60);
    stage.did.clear();
    stage.put("lamp", false, true);
    stage.running.switched_elsewhere(&id("lamp"), stage.now);
    stage.running.disconnected(stage.now);
    stage.contact(Some(true));
    stage.wait(3600);
    assert_eq!(stage.lamp(), []);
    assert!(!stage.running.is_running(1));
    // And on by hand again, until the next start.
    stage.put("lamp", true, true);
    stage.contact(Some(false));
    stage.wait(5);
    assert_eq!(stage.lamp(), []);
    stage.contact(Some(true));
    stage.wait(5);
    stage.contact(Some(false));
    assert_eq!(stage.lamp(), [true, false]);
}

/// Whatever begins anew: a lamp that a person switched on stays on, and one that is off
/// goes on only if the door is open.
#[test]
fn what_lasts_never_works_against_a_person() {
    let begins: [fn(&mut Stage, Option<bool>); 5] = [
        |stage, _| stage.restart(Stills::default(), None),
        |stage, _| stage.running.disconnected(stage.now),
        |stage, door| {
            let plan = stage.plans.remove(&1).unwrap();
            stage.follow();
            stage.contact(door);
            stage.plans.insert(2, plan);
            stage.follow();
        },
        |stage, door| {
            stage.plans.get_mut(&1).unwrap().runs = false;
            stage.follow();
            stage.contact(door);
            stage.plans.get_mut(&1).unwrap().runs = true;
            stage.follow();
        },
        |stage, _| {
            stage.contact(None);
            stage.wait(OLD.as_secs());
        },
    ];
    for (number, begin) in begins.into_iter().enumerate() {
        for (is_on, is_open) in [(true, true), (true, false), (false, true), (false, false)] {
            // It has just gone off with the door when a person comes.
            let mut stage = Stage::with([door(true, PlanDoes::While)]);
            stage.press();
            stage.wait(5);
            stage.contact(OFF);
            stage.wait(5);
            stage.did.clear();
            stage.put("lamp", is_on, true);
            begin(&mut stage, Some(is_open));
            stage.contact(Some(is_open));
            stage.wait(3600);
            let expected = match (is_on, is_open) {
                (false, true) => vec![true],
                _ => vec![],
            };
            assert_eq!(stage.lamp(), expected, "{number} {is_on} {is_open}");
            stage.contact(OFF);
            stage.wait(3600);
            assert_eq!(stage.is_on("lamp"), is_on, "{number} {is_open}");
        }
    }
}

/// Its device was away when the plan began, and it comes back with the light on.
#[test]
fn a_lamp_that_comes_back_switched_on_is_the_one_of_a_person() {
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.answer = Some(UNREACHABLE);
    stage.contact(ON);
    assert_eq!(stage.lamp(), [true]);
    stage.answer = Some(Ok(()));
    stage.put("lamp", true, true);
    stage.wait(3600);
    stage.contact(OFF);
    stage.wait(3600);
    assert_eq!(stage.lamp(), []);
}

/// Nobody knows when it changed, and it can have been long ago.
#[test]
fn a_contact_that_was_away_for_long_is_only_learned() {
    for (away, expected) in [(OLD.as_secs() - 1, vec![true]), (OLD.as_secs(), vec![])] {
        let mut stage = Stage::with([door(true, PlanDoes::TurnsOn)]);
        stage.contact(OFF);
        stage.contact(None);
        stage.wait(away);
        stage.contact(ON);
        stage.wait(60);
        assert_eq!(stage.lamp(), expected, "{away}");
        stage.press();
        assert_eq!(stage.lamp(), [true], "it counts again");
    }
}

#[test]
fn turns_switches_a_group_off_if_any_of_it_is_on() {
    let mut turns = door(true, PlanDoes::Turns);
    turns.target = Target::Group(1);
    let mut stage = Stage::with([turns]);
    stage.put("fan", true, true);
    let mut press = || {
        stage.wait(5);
        stage.contact(Some(false));
        stage.contact(Some(true));
        let did = stage.did().into_iter();
        did.map(|(_, name, on)| (name, on)).collect::<Vec<_>>()
    };
    let both = |on| [(String::from("fan"), on), (String::from("lamp"), on)];
    assert_eq!(press(), both(false));
    assert_eq!(press(), both(true));
    assert_eq!(press(), both(false));
}

#[test]
fn only_what_is_harmless_is_switched() {
    let mut both = door(true, PlanDoes::OnFor(60));
    both.target = Target::Group(1);
    let mut stage = Stage::with([both]);
    stage.put("fan", false, false);
    stage.contact(Some(false));
    stage.contact(Some(true));
    let not_allowed = Some(Err(ControlProblem::NotAllowed));
    assert_eq!(stage.did(), [(0, "lamp".into(), true)]);
    assert_eq!(stage.last().unwrap().result, not_allowed);
    // Meanwhile, somebody says that this one can do harm as well.
    stage.put("lamp", true, false);
    stage.wait(3600);
    assert_eq!(stage.did(), []);
    assert_eq!(stage.last().unwrap().result, not_allowed);
    stage.room.outputs.clear();
    stage.contact(Some(false));
    stage.contact(Some(true));
    assert_eq!(
        stage.last().unwrap().result,
        Some(Err(ControlProblem::Unknown))
    );
}

#[test]
fn what_does_not_go_off_is_tried_until_it_does() {
    let mut stage = Stage::with([door(true, PlanDoes::OnFor(60))]);
    stage.contact(Some(false));
    stage.contact(Some(true));
    stage.answer = Some(Err(ControlProblem::Unreachable));
    let still = stage.running.still();
    stage.wait(60);
    assert_eq!(stage.running.still(), still, "nothing new to save");
    assert!(stage.running.is_running(1));
    let unreachable = Some(Err(ControlProblem::Unreachable));
    assert_eq!(stage.last().unwrap().result, unreachable);
    stage.wait(120);
    stage.answer = Some(Ok(()));
    stage.wait(3600);
    let times: Vec<u64> = stage.did().iter().map(|(time, ..)| *time).collect();
    assert_eq!(times, [0, 60, 120, 180, 240]);
    assert_eq!(stage.last().unwrap().result, Some(Ok(())));
}

#[test]
fn what_lasts_is_tried_again_and_a_moment_is_not() {
    let plans = [door(true, PlanDoes::While), door(true, PlanDoes::OnFor(60))];
    for (plan, expected) in plans.into_iter().zip([4, 1]) {
        let mut stage = Stage::with([plan]);
        stage.answer = Some(Err(ControlProblem::Unreachable));
        stage.contact(Some(false));
        stage.contact(Some(true));
        assert!(!stage.running.is_running(1));
        stage.wait(150);
        stage.answer = Some(Ok(()));
        stage.wait(300);
        assert_eq!(stage.lamp().len(), expected);
        let is_good = stage.last().unwrap().result == Some(Ok(()));
        assert_eq!(
            (is_good, stage.is_on("lamp")),
            (expected == 4, expected == 4)
        );
    }
}

/// The door opens a second time before anybody knows what became of the first one.
#[test]
fn a_late_no_does_not_forget_the_end_of_a_newer_start() {
    let mut stage = Stage::with([door(true, PlanDoes::OnFor(600))]);
    stage.answer = None;
    for _ in 0..2 {
        stage.contact(Some(false));
        stage.contact(Some(true));
        stage.wait(5);
    }
    let [first, second] = stage.open[..] else {
        panic!("{:?}", stage.open);
    };
    let unreachable = Err(ControlProblem::Unreachable);
    stage.running.result(first, unreachable, stage.now);
    assert_eq!(stage.last().unwrap().result, None, "it still waits");
    stage.running.result(second, Ok(()), stage.now);
    stage.look();
    assert_eq!(stage.last().unwrap().result, Some(Ok(())));
    stage.did.clear();
    stage.answer = Some(Ok(()));
    stage.wait(3600);
    assert_eq!(stage.lamp(), [false]);
}

#[test]
fn two_plans_for_one_lamp_do_not_end_each_other() {
    let sensor = warm(Side::Above, 25_000, PlanDoes::OnFor(600));
    let mut stage = Stage::with([door(true, PlanDoes::While), sensor]);
    stage.contact(Some(false));
    stage.value(20_000);
    stage.wait(5);
    // The door is closed first, then the time is over.
    stage.contact(Some(true));
    stage.value(26_000);
    stage.wait(60);
    stage.contact(Some(false));
    stage.wait(500);
    assert!(stage.is_on("lamp"));
    stage.wait(40);
    assert!(!stage.is_on("lamp"));
    // And the other way round.
    stage.value(20_000);
    stage.wait(5);
    stage.value(26_000);
    stage.contact(Some(true));
    stage.wait(3600);
    assert!(stage.is_on("lamp"));
    stage.contact(Some(false));
    assert!(!stage.is_on("lamp"));
}

#[test]
fn a_plan_that_goes_or_stops_leaves_nothing_on() {
    let changes: [fn(&mut Stage); 3] = [
        |stage| _ = stage.plans.remove(&1),
        |stage| stage.plans.get_mut(&1).unwrap().runs = false,
        |stage| stage.plans.get_mut(&1).unwrap().target = Target::Output(id("fan")),
    ];
    for change in changes {
        for (does, ends) in [(PlanDoes::While, 0), (PlanDoes::OnFor(600), 500)] {
            let mut stage = Stage::with([door(true, does)]);
            stage.contact(Some(false));
            stage.contact(Some(true));
            stage.now += seconds(100);
            stage.did.clear();
            change(&mut stage);
            stage.follow();
            stage.wait(3600);
            let did = stage.did();
            let mut lamp = did.iter().filter(|(_, name, _)| name == "lamp");
            assert_eq!(lamp.next(), Some(&(100 + ends, "lamp".into(), false)));
            assert_eq!(lamp.next(), None);
        }
    }
}

#[test]
fn a_try_does_it_now() {
    let mut stage = Stage::at(MONDAY, [at(23, 0, EVERY_DAY, PlanDoes::OnFor(60))]);
    stage.plans.get_mut(&1).unwrap().runs = false;
    stage.follow();
    for _ in 0..5 {
        stage.running.attempt(1, true, stage.now, &stage.room);
        stage.look();
    }
    stage.running.attempt(9, true, stage.now, &stage.room);
    stage.wait(120);
    assert_eq!(stage.lamp(), [true, false]);
    stage.running.attempt(1, false, stage.now, &stage.room);
    let unreachable = Some(Err(ControlProblem::Unreachable));
    assert_eq!(stage.last().unwrap().result, unreachable);
}

/// It shows itself only while its door is open, and ends with it.
#[test]
fn a_try_of_what_lasts_ends_with_its_start() {
    let mut open = door(true, PlanDoes::While);
    open.between = Some((22 * 60, 23 * 60));
    let mut stopped = door(true, PlanDoes::While);
    stopped.runs = false;
    for plan in [open, stopped] {
        let mut stage = Stage::at(MONDAY, [plan]);
        stage.contact(Some(false));
        stage.running.attempt(1, true, stage.now, &stage.room);
        stage.contact(Some(true));
        stage.wait(60);
        assert_eq!((stage.lamp(), stage.last()), (vec![], None));
        stage.running.attempt(1, true, stage.now, &stage.room);
        stage.look();
        stage.wait(600);
        assert_eq!(stage.lamp(), [true]);
        stage.contact(Some(false));
        stage.wait(5);
        stage.contact(Some(true));
        stage.wait(60);
        assert_eq!(stage.lamp(), [false]);
    }
}

#[test]
fn nothing_happens_while_it_may_not_run() {
    let plans = [
        at(6, 30, EVERY_DAY, PlanDoes::TurnsOn),
        door(true, PlanDoes::TurnsOn),
    ];
    let mut stage = Stage::at(MONDAY, plans);
    stage.contact(Some(false));
    stage.running.end_role(stage.now);
    stage.can_run = false;
    stage.look();
    stage.contact(Some(true));
    stage.wait(31 * 60);
    assert_eq!(stage.running.deadline(), None);
    // The other EvolOS started it a minute ago.
    stage.can_run = true;
    stage.look();
    stage.wait(3600);
    assert_eq!(stage.lamp(), []);

    // But a short break does not hide the time.
    stage.can_run = false;
    stage.wait(DAY - 3600 - 90);
    stage.can_run = true;
    stage.look();
    assert_eq!(stage.lamp(), []);
    stage.can_run = false;
    stage.wait(60);
    stage.can_run = true;
    stage.look();
    assert_eq!(stage.lamp(), [true]);
}

/// Whatever happens, no plan starts twice in two seconds, it always sleeps, and once
/// nothing holds the lamp any more, it is off.
#[test]
fn any_mix_ends_with_a_lamp_that_is_off() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) % limit
    };
    for _ in 0..300 {
        let mut night = door(true, PlanDoes::While);
        night.between = Some((6 * 60, 6 * 60 + 30));
        let mut both = door(false, PlanDoes::OnFor(90));
        both.target = Target::Group(1);
        let plans = [
            door(true, PlanDoes::While),
            night,
            both,
            warm(Side::Above, 25_000, PlanDoes::OnFor(30)),
            warm(Side::Below, 20_000, PlanDoes::While),
        ];
        let mut stage = Stage::at(MONDAY, plans);
        for _ in 0..200 {
            match random(12) {
                0..=2 => stage.contact([None, OFF, ON][random(3) as usize]),
                3..=4 => stage.value(18_000 + 1_000 * random(10) as i32),
                5 => {
                    let problem = [ControlProblem::Unreachable, ControlProblem::Unconfirmed];
                    let answers = [Ok(()), Ok(()), Err(problem[random(2) as usize])];
                    stage.answer = Some(answers[random(3) as usize]);
                }
                6 => {
                    let number = random(6) as u32;
                    stage.running.attempt(number, true, stage.now, &stage.room);
                    stage.look();
                }
                7 => stage.running.disconnected(stage.now),
                8 => {
                    let number = 1 + random(5) as u32;
                    let plan = stage.plans.get_mut(&number).unwrap();
                    plan.runs = !plan.runs;
                    stage.follow();
                }
                _ => stage.wait(random(100)),
            }
        }
        stage.answer = Some(Ok(()));
        stage.contact(OFF);
        stage.value(22_000);
        stage.wait(3600);
        assert!(!stage.is_on("lamp") && !stage.is_on("fan"));
        assert!(stage.running.still().is_empty());
    }
}

const UNREACHABLE: Result<(), ControlProblem> = Err(ControlProblem::Unreachable);

impl Stage {
    /// Its door was closed, and is open now.
    fn press(&mut self) {
        self.contact(OFF);
        self.contact(ON);
    }

    /// These are the answers to what is open. After that, everything works.
    fn answer_all(&mut self, answers: &[Result<(), ControlProblem>]) {
        let open = core::mem::take(&mut self.open);
        assert_eq!(open.len(), answers.len());
        for (job, answer) in open.into_iter().zip(answers) {
            self.running.result(job, *answer, self.now);
        }
        self.look();
        self.did.clear();
        self.answer = Some(Ok(()));
    }
}

/// Two starts are on their way to a slow device, and only one of them works.
#[test]
fn one_start_that_works_is_enough_for_an_end() {
    for answers in [[Ok(()), UNREACHABLE], [UNREACHABLE, Ok(())]] {
        let mut stage = Stage::with([door(true, PlanDoes::OnFor(600))]);
        stage.answer = None;
        stage.press();
        stage.wait(5);
        stage.press();
        stage.answer_all(&answers);
        stage.wait(3600);
        assert_eq!(stage.lamp(), [false]);

        // The same with two plans.
        for (one, other) in [(600, 60), (60, 600)] {
            let warm = warm(Side::Above, 25_000, PlanDoes::OnFor(other));
            let mut stage = Stage::with([door(true, PlanDoes::OnFor(one)), warm]);
            stage.value(20_000);
            stage.wait(5);
            stage.answer = None;
            stage.press();
            stage.value(26_000);
            stage.answer_all(&answers);
            stage.wait(3600);
            assert_eq!(stage.lamp(), [false], "{one} {other}");
        }
    }
}

/// The door is closed while the other plan does not know yet that its start fails.
#[test]
fn what_another_plan_should_end_goes_off_also_if_that_one_fails() {
    let warm = warm(Side::Above, 25_000, PlanDoes::OnFor(600));
    let mut stage = Stage::with([door(true, PlanDoes::While), warm]);
    stage.value(20_000);
    stage.press();
    stage.wait(5);
    stage.answer = None;
    stage.value(26_000);
    stage.contact(OFF);
    stage.answer_all(&[UNREACHABLE]);
    stage.wait(3600);
    assert!(!stage.is_on("lamp"));
}

/// The no is for the first time that the door was open, and it is open again.
#[test]
fn a_late_no_does_not_end_a_newer_hold() {
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.answer = None;
    for on in [OFF, ON, OFF, ON] {
        stage.contact(on);
        stage.wait(5);
    }
    // On, off, and on again.
    stage.put("lamp", true, true);
    stage.answer_all(&[UNREACHABLE, UNREACHABLE, Ok(())]);
    assert!(stage.running.is_running(1));
    stage.plans.remove(&1);
    stage.follow();
    stage.wait(3600);
    assert!(!stage.is_on("lamp"));
}

#[test]
fn a_plan_that_cannot_switch_it_off_leaves_its_end_to_the_other() {
    for does in [PlanDoes::OnFor(600), PlanDoes::While] {
        let warm = warm(Side::Above, 25_000, PlanDoes::TurnsOff);
        let mut stage = Stage::with([door(true, does), warm]);
        stage.value(20_000);
        stage.press();
        stage.wait(5);
        stage.answer = Some(UNREACHABLE);
        stage.value(26_000);
        stage.answer = Some(Ok(()));
        stage.plans.remove(&1);
        stage.follow();
        stage.wait(3600);
        assert!(!stage.is_on("lamp"));
    }
}

/// It was on already when the plan began, so the plan had nothing to switch.
#[test]
fn a_person_wins_also_if_the_plan_only_found_it_on() {
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.put("lamp", true, true);
    stage.contact(ON);
    stage.wait(60);
    stage.running.switched_elsewhere(&id("lamp"), stage.now);
    stage.plans.remove(&1);
    stage.follow();
    stage.wait(3600);
    assert_eq!(stage.lamp(), []);
}

/// The state of another EvolOS has a time zone that this one does not know.
#[test]
fn without_a_zone_what_lasts_still_ends_with_its_start() {
    for on in [OFF, None] {
        let mut day = door(true, PlanDoes::While);
        day.between = Some((0, 1439));
        let mut stage = Stage::at(MONDAY, [day]);
        stage.press();
        stage.running.set_zone(None);
        stage.wait(60);
        assert_eq!(stage.lamp(), [true]);
        stage.contact(on);
        stage.wait(OLD.as_secs());
        assert_eq!(stage.lamp(), [false]);
    }
}

/// The clock of the PC was a day ahead, or a person flies over the date line.
#[test]
fn a_day_that_comes_again_starts_its_plans_again() {
    let mut stage = Stage::at(MONDAY + 24 * 60, [at(6, 30, EVERY_DAY, PlanDoes::TurnsOn)]);
    stage.wait(31 * 60);
    assert_eq!(stage.lamp(), [true]);
    stage.set_time(MONDAY + 31);
    stage.wait(DAY);
    assert_eq!(stage.did().len(), 1);

    let mut stage = Stage::at(MONDAY, [at(20, 0, EVERY_DAY, PlanDoes::TurnsOn)]);
    for (zone, time) in [("Pacific/Auckland", 3 * 3600), ("Pacific/Honolulu", DAY)] {
        stage.running.set_zone(evolos_zones::find(zone));
        stage.look();
        stage.wait(time);
        assert_eq!(stage.lamp(), [true], "{zone}");
    }
}

/// What was on before it still has to go off if a new order for it does not work, and that
/// also if the plan goes or EvolOS starts again before the next try.
#[test]
fn what_is_on_goes_off_also_if_holding_it_fails() {
    for (is_tried, is_restart) in [(false, false), (false, true), (true, false), (true, true)] {
        let other = warm(Side::Below, 20_000, PlanDoes::While);
        let does = match is_tried {
            true => PlanDoes::While,
            false => PlanDoes::OnFor(9),
        };
        let mut stage = Stage::with([door(true, does), other]);
        stage.value(22_000);
        stage.press();
        stage.wait(5);
        stage.answer = None;
        if is_tried {
            stage.running.attempt(1, true, stage.now, &stage.room);
            stage.look();
        } else {
            stage.value(19_000);
        }
        stage.wait(5);
        stage.answer_all(&[UNREACHABLE]);
        stage.answer = Some(Ok(()));
        assert!(stage.is_on("lamp"));
        stage.plans.clear();
        if is_restart {
            stage.restart(stage.running.still(), None);
        }
        stage.follow();
        stage.wait(3600);
        assert!(!stage.is_on("lamp"), "{is_tried} {is_restart}");
    }
}

/// The hold finds the lamp on, while an "off" and a new start of others are on their way.
#[test]
fn a_hold_does_not_forget_the_start_of_another_plan() {
    let off = warm(Side::Above, 25_000, PlanDoes::TurnsOff);
    let short = warm(Side::Above, 90_000, PlanDoes::OnFor(4));
    let mut stage = Stage::with([door(true, PlanDoes::While), off, short]);
    stage.press();
    stage.plans.get_mut(&1).unwrap().runs = false;
    stage.restart(stage.running.still(), None);
    stage.value(20_000);
    stage.contact(ON);
    stage.wait(1);
    stage.answer = None;
    stage.value(26_000);
    stage.wait(1);
    stage.running.attempt(3, true, stage.now, &stage.room);
    stage.look();
    stage.plans.get_mut(&1).unwrap().runs = true;
    stage.follow();
    stage.answer_all(&[Ok(()), Ok(())]);
    stage.contact(OFF);
    stage.wait(3600);
    assert!(!stage.is_on("lamp"));
}

/// Answers come late, in their order, and some of them are a no. Whatever happens, the lamp
/// is off at the end.
#[test]
fn slow_devices_leave_nothing_on() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) % limit
    };
    for round in 0..1000 {
        let mut both = door(false, PlanDoes::OnFor(9));
        both.target = Target::Group(1);
        let mut off = warm(Side::Above, 24_000, PlanDoes::TurnsOff);
        off.target = Target::Group(1);
        let plans = [
            door(true, PlanDoes::While),
            door(true, PlanDoes::OnFor(4)),
            both,
            warm(Side::Above, 25_000, PlanDoes::OnFor(30)),
            warm(Side::Below, 20_000, PlanDoes::While),
            off,
        ];
        let mut stage = Stage::with(plans);
        stage.answer = None;
        let mut queue = VecDeque::new();
        for step in 0..130 {
            let is_calm = step >= 100;
            match random(10) {
                _ if is_calm => {
                    stage.contact(OFF);
                    stage.wait(30);
                    stage.value(22_000);
                }
                0..=2 => stage.contact([None, OFF, ON][random(3) as usize]),
                3..=4 => stage.value(18_000 + 1_000 * random(10) as i32),
                5 => {
                    let number = 1 + random(6) as u32;
                    stage.running.attempt(number, true, stage.now, &stage.room);
                    stage.look();
                }
                6 => {
                    let plan = stage.plans.get_mut(&(1 + random(6) as u32)).unwrap();
                    plan.runs = !plan.runs;
                    stage.follow();
                }
                _ => stage.wait(random(20)),
            }
            loop {
                let open = core::mem::take(&mut stage.open);
                queue.extend(open.into_iter().zip(stage.did()));
                if !is_calm && random(3) > 0 {
                    break;
                }
                let Some((job, (_, name, on))) = queue.pop_front() else {
                    break;
                };
                let answer = match random(4) {
                    2 if !is_calm => UNREACHABLE,
                    3 if !is_calm => Err(ControlProblem::Unconfirmed),
                    _ => Ok(()),
                };
                let arrived = answer.is_ok() || answer != UNREACHABLE && random(2) == 0;
                if arrived {
                    stage.put(&name, on, true);
                }
                stage.running.result(job, answer, stage.now);
                stage.look();
            }
        }
        assert!(!stage.is_on("lamp") && !stage.is_on("fan"), "{round}");
        assert!(stage.running.still().is_empty(), "{round}");
    }
}
