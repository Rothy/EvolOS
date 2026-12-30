//! Plans with invented times and invented outputs, without device management.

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
        (false, true, vec![false]),
        (true, true, vec![]),
        (false, false, vec![]),
    ] {
        let mut stage = Stage::with([door(true, PlanDoes::While)]);
        stage.put("lamp", is_on, true);
        stage.contact(Some(is_open));
        assert_eq!(stage.lamp(), expected, "{is_open} {is_on}");
        assert_eq!(stage.running.is_running(1), is_open);
    }

    // It was on, and its contact never comes back.
    let mut stage = Stage::with([door(true, PlanDoes::While)]);
    stage.contact(Some(true));
    let still = stage.running.still();
    stage.restart(still.clone(), None);
    stage.wait(OLD.as_secs());
    assert_eq!(stage.did(), [(OLD.as_secs(), "lamp".into(), false)]);
    // Or it does.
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
    stage.contact(Some(false));
    stage.wait(5);
    stage.contact(Some(true));
    assert_eq!(stage.lamp(), [false, true]);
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
