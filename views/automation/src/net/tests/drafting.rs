//! Making and changing an automation, and everything that can come in between.

use super::*;
use crate::nets::About;
use evolos_protocol::{Side, WORKDAYS};

/// Every day at 8:00, the lamp goes on.
fn new_draft(view: &mut Automation) {
    act(view, Step::New);
    draft(view, DraftStep::Begins(Kind::Times));
    let lamp = number(view, &lamp().id);
    draft(view, DraftStep::Output(lamp));
}

fn answer(view: &mut Automation, id: u32, is_saved: bool) {
    view.event(if is_saved {
        AutomationEvent::Chosen { id }
    } else {
        AutomationEvent::NotChosen { id }
    });
    view.view(&mut Fonts::new(), SIZE);
}

fn save(view: &mut Automation) -> (u32, Option<u32>, Plan) {
    draft(view, DraftStep::Save);
    sent(view)
}

fn open(view: &Automation) -> Option<Part> {
    view.net.draft.as_ref().and_then(|draft| draft.open)
}

#[test]
fn a_person_makes_one_step_by_step() {
    let mut view = home();
    act(&mut view, Step::New);
    assert!(says(&mut view, "Choose what starts it"));
    assert_eq!(open(&view), Some(Part::Start), "the first question is open");
    draft(&mut view, DraftStep::Save);
    assert_eq!(view.take_effects(), [], "something is missing");
    draft(&mut view, DraftStep::Begins(Kind::Times));
    assert_eq!(open(&view), Some(Part::Time));
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    draft(&mut view, DraftStep::Turn(Dial::Minute, true));
    draft(&mut view, DraftStep::Days(0b1_1111));
    assert!(says(&mut view, "From Monday to Friday"));
    draft(&mut view, DraftStep::Done);
    assert_eq!(open(&view), Some(Part::Target), "the next question");
    let lamp_number = number(&view, &lamp().id);
    draft(&mut view, DraftStep::Output(lamp_number));
    assert_eq!(open(&view), None);
    draft(&mut view, DraftStep::Does(PlanDoes::OnFor(0)));
    draft(&mut view, DraftStep::Long(300));
    let (id, number, plan) = save(&mut view);
    let start = PlanStart::At {
        minute: 9 * 60 + 5,
        days: 0b1_1111,
    };
    assert_eq!(
        (number, &plan),
        (None, &super::plan(start, lamp().id, PlanDoes::OnFor(300)))
    );
    assert!(says(&mut view, "Saving") && view.is_waiting());
    // The cell tells of the plan before it answers.
    learn(&mut view, 30, &plan);
    answer(&mut view, id, true);
    assert!(view.net.draft.is_none() && !view.is_waiting());
    assert_eq!(view.selected_plan(), Some(30));
    assert!(says(
        &mut view,
        "From Monday to Friday at 09:05, EvolOS turns Lamp on for 5 minutes."
    ));
}

/// Friday, 1 January 2027, 12:30 on the wall.
const FRIDAY: u32 = 20_819;
const NOON: u64 = (FRIDAY as u64 * 24 * 60 + 750) * 60_000;

#[test]
fn a_person_chooses_a_single_time() {
    let mut view = home();
    new_draft(&mut view);
    draft(&mut view, DraftStep::Open(Part::Time));
    assert!(
        !says(&mut view, "Only once"),
        "nobody knows which day it is"
    );
    view.set_clock(Some(NOON));
    assert!(says(&mut view, "Only once"));
    draft(&mut view, DraftStep::Once);
    let start = |view: &Automation| view.net.draft.as_ref().unwrap().start.clone();
    let once = |day, minute| Some(PlanStart::Once { day, minute });
    // It is noon, so 8:00 is tomorrow.
    assert_eq!(start(&view), once(FRIDAY + 1, 480));
    assert!(says(&mut view, "Only tomorrow at 08:00"));
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    assert_eq!(start(&view), once(FRIDAY + 1, 540));
    // The next Monday, and not each one.
    draft(&mut view, DraftStep::Day(0));
    assert_eq!(start(&view), once(FRIDAY + 3, 540));
    assert!(says(&mut view, "Only on Monday, 4 January at 09:00"));
    draft(&mut view, DraftStep::Day(4));
    assert_eq!(start(&view), once(FRIDAY + 7, 540), "today it is over");
    draft(&mut view, DraftStep::Does(PlanDoes::While));
    assert!(!says(&mut view, "as long as it lasts"));
    draft(&mut view, DraftStep::Days(EVERY_DAY));
    assert_eq!(start(&view), Some(at(540)));
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    for _ in 0..3 {
        draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    }
    draft(&mut view, DraftStep::Once);
    assert_eq!(start(&view), once(FRIDAY, 780));
    assert!(says(&mut view, "Afterwards, this goes by itself."));

    // Whoever waits until it is over has to choose again.
    view.set_clock(Some(NOON + 30 * 60_000));
    assert!(says(&mut view, "This time is over. Choose another one."));
    draft(&mut view, DraftStep::Save);
    assert_eq!(view.take_effects(), []);
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    let (_, _, plan) = save(&mut view);
    let start = once(FRIDAY, 840).unwrap();
    assert_eq!(plan, super::plan(start, lamp().id, PlanDoes::TurnsOn));
}

#[test]
fn a_single_time_stands_in_the_net() {
    let mut view = home();
    view.set_clock(Some(NOON));
    let start = PlanStart::Once {
        day: FRIDAY + 1,
        minute: 420,
    };
    let once = plan(start.clone(), lamp().id, PlanDoes::TurnsOn);
    learn(&mut view, 9, &once);
    let key = Key::Once(FRIDAY + 1, 420);
    node(&mut view, &key);
    assert!(says(
        &mut view,
        "Only tomorrow at 07:00, EvolOS turns Lamp on."
    ));
    assert!(says(&mut view, "Afterwards, this goes by itself."));
    // At midnight, tomorrow is today.
    view.set_clock(Some(NOON + 12 * 3_600_000));
    assert!(says(&mut view, "Only today at 07:00"));
    learn_with(&mut view, 9, &once, PlanState::Missed, None);
    view.set_clock(Some(NOON + 48 * 3_600_000));
    assert!(says(&mut view, "Only yesterday at 07:00"));
    assert!(says(&mut view, "EvolOS was probably off then"));
    // The same time is over, so another one begins with a choice.
    act(&mut view, Step::New);
    assert_eq!(view.net.draft.as_ref().unwrap().start, Some(start));
}

#[test]
fn a_person_chooses_sunset() {
    let mut view = home();
    new_draft(&mut view);
    draft(&mut view, DraftStep::Open(Part::Time));
    view.set_clock(Some(NOON));
    assert!(!says(&mut view, "Sunset"), "nobody knows where this is");
    view.set_zone("Europe/Berlin");
    let start = |view: &Automation| view.net.draft.as_ref().unwrap().start.clone();
    let by_sun = |sets, after, days| Some(PlanStart::Sun { sets, after, days });
    draft(&mut view, DraftStep::Days(WORKDAYS));
    draft(&mut view, DraftStep::Sun(true));
    assert_eq!(start(&view), by_sun(true, 0, WORKDAYS));
    assert!(says(&mut view, "at sunset"));
    // The US Naval Observatory says 16:03 for that day.
    assert!(says(&mut view, "Today, that is at 16:03."));
    for _ in 0..2 {
        draft(&mut view, DraftStep::Turn(Dial::Sun, false));
    }
    assert_eq!(start(&view), by_sun(true, -30, WORKDAYS));
    assert!(says(&mut view, "30 minutes before sunset"));
    assert!(says(&mut view, "Today, that is at 15:33."));
    for _ in 0..30 {
        draft(&mut view, DraftStep::Turn(Dial::Sun, true));
    }
    assert_eq!(
        start(&view),
        by_sun(true, 180, WORKDAYS),
        "that is the most"
    );
    draft(&mut view, DraftStep::Day(5));
    draft(&mut view, DraftStep::Sun(false));
    assert_eq!(start(&view), by_sun(false, 180, WORKDAYS | 1 << 5));
    draft(&mut view, DraftStep::Days(EVERY_DAY));
    draft(&mut view, DraftStep::Sun(true));
    for _ in 0..12 {
        draft(&mut view, DraftStep::Turn(Dial::Sun, false));
    }
    assert_eq!(start(&view), by_sun(true, 0, EVERY_DAY));
    draft(&mut view, DraftStep::Does(PlanDoes::While));
    assert!(!says(&mut view, "as long as it lasts"));

    // Another start begins with the time that the person has just seen.
    draft(&mut view, DraftStep::Open(Part::Time));
    draft(&mut view, DraftStep::Clock);
    assert_eq!(start(&view), Some(at(16 * 60 + 3)));
    draft(&mut view, DraftStep::Sun(true));
    draft(&mut view, DraftStep::Once);
    let once = PlanStart::Once {
        day: FRIDAY,
        minute: 16 * 60 + 3,
    };
    assert_eq!(start(&view), Some(once));
    draft(&mut view, DraftStep::Sun(false));
    draft(&mut view, DraftStep::Once);
    let Some(PlanStart::Once { day, .. }) = start(&view) else {
        panic!("it is a single time");
    };
    assert_eq!(day, FRIDAY + 1, "today, the sun is up");
    draft(&mut view, DraftStep::Sun(true));
    // Automation has heard of the place.
    view.take_effects();
    let (_, _, plan) = save(&mut view);
    let start = by_sun(true, 0, EVERY_DAY).unwrap();
    assert_eq!(plan, super::plan(start, lamp().id, PlanDoes::TurnsOn));
}

#[test]
fn sunset_stands_in_the_net_with_the_time_of_today() {
    let mut view = home();
    view.set_clock(Some(NOON));
    let start = PlanStart::Sun {
        sets: true,
        after: 0,
        days: EVERY_DAY,
    };
    learn(
        &mut view,
        9,
        &plan(start.clone(), lamp().id, PlanDoes::TurnsOn),
    );
    assert!(says(&mut view, "Sunset") && !says(&mut view, "Sunset, 16:03"));
    view.set_zone("Europe/Berlin");
    assert!(says(&mut view, "Sunset, 16:03"));
    // It stands between the clock times, by its time of today.
    let morning = plan(at(420), lamp().id, PlanDoes::TurnsOff);
    learn(&mut view, 10, &morning);
    view.view(&mut Fonts::new(), SIZE);
    let sunset = Key::Sun(true, 0, EVERY_DAY);
    let [first, last] = [420, 1320].map(|minute| Key::Time(minute, EVERY_DAY));
    let times = [first, sunset.clone(), last].map(|key| key.id());
    let nodes = stops(&mut view).into_iter().filter_map(|step| match step {
        Step::Node(id) => Some(id).filter(|id| times.contains(id)),
        _ => None,
    });
    assert_eq!(nodes.collect::<Vec<u64>>(), times);

    node(&mut view, &sunset);
    assert!(says(
        &mut view,
        "Every day at sunset, EvolOS turns Lamp on."
    ));
    assert!(says(&mut view, "It starts next today at 16:03."));
    // In the evening, the next one is tomorrow. In a month, the sun sets later.
    view.set_clock(Some(NOON + 6 * 3_600_000));
    assert!(says(&mut view, "It starts next tomorrow at 16:0"));
    view.set_clock(Some(NOON + 31 * 24 * 3_600_000));
    assert!(says(&mut view, "Sunset, 16:5"));
    act(&mut view, Step::New);
    assert_eq!(view.net.draft.as_ref().unwrap().start, Some(start));
}

#[test]
fn a_draft_begins_with_what_is_selected() {
    let mut view = home();
    node(&mut view, &Key::Output(lights().id));
    act(&mut view, Step::New);
    let of = |view: &Automation| {
        let draft = view.net.draft.as_ref().unwrap();
        (draft.start.clone(), draft.target.clone(), draft.open)
    };
    let target = Some(Target::Output(lights().id));
    assert_eq!(of(&view), (None, target, Some(Part::Start)));
    draft(&mut view, DraftStep::Cancel);
    node(&mut view, &Key::Contact(button().id));
    act(&mut view, Step::New);
    let start = PlanStart::Contact {
        thing: button().id,
        on: true,
    };
    assert_eq!(of(&view), (Some(start), None, Some(Part::Target)));
    draft(&mut view, DraftStep::Cancel);
    // A window begins with that it opens.
    node(&mut view, &Key::Room("kitchen".into()));
    let window = window(4, "Kitchen", None).id;
    node(&mut view, &Key::Contact(window.clone()));
    act(&mut view, Step::New);
    let start = PlanStart::Contact {
        thing: window,
        on: false,
    };
    assert_eq!(of(&view).0, Some(start));
    assert!(says(&mut view, "opens"));
}

#[test]
fn the_net_fills_a_draft_too() {
    let mut view = home();
    act(&mut view, Step::New);
    node(&mut view, &Key::Contact(button().id));
    node(&mut view, &Key::Output(lights().id));
    let (_, _, plan) = save(&mut view);
    let start = PlanStart::Contact {
        thing: button().id,
        on: true,
    };
    assert_eq!(plan, super::plan(start, lights().id, PlanDoes::TurnsOn));
}

#[test]
fn only_what_does_no_harm_can_be_chosen() {
    let mut view = home();
    let forbidden = Thing {
        may_switch: false,
        ..output(8, "bell", "Hall", None)
    };
    view.event(AutomationEvent::Thing(forbidden.clone()));
    let both = [lamp().id, boiler().id].map(Member::Thing);
    tell(&mut view, 8, &group("Mixed", both, None), Watched::Well);
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Open(Part::Target));
    for text in [
        "Nobody said that this can do no harm",
        "EvolOS may not switch this",
        "Part of it may not switch by itself",
        "Show devices",
    ] {
        assert!(says(&mut view, text), "{text}");
    }
    for id in [boiler().id, forbidden.id] {
        let number = number(&view, &id);
        assert!(!stops(&mut view).contains(&Step::Draft(DraftStep::Output(number))));
        draft(&mut view, DraftStep::Output(number));
    }
    draft(&mut view, DraftStep::Group(8));
    assert!(view.net.draft.as_ref().unwrap().target.is_none());
    draft(&mut view, DraftStep::Group(7));
    let target = view.net.draft.as_ref().unwrap().target.clone();
    assert_eq!(target, Some(Target::Group(7)));
}

#[test]
fn a_time_lasts_for_no_time() {
    let mut view = home();
    act(&mut view, Step::New);
    node(&mut view, &Key::Contact(button().id));
    node(&mut view, &Key::Output(lamp().id));
    draft(&mut view, DraftStep::Does(PlanDoes::While));
    draft(&mut view, DraftStep::Open(Part::Between));
    for text in ["While", "EvolOS does this only from", "22:00", "06:00"] {
        assert!(says(&mut view, text), "{text}");
    }
    draft(&mut view, DraftStep::Begins(Kind::Times));
    let (_, _, plan) = save(&mut view);
    assert_eq!((plan.does, plan.between), (PlanDoes::TurnsOn, None));
    assert!(plan.check().is_ok());
    // And nobody can say it afterwards.
    let mut view = home();
    new_draft(&mut view);
    draft(&mut view, DraftStep::Open(Part::Does));
    assert!(!stops(&mut view).contains(&Step::Draft(DraftStep::Does(PlanDoes::While))));
    draft(&mut view, DraftStep::Does(PlanDoes::While));
    assert_eq!(view.net.draft.as_ref().unwrap().does, PlanDoes::TurnsOn);
}

#[test]
fn a_value_has_a_side_and_a_limit() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Values));
    let (number, one) = view.sensors.all().next().unwrap();
    let sensor = one.id.clone();
    draft(&mut view, DraftStep::Value(number));
    assert!(says(&mut view, "Now it is 21 °C."));
    draft(&mut view, DraftStep::Above(false));
    act(&mut view, Step::Draft(DraftStep::Dial(Dial::Limit)));
    for _ in 0..4 {
        press(&mut view, keys::BACKSPACE);
    }
    write(&mut view, "x-3,5");
    draft(&mut view, DraftStep::Done);
    let lamp = super::number(&view, &lamp().id);
    draft(&mut view, DraftStep::Output(lamp));
    let (_, _, plan) = save(&mut view);
    let start = PlanStart::Value {
        sensor,
        side: Side::Below,
        at: -3_500,
    };
    assert_eq!(plan.start, start);
}

#[test]
fn a_number_without_sense_is_not_saved() {
    let mut view = home();
    new_draft(&mut view);
    draft(&mut view, DraftStep::Does(PlanDoes::OnFor(0)));
    act(&mut view, Step::Draft(DraftStep::Dial(Dial::Long)));
    write(&mut view, "99999");
    assert!(says(&mut view, "Write a time of at most 24 hours."));
    draft(&mut view, DraftStep::Save);
    assert_eq!(view.take_effects(), []);
    draft(&mut view, DraftStep::Days(0));
    draft(&mut view, DraftStep::Long(60));
    assert!(says(&mut view, "Choose at least one day."));
    draft(&mut view, DraftStep::Save);
    assert_eq!(view.take_effects(), []);
}

#[test]
fn a_time_can_be_written_like_on_a_clock() {
    let mut view = home();
    new_draft(&mut view);
    act(&mut view, Step::Draft(DraftStep::Open(Part::Time)));
    for (text, minute) in [
        ("2145", 21 * 60 + 45),
        ("0905", 9 * 60 + 5),
        // No hour begins with a 7, so the minutes come next.
        ("730", 7 * 60 + 30),
        ("0000", 0),
    ] {
        act(&mut view, Step::Draft(DraftStep::Dial(Dial::Hour)));
        write(&mut view, text);
        let start = view.net.draft.as_ref().unwrap().start.clone();
        assert_eq!(start, Some(at(minute)), "{text}");
    }
    act(&mut view, Step::Draft(DraftStep::Turn(Dial::Minute, false)));
    let start = view.net.draft.as_ref().unwrap().start.clone();
    assert_eq!(
        start,
        Some(at(23 * 60 + 55)),
        "before midnight is the evening"
    );
}

#[test]
fn what_was_not_saved_stays_with_words() {
    let mut view = home();
    new_draft(&mut view);
    let (id, ..) = save(&mut view);
    draft(&mut view, DraftStep::Cancel);
    assert!(view.net.draft.is_some(), "it is on its way");
    answer(&mut view, id, false);
    assert!(says(
        &mut view,
        "EvolOS could not save this. Select \"Save\" once more."
    ));
    let (id, _, plan) = save(&mut view);
    // The cell is lost before it answers.
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    learn_net(&mut view, 1, &Net::default());
    view.event(AutomationEvent::Thing(lamp()));
    assert!(says(&mut view, "EvolOS could not save this."));
    assert_eq!(view.net.draft.as_ref().unwrap().plan(), Some(plan.clone()));
    // It was saved after all.
    learn(&mut view, 40, &plan);
    assert!(view.net.draft.is_none());
    view.view(&mut Fonts::new(), SIZE);
    assert_eq!(view.selected_plan(), Some(40));
    answer(&mut view, id, true);
    assert_eq!(view.selected_plan(), Some(40));
}

#[test]
fn no_answer_is_a_no_after_a_while() {
    let mut view = home();
    new_draft(&mut view);
    save(&mut view);
    view.tick(NOW + Duration::from_secs(89));
    assert!(view.nets.is_saving(About::Draft));
    view.tick(NOW + Duration::from_secs(91));
    assert!(!view.is_waiting() && says(&mut view, "EvolOS could not save this."));
}

#[test]
fn somebody_else_changes_or_removes_it_meanwhile() {
    let mut view = home();
    view.propose_to_remove(1);
    act(&mut view, Step::AskToRemove(false));
    act(&mut view, Step::Change);
    // Nothing was done with it yet, so it follows.
    let later = plan(at(23 * 60), lights().id, PlanDoes::TurnsOff);
    learn(&mut view, 1, &later);
    assert!(says(&mut view, "23:00") && !says(&mut view, "Somebody else"));
    draft(&mut view, DraftStep::Does(PlanDoes::TurnsOn));
    learn(&mut view, 1, &evening());
    assert!(says(
        &mut view,
        "Somebody else has just changed this automation."
    ));
    let mut mine = later;
    mine.does = PlanDoes::TurnsOn;
    let (id, number, plan) = save(&mut view);
    assert_eq!((number, &plan), (Some(1), &mine));
    answer(&mut view, id, false);
    view.event(AutomationEvent::PlanGone(1));
    assert!(says(
        &mut view,
        "Somebody else has just removed this automation."
    ));
    assert_eq!(save(&mut view).1, None, "a new one");
}

#[test]
fn a_net_that_goes_leaves_the_draft() {
    let mut view = home();
    let garden = Net {
        name: "Garden".into(),
        ..Net::default()
    };
    learn_net(&mut view, 2, &garden);
    act(&mut view, Step::Net(2));
    new_draft(&mut view);
    view.event(AutomationEvent::NetGone(2));
    assert!(says(&mut view, "Lamp"));
    assert_eq!(save(&mut view).2.net, 1);
}

#[test]
fn trying_stopping_and_removing_go_to_the_cell() {
    let mut view = home();
    node(&mut view, &Key::Output(lights().id));
    act(&mut view, Step::Try);
    assert_eq!(view.take_effects(), [AutomationRequest::TryPlan(1)]);
    act(&mut view, Step::Try);
    assert_eq!(view.take_effects(), [], "once is enough");
    assert!(says(&mut view, "EvolOS tries it now."));
    let last = LastRun {
        at: NOW,
        result: Some(Ok(())),
    };
    learn_with(&mut view, 1, &evening(), PlanState::Ready, Some(last));
    assert!(says(&mut view, "It has just worked."));

    act(&mut view, Step::Runs(false));
    let (id, number, stopped) = sent(&mut view);
    assert_eq!((number, stopped.runs), (Some(1), false));
    answer(&mut view, id, false);
    assert!(says(
        &mut view,
        "EvolOS could not save this. Select it once more."
    ));
    learn_with(&mut view, 1, &stopped, PlanState::Stopped, None);
    assert!(says(&mut view, "It is stopped.") && stops(&mut view).contains(&Step::Runs(true)));

    act(&mut view, Step::Remove);
    assert_eq!(view.take_effects(), [], "it asks first");
    act(&mut view, Step::AskToRemove(true));
    assert!(says(&mut view, "Remove this automation?"));
    act(&mut view, Step::AskToRemove(false));
    act(&mut view, Step::AskToRemove(true));
    act(&mut view, Step::Remove);
    let effects = view.take_effects();
    let [AutomationRequest::RemovePlan { id, number: 1 }] = effects[..] else {
        panic!("{effects:?}");
    };
    answer(&mut view, id, false);
    assert!(says(&mut view, "EvolOS could not remove this."));
    view.event(AutomationEvent::PlanGone(1));
    assert!(!says(&mut view, "22:00") && view.selected_plan().is_none());
}

#[test]
fn whoever_only_looks_can_change_nothing() {
    let mut view = home();
    view.event(AutomationEvent::Devices(DevicesState::Passive));
    node(&mut view, &Key::Output(lights().id));
    let steps = stops(&mut view);
    for step in [Step::Change, Step::Try, Step::Runs(false), Step::New] {
        assert!(!steps.contains(&step), "{step:?}");
        act(&mut view, step);
    }
    assert_eq!(view.take_effects(), []);
    assert!(view.net.draft.is_none());
}

#[test]
fn closing_the_view_keeps_what_was_begun() {
    let mut view = home();
    new_draft(&mut view);
    view.act(Action::Close);
    assert!(says(&mut view, "Lamp") && view.net.draft.is_some());
    act(&mut view, Step::Things);
    act(&mut view, Step::ToNet);
    assert!(view.net.draft.is_some());
}

/// A list that changes below the finger must not choose something else.
#[test]
fn a_thing_that_goes_is_not_chosen() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Open(Part::Target));
    let lamp_number = number(&view, &lamp().id);
    view.event(AutomationEvent::Gone(lamp().id));
    draft(&mut view, DraftStep::Output(lamp_number));
    draft(&mut view, DraftStep::Output(9999));
    draft(&mut view, DraftStep::Group(9999));
    draft(&mut view, DraftStep::Contact(9999));
    draft(&mut view, DraftStep::Value(9999));
    let draft = view.net.draft.as_ref().unwrap();
    assert!(draft.target.is_none() && draft.start.is_none());
}

#[test]
fn only_looking_at_the_times_limits_nothing() {
    let between = |view: &Automation| view.net.draft.as_ref().unwrap().between;
    let mut view = home();
    node(&mut view, &Key::Output(lamp().id));
    act(&mut view, Step::Change);
    let look = DraftStep::Open(Part::Between);
    draft(&mut view, look);
    assert!(says(&mut view, "from 22:00 to 06:00") && between(&view).is_some());
    draft(&mut view, look);
    assert_eq!(between(&view), None);
    draft(&mut view, look);
    draft(&mut view, DraftStep::Open(Part::Does));
    assert_eq!(between(&view), None);
    draft(&mut view, look);
    act(&mut view, Step::Back);
    assert_eq!(between(&view), None);
    // Whoever agrees or changes them wants them.
    draft(&mut view, look);
    draft(&mut view, DraftStep::Done);
    assert_eq!(between(&view), Some((22 * 60, 6 * 60)));
    draft(&mut view, DraftStep::Open(Part::Between));
    draft(&mut view, DraftStep::AnyTime);
    draft(&mut view, look);
    draft(&mut view, DraftStep::Turn(Dial::FromHour, true));
    draft(&mut view, look);
    assert_eq!(between(&view), Some((23 * 60, 6 * 60)));
    draft(&mut view, DraftStep::AnyTime);
    draft(&mut view, look);
    assert_eq!(
        save(&mut view).2.between,
        Some((22 * 60, 6 * 60)),
        "they saw it"
    );
}

#[test]
fn choosing_a_time_once_more_keeps_it() {
    let mut view = home();
    new_draft(&mut view);
    draft(&mut view, DraftStep::Open(Part::Time));
    draft(&mut view, DraftStep::Turn(Dial::Hour, true));
    draft(&mut view, DraftStep::Days(0b1));
    draft(&mut view, DraftStep::Begins(Kind::Times));
    let start = PlanStart::At {
        minute: 9 * 60,
        days: 0b1,
    };
    assert_eq!(save(&mut view).2.start, start);
}

/// Nothing that a person made goes away without a word.
#[test]
fn unsaved_work_comes_first() {
    let garden = Net {
        name: "Garden".into(),
        ..Net::default()
    };
    let mut view = home();
    learn_net(&mut view, 2, &garden);
    new_draft(&mut view);
    let left = "You have not saved this one yet.";
    assert!(!says(&mut view, left));
    act(&mut view, Step::Net(2));
    assert!(!says(&mut view, "08:00"));
    act(&mut view, Step::New);
    assert!(says(&mut view, "08:00") && says(&mut view, left));
    // The same holds while it is being saved, and after that has failed.
    let (id, ..) = save(&mut view);
    act(&mut view, Step::Net(2));
    act(&mut view, Step::New);
    assert!(says(&mut view, "Saving"));
    answer(&mut view, id, false);
    assert!(says(&mut view, "EvolOS could not save this."));
    draft(&mut view, DraftStep::Cancel);
    act(&mut view, Step::Net(2));
    act(&mut view, Step::New);
    assert_eq!(view.net.draft.as_ref().map(|draft| draft.net), Some(2));
}

#[test]
fn escape_keeps_what_a_person_has_made() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    press(&mut view, keys::ESCAPE);
    assert_eq!(open(&view), None);
    assert_eq!(press(&mut view, keys::ESCAPE), Some(Action::Close));
    view.act(Action::Close);
    assert!(says(&mut view, "08:00"), "it is there when they come back");
    draft(&mut view, DraftStep::Cancel);
    assert!(view.net.draft.is_none());

    act(&mut view, Step::New);
    press(&mut view, keys::ESCAPE);
    press(&mut view, keys::ESCAPE);
    assert!(view.net.draft.is_none(), "there was nothing in it");
}
