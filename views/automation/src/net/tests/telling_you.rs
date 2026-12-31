//! What a person wants to be told: how they say it, and how they hear of it.

use evolos_actions::wanted_plan;
use evolos_elements::content::Tone;

use super::*;
use crate::{Meant, tests::cards::freezer};

/// Friday, 1 January 2027, 12:30 on the wall.
const FRIDAY: u32 = 20_819;
const NOON: u64 = (FRIDAY as u64 * 24 * 60 + 750) * 60_000;

fn tells(start: PlanStart, words: &str) -> Plan {
    Plan {
        target: Target::You(words.into()),
        ..plan(start, lamp().id, PlanDoes::Tells)
    }
}

fn opens() -> PlanStart {
    let thing = window(4, "Kitchen", Some(true)).id;
    PlanStart::Contact { thing, on: false }
}

fn once(minute: u16) -> PlanStart {
    let day = FRIDAY;
    PlanStart::Once { day, minute }
}

fn ran(at: Duration) -> Option<LastRun> {
    let result = Some(Ok(()));
    Some(LastRun { at, result })
}

fn alert(view: &Automation) -> (String, String) {
    let alert = view.alert().unwrap();
    assert_eq!(alert.tone, Tone::Info, "nothing is wrong");
    (alert.title, alert.text)
}

#[test]
fn a_person_makes_a_reminder_step_by_step() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Times));
    draft(&mut view, DraftStep::Done);
    assert!(says(&mut view, "Tell me"));
    draft(&mut view, DraftStep::You);
    assert!(says(&mut view, "What should EvolOS say?") && says(&mut view, "your words"));
    let model = &view.net.model;
    let path = model.path(Source::Draft).unwrap();
    assert_eq!(model.places[path.place].name, "Without a room");
    draft(&mut view, DraftStep::Save);
    assert_eq!(view.take_effects(), [], "nobody would know why");
    // Whoever writes now means that field.
    write(&mut view, "Take the bins out ");
    assert!(says(&mut view, "Take the bins out"));
    press(&mut view, keys::ENTER);
    assert_eq!(view.net.draft.as_ref().unwrap().open, None);
    draft(&mut view, DraftStep::Save);
    let (_, _, plan) = sent(&mut view);
    assert_eq!(plan, tells(at(480), "Take the bins out"));

    // A lamp in place of it. Nobody can turn a person on.
    let mut view = home();
    learn(&mut view, 30, &plan);
    view.select_plan(30);
    act(&mut view, Step::Change);
    draft(&mut view, DraftStep::Does(PlanDoes::TurnsOff));
    assert!(view.net.draft.as_ref().unwrap().is_untouched());
    draft(&mut view, DraftStep::Open(Part::Target));
    let lamp_number = number(&view, &lamp().id);
    draft(&mut view, DraftStep::Output(lamp_number));
    draft(&mut view, DraftStep::Save);
    let (_, number, changed) = sent(&mut view);
    assert_eq!(number, Some(30));
    assert_eq!(changed, super::plan(at(480), lamp().id, PlanDoes::TurnsOn));
}

#[test]
fn a_contact_needs_no_words() {
    let mut view = home();
    act(&mut view, Step::New);
    draft(&mut view, DraftStep::Begins(Kind::Contacts));
    let window = number(&view, &window(4, "Kitchen", None).id);
    draft(&mut view, DraftStep::Contact(window));
    draft(&mut view, DraftStep::You);
    assert_eq!(view.net.draft.as_ref().unwrap().open, None);
    assert!(says(&mut view, "EvolOS says what happened."));
    draft(&mut view, DraftStep::Open(Part::Words));
    write(&mut view, "Heating!");
    draft(&mut view, DraftStep::Save);
    let (_, _, plan) = sent(&mut view);
    assert_eq!(plan.target, Target::You("Heating!".into()));
    learn(&mut view, 9, &plan);
    let sentence = view.about_net(4000);
    assert!(
        sentence.contains("opens, EvolOS tells you. EvolOS says \"Heating!\"."),
        "{sentence}"
    );
}

#[test]
fn what_happened_is_told_until_the_person_has_seen_it() {
    let mut view = home();
    view.set_clock(Some(NOON));
    let plan = tells(opens(), "");
    learn(&mut view, 9, &plan);
    assert_eq!(view.alert(), None);
    learn_with(&mut view, 9, &plan, PlanState::Ready, ran(NOW));
    let (title, text) = alert(&view);
    assert!(title.ends_with(" opened"), "{title}");
    assert_eq!(text, "Just now.");
    assert!(view.may_alert(), "the text gets older");
    // Nobody was there for a while, and it happened once more.
    let later = NOW + Duration::from_secs(600);
    learn_with(&mut view, 9, &plan, PlanState::Ready, ran(later));
    view.tick(later + Duration::from_secs(7200));
    view.set_clock(Some(NOON + 7_800_000));
    assert_eq!(alert(&view).1, "Today at 12:40.");
    view.see_alert();
    assert_eq!((view.alert(), view.take_effects()), (None, vec![]));
    // It is selected in the net then.
    view.show_alerts();
    assert_eq!(view.selected_plan(), Some(9));
    // Another state is no news, another run is.
    learn_with(&mut view, 9, &plan, PlanState::StartAway, ran(later));
    assert_eq!(view.alert(), None);
    let now = later + Duration::from_secs(7200);
    learn_with(&mut view, 9, &plan, PlanState::Ready, ran(now));
    assert!(view.alert().is_some_and(|alert| alert.can_show));

    let own = tells(opens(), "Heating!");
    learn_with(&mut view, 9, &own, PlanState::Ready, ran(now));
    let (title, text) = alert(&view);
    assert_eq!(title, "Heating!");
    assert!(text.ends_with(" opened. Just now."), "{text}");
}

#[test]
fn a_reminder_goes_once_the_person_has_seen_it() {
    let mut view = home();
    view.set_clock(Some(NOON));
    // Nobody has told it anything else, so it is over at 12:30.
    let plan = tells(once(750), "Look at the oven");
    learn_with(&mut view, 9, &plan, PlanState::Ready, ran(NOW));
    let expected = ("Look at the oven".into(), "Just now.".into());
    assert_eq!(alert(&view), expected);
    assert!(!view.alert().unwrap().can_show, "it is over");
    view.see_alert();
    assert_eq!(view.alert(), None);
    let removed = view.take_effects();
    assert!(
        matches!(
            removed[..],
            [AutomationRequest::RemovePlan { number: 9, .. }]
        ),
        "{removed:?}"
    );
    // EvolOS was off at that time, and the person still hears of it.
    view.event(AutomationEvent::PlanGone(9));
    let plan = tells(once(420), "Look at the oven");
    learn_with(&mut view, 9, &plan, PlanState::Missed, None);
    let expected = "This was for today at 07:00.".into();
    assert_eq!(alert(&view), ("Look at the oven".into(), expected));
    view.see_alert();
    assert_eq!(view.take_effects().len(), 1);
}

#[test]
fn a_trial_says_that_it_is_one() {
    let mut view = home();
    view.set_clock(Some(NOON));
    let window = tells(opens(), "");
    let evening = tells(once(1320), "Look at the oven");
    for (number, plan) in [(9, window), (10, evening)] {
        learn(&mut view, number, &plan);
        view.select_plan(number);
        act(&mut view, Step::Try);
        assert_eq!(view.take_effects(), [AutomationRequest::TryPlan(number)]);
        learn_with(&mut view, number, &plan, PlanState::Ready, ran(NOW));
        let (title, text) = alert(&view);
        assert!(text.starts_with("You tried it."), "{text}");
        assert!(!title.is_empty());
        view.see_alert();
        assert_eq!((view.alert(), view.take_effects()), (None, vec![]));
    }
}

#[test]
fn something_wrong_comes_before_what_a_person_wanted_to_hear() {
    let mut view = home();
    learn_with(
        &mut view,
        9,
        &tells(opens(), ""),
        PlanState::Ready,
        ran(NOW),
    );
    let warm = freezer(7, Watched::Alert { since: NOW });
    view.event(AutomationEvent::Sensor(warm));
    assert_eq!(view.alert().unwrap().tone, Tone::Danger);
    view.see_alert();
    assert!(view.alert().unwrap().title.ends_with(" opened"));
}

#[test]
fn a_sentence_becomes_a_reminder() {
    let mut view = home();
    view.set_clock(Some(NOON));
    for (text, says_it) in [
        (
            "Remind me tomorrow at 7:00 to take the bins out",
            "Only tomorrow at 07:00, EvolOS tells you \"Take the bins out\".",
        ),
        (
            "Erinnere mich in 10 Minuten",
            "Only today at 12:40, EvolOS tells you \"This is your reminder\".",
        ),
    ] {
        let wish = wanted_plan(text).unwrap();
        assert_eq!(view.propose(&wish, Meant::New), Ok(()), "{text}");
        draft(&mut view, DraftStep::Save);
        let (id, _, plan) = sent(&mut view);
        learn(&mut view, 40 + id, &plan);
        view.event(AutomationEvent::Chosen { id });
        assert!(says(&mut view, says_it), "{text}");
        assert!(says(&mut view, "it tells you later"));
    }
}
