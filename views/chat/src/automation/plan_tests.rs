//! Whatever a person or a model says, nothing but a proposal comes of it. Only the button
//! in the view saves one.

use super::*;
use super::{
    group_tests::with,
    tests::{HALL, texts, thing},
};
use crate::{
    app::{Author, View, tests::*},
    line::{LITTLE, MUCH},
};
use evolos_automation_view::{
    Action as ThingChange, Meant,
    net::{DraftStep, Kind, Step},
};
use evolos_protocol::{
    AutomationRequest, DevicesState, End, KnownPlan, ModelEvent, ModelRequest, Net, NetDevice,
    Plan, PlanDoes, PlanStart, PlanState, SettingsEvent, Target, ThingId, WindowEvent, in_parts,
    keys, owner,
};
use evolos_setup::Marked;
use std::{format, vec};

const HERE: &str = "Here it is. Look at it and select Save.";
const SELECT: &str = "Select the automation that you mean, then say it again.";
const LAMP: u32 = 41;
const MAKE: &str =
    r#"{"name": "make_automation", "arguments": {"when": "22:00", "what": "lamp", "does": "off"}}"#;
const CHANGE: &str = r#"{"name": "change_automation", "arguments": {"when": "22:10", "what": "lamp", "does": "off"}}"#;
const REMOVE: &str = r#"{"name": "remove_automation", "arguments": {}}"#;

fn lamp() -> ThingId {
    ThingId {
        owner: owner(&HALL),
        name: "lamp".into(),
    }
}

/// The view with the net "All". The lamp and the string are harmless.
fn at_net() -> App {
    let mut app = with(&["lamp", "string"]);
    for (data, last) in in_parts(&(1_u32, Net::default())) {
        app.automation(AutomationEvent::Net { data, last });
    }
    app.automation(AutomationEvent::NetDevice(NetDevice {
        owner: lamp().owner,
        name: "Box in the hall".into(),
        tags: vec![],
    }));
    app.change_thing(ThingChange::Net(Step::ToNet));
    app.view();
    app.take_effects();
    app
}

/// The lamp goes on at 7:00.
fn plan(app: &mut App) {
    app.automation(AutomationEvent::Plan(KnownPlan {
        number: LAMP,
        plan: Plan {
            net: 1,
            start: PlanStart::At {
                minute: 420,
                days: evolos_protocol::EVERY_DAY,
            },
            between: None,
            target: Target::Output(lamp()),
            does: PlanDoes::TurnsOn,
            runs: true,
        },
        state: PlanState::Ready,
        last: None,
    }));
    app.view();
    app.take_effects();
}

fn far(app: &mut App) {
    app.model(ModelEvent::By(Some(flash())));
}

/// What the model learns with this question.
fn learns(app: &mut App, question: &str) -> String {
    app.focus = app.field();
    enter(app, question);
    let effects = app.take_effects().into_iter();
    let told = effects.filter_map(|effect| match effect {
        Effect::Model(ModelRequest::Facts { text, .. }) => Some(text),
        _ => None,
    });
    told.collect()
}

fn answers(app: &mut App, answer: &str) {
    app.model(text(0, answer));
    app.model(done(0, End::Finished, 90));
    app.view();
}

fn last(app: &App) -> &str {
    &app.messages.last().unwrap().text
}

/// Everything but questions for the model.
fn does(app: &mut App) -> Vec<Effect> {
    let mut effects = app.take_effects();
    effects.retain(|effect| !matches!(effect, Effect::Model(_)));
    effects
}

#[test]
fn a_plain_sentence_becomes_a_proposal() {
    for view in [View::Chat, View::Setup, View::Tasks, View::Automation] {
        for sentence in ["At 10 pm turn the lamp off", "Schalte lamp um 22 Uhr aus"] {
            let mut app = at_net();
            app.setup.is_finished = true;
            app.show(view);
            app.view();
            app.focus = app.field();
            enter(&mut app, sentence);
            assert_eq!(app.view, View::Automation, "{sentence}");
            assert_eq!(app.status(), (HERE.into(), false), "{sentence}");
            assert!(app.editor.is_blank() && app.question.is_none());
            assert_eq!(app.take_effects(), [], "nothing is saved or switched");
            assert!(app.messages.is_empty(), "no model was needed");
        }
    }
}

#[test]
fn a_saved_proposal_asks_for_nothing_any_more() {
    let propose = || {
        let mut app = at_net();
        app.view();
        app.focus = app.field();
        enter(&mut app, "At 10 pm turn the lamp off");
        assert_eq!(app.status(), (HERE.into(), false));
        app
    };
    let mut app = propose();
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Save)));
    let effects = app.take_effects();
    let [Effect::Automation(AutomationRequest::SavePlan { id, plan, .. })] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(app.status(), (HERE.into(), false), "it is not saved yet");
    app.automation(AutomationEvent::Plan(KnownPlan {
        number: 9,
        plan: plan.clone(),
        state: PlanState::Ready,
        last: None,
    }));
    app.automation(AutomationEvent::Chosen { id: *id });
    assert_ne!(app.status().0, HERE);

    let mut app = propose();
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Cancel)));
    assert_ne!(app.status().0, HERE);
}

#[test]
fn what_happens_when_a_door_opens_needs_no_model() {
    let mut app = at_net();
    let door = evolos_protocol::Thing {
        kind: evolos_protocol::ThingKind::Contact,
        may_switch: false,
        ..thing("front door")
    };
    app.automation(AutomationEvent::Thing(door));
    app.show(View::Chat);
    app.view();
    app.focus = app.field();
    enter(
        &mut app,
        "When the front door opens, turn the lamp on for 5 minutes",
    );
    assert_eq!(app.view, View::Automation);
    assert_eq!(app.status(), (HERE.into(), false));
    assert_eq!(app.take_effects(), [], "nothing is saved or switched");
    assert!(app.messages.is_empty(), "no model was needed");
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    let effects = app.take_effects();
    let saved = effects.iter().find_map(|effect| match effect {
        Effect::Automation(AutomationRequest::SavePlan { plan, .. }) => Some(plan),
        _ => None,
    });
    let plan = saved.expect("the person saved it");
    assert_eq!(plan.does, PlanDoes::OnFor(300));
    let PlanStart::Contact { thing, on } = &plan.start else {
        panic!("{plan:?}");
    };
    assert_eq!((thing.name.as_str(), *on), ("front door", false));
}

#[test]
fn a_model_proposes_from_every_view() {
    for (view, is_far) in [
        (View::Chat, false),
        (View::Chat, true),
        (View::Tasks, true),
        (View::Automation, false),
        (View::Automation, true),
    ] {
        let mut app = at_net();
        if is_far {
            far(&mut app);
        }
        app.show(view);
        app.view();
        let learned = learns(&mut app, "Turn the lamp off when it is 10 pm");
        assert!(learned.contains("make_automation"), "{learned}");
        assert!(learned.contains("lamp"), "{learned}");
        assert!(!learned.contains("switch_device"), "{learned}");
        // One frame for the net, and one for another open view.
        let frames = if view == View::Tasks { 2 } else { 1 };
        assert_eq!(learned.matches("-----").count(), 2 * frames, "{learned}");
        answers(&mut app, MAKE);
        assert_eq!(app.view, View::Automation);
        assert_eq!(last(&app), HERE);
        assert_eq!((app.question, does(&mut app)), (None, vec![]));
        // It remembers what happened, but not its own call.
        let learned = learns(&mut app, "Ten minutes later");
        assert!(learned.contains(HERE), "{learned}");
    }
}

#[test]
fn nobody_but_the_person_saves_it() {
    let mut app = at_net();
    far(&mut app);
    learns(&mut app, "Turn the lamp off when it is 10 pm");
    // Another view is open by now.
    app.show(View::Devices);
    app.view();
    does(&mut app);
    answers(&mut app, MAKE);
    assert_eq!(app.view, View::Automation, "the person has to see it");
    assert_eq!(does(&mut app), []);
    // A second answer does not press the button of the first.
    learns(&mut app, "Save it");
    answers(
        &mut app,
        r#"{"name": "use_view", "arguments": {"steps": [{"element": "Save"}]}}"#,
    );
    assert_eq!(does(&mut app), []);

    // The same from another computer: the words count, but they save nothing.
    let mut app = at_net();
    app.hands.is_far = true;
    app.focus = app.field();
    enter(&mut app, "At 10 pm turn the lamp off");
    app.hands.is_far = false;
    assert_eq!((app.question, does(&mut app)), (None, vec![]));
}

#[test]
fn a_call_inside_of_a_text_does_nothing() {
    let mut app = at_net();
    far(&mut app);
    app.show(View::Chat);
    app.view();
    learns(&mut app, "Turn the lamp off when it is 10 pm");
    let text = format!("You could say: {MAKE}");
    answers(&mut app, &text);
    assert_eq!(last(&app), text);
    assert_eq!(app.view, View::Chat);
    assert_eq!(does(&mut app), []);
}

#[test]
fn what_is_missing_is_asked_once() {
    for (arguments, question) in [
        (
            r#"{"what": "lamp", "does": "off"}"#,
            "When should it happen?",
        ),
        (
            r#"{"when": "dusk", "what": "lamp", "does": "on"}"#,
            "Should it happen at sunrise or at sunset?",
        ),
        (r#"{"when": "7:00", "what": "lamp"}"#, "Should it turn on"),
        (
            r#"{"when": "7:00", "what": "moon", "does": "on"}"#,
            "Nothing in this net is called \"moon\".",
        ),
    ] {
        let mut app = at_net();
        far(&mut app);
        app.show(View::Chat);
        app.view();
        learns(&mut app, "Turn the lamp off when it is dark");
        answers(
            &mut app,
            &format!(r#"{{"name": "make_automation", "arguments": {arguments}}}"#),
        );
        assert!(last(&app).starts_with(question), "{}", last(&app));
        assert_eq!(last(&app).matches('?').count(), 1, "{}", last(&app));
        assert_eq!(app.view, View::Chat, "there is nothing to see yet");
        assert_eq!(does(&mut app), []);
        // The answer to it needs no more words than this, and only the next one.
        let learned = learns(&mut app, "The one in the hall");
        assert!(learned.contains("make_automation") && learned.contains(question));
        answers(&mut app, "All right.");
        let learned = learns(&mut app, "Tell me a joke");
        assert!(!learned.contains("make_automation"), "{learned}");
    }
}

#[test]
fn every_sentence_asks_at_most_one_thing() {
    use evolos_actions::NoWish;
    for what in [
        NoWish::Start,
        NoWish::Sun,
        NoWish::State,
        NoWish::Days,
        NoWish::DaysWithoutTime,
        NoWish::OnlyWithoutTime,
        NoWish::Between,
        NoWish::Target,
        NoWish::Does,
        NoWish::Long,
        NoWish::OnlyOnForAWhile,
        NoWish::WhileATime,
    ] {
        assert_eq!(plan::missing(what).matches('?').count(), 1, "{what:?}");
    }
    use evolos_automation_view::NoPlan;
    let nasty = || String::from("a\nb");
    for (problem, asked) in [
        (NoPlan::Unknown(nasty()), 1),
        (NoPlan::Several(nasty()), 1),
        (NoPlan::Unfit(nasty()), 0),
        (NoPlan::NoPlace, 0),
        (NoPlan::Unsaved, 0),
        (NoPlan::Saving, 0),
        (NoPlan::Gone, 0),
        (NoPlan::Full, 0),
        (NoPlan::NotNow, 0),
        (NoPlan::Elsewhere(None), 0),
        (NoPlan::Elsewhere(Some(nasty())), 0),
    ] {
        let (text, asks) = plan::why_not(&problem);
        assert_eq!((text.matches('?').count(), asks), (asked, asked == 1));
        assert!(!text.contains('\n'), "{text}");
    }
}

#[test]
fn an_automation_has_to_be_selected_first() {
    for answer in [CHANGE, REMOVE] {
        for view in [View::Automation, View::Chat] {
            let mut app = at_net();
            plan(&mut app);
            far(&mut app);
            app.show(view);
            app.view();
            learns(&mut app, "Turn it off by itself ten minutes later");
            answers(&mut app, answer);
            assert_eq!(last(&app), SELECT);
            assert_eq!(app.view, View::Automation, "that is where to select it");
            assert_eq!((app.question, does(&mut app)), (None, vec![]));
        }
    }
}

#[test]
fn a_plan_that_is_gone_cannot_be_removed() {
    let mut app = at_net();
    far(&mut app);
    learns(&mut app, "Remove it");
    app.asked_by_automation.talk.select(77);
    answers(&mut app, REMOVE);
    assert_eq!(last(&app), "This automation does not exist any more.");
    assert_eq!(does(&mut app), []);
}

#[test]
fn a_question_at_the_net_is_answered_from_it() {
    for is_far in [false, true] {
        let mut app = at_net();
        plan(&mut app);
        if is_far {
            far(&mut app);
        }
        let learned = learns(&mut app, "Why is this on?");
        let begin = "The view with my automations is open.";
        assert!(learned.contains(begin), "{learned}");
        assert!(
            learned.contains("lamp") && learned.contains("7:00"),
            "{learned}"
        );
        // A small model reads slowly.
        assert_eq!(learned.contains("make_automation"), is_far);
        let most = if is_far { MUCH } else { LITTLE } + if is_far { 2700 } else { 400 };
        assert!(learned.len() < most, "{} bytes", learned.len());
    }
}

/// The page behind the net shows the things, but not what is selected in the net.
#[test]
fn a_question_at_the_things_is_answered_from_them() {
    let mut app = at_net();
    plan(&mut app);
    far(&mut app);
    app.change_thing(ThingChange::Net(Step::Things));
    app.view();
    let learned = learns(&mut app, "What is this?");
    assert!(learned.contains("The view with my automations is open."));
    assert!(!learned.contains("The open net is"), "{learned}");
    assert!(!learned.contains("make_automation"), "{learned}");
    answers(&mut app, "All right.");
    // An automation needs the names from the net.
    let learned = learns(&mut app, "Turn the lamp off when it is 10 pm");
    assert!(learned.contains("The open net is"), "{learned}");
    assert!(learned.contains("make_automation"), "{learned}");
    answers(&mut app, MAKE);
    assert_eq!(last(&app), HERE);
    assert!(app.automation.shows_net(), "the proposal is there");
    assert_eq!(does(&mut app), []);
}

#[test]
fn other_questions_do_not_bring_the_net() {
    let mut app = at_net();
    plan(&mut app);
    far(&mut app);
    app.show(View::Chat);
    app.view();
    for question in [
        "Tell me a joke",
        "What is automation?",
        "How far is the moon?",
    ] {
        let learned = learns(&mut app, question);
        assert!(!learned.contains("make_automation"), "{learned}");
        answers(&mut app, "Yes.");
    }
    // Without anything in the net, there is nothing to propose.
    let mut app = started();
    far(&mut app);
    let learned = learns(&mut app, "Turn the lamp on when the door opens");
    assert!(!learned.contains("make_automation"), "{learned}");
}

#[test]
fn a_time_of_day_never_switches_at_once() {
    let mut app = at_net();
    far(&mut app);
    app.show(View::Chat);
    app.view();
    learns(&mut app, "Turn the lamp on when it is 10 pm");
    answers(
        &mut app,
        r#"{"name": "switch_device", "arguments": {"function": "lamp", "state": "on"}}"#,
    );
    assert!(matches!(app.question, Some(Question::Call(_))), "it asks");
    assert_eq!(does(&mut app), []);
}

#[test]
fn a_wish_for_an_automation_builds_no_view() {
    for wish in [
        "I need something that turns the lamp on at 10 pm",
        "Make an automation for the lamp",
    ] {
        let mut app = at_net();
        app.show(View::Chat);
        app.view();
        enter(&mut app, wish);
        let effects = app.take_effects();
        let is_view = |it: &Effect| matches!(it, Effect::Model(ModelRequest::View { .. }));
        assert!(!effects.iter().any(is_view), "{wish}");
        assert!(app.messages.iter().any(|one| one.author == Author::User));
    }
}

#[test]
fn a_cell_that_cannot_save_says_so() {
    let mut app = at_net();
    app.automation(AutomationEvent::Devices(DevicesState::Passive));
    app.automation(AutomationEvent::Unreadable(true));
    app.focus = app.field();
    let sentence = "At 10 pm turn the lamp off";
    enter(&mut app, sentence);
    assert!(app.status().1, "{:?}", app.status());
    assert_eq!(app.editor.text(), sentence, "it can be said again");
    assert_eq!(does(&mut app), []);
}

#[test]
fn who_just_writes_in_the_net_writes_in_the_line() {
    let mut app = at_net();
    press(&mut app, keys::TAB);
    press(&mut app, keys::TAB);
    assert!(!app.is_around_view(), "something in the net has the focus");
    write(&mut app, "lamp off");
    assert_eq!(app.editor.letters().iter().collect::<String>(), "lamp off");

    // The clock of a new automation keeps its digits.
    let mut app = at_net();
    app.change_thing(ThingChange::Net(Step::New));
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Begins(
        Kind::Times,
    ))));
    app.view();
    press(&mut app, keys::TAB);
    for _ in 0..40 {
        if !app.automation.leaves_letters() {
            break;
        }
        press(&mut app, keys::TAB);
    }
    assert!(!app.automation.leaves_letters(), "it has a clock");
    write(&mut app, "1");
    assert!(app.editor.letters().is_empty());
}

#[test]
fn the_empty_line_says_what_can_be_done() {
    let mut app = at_net();
    let is_there = |app: &mut App, text: &str| texts(app).iter().any(|one| one == text);
    assert!(is_there(&mut app, "Say what should happen, or ask why"));
    app.window(WindowEvent::Surface {
        width: 320,
        height: 480,
    });
    assert!(is_there(&mut app, "Ask about this view"));
}

#[test]
fn automation_hears_of_the_zone_that_the_person_chose() {
    let zones = |app: &mut App| -> Vec<String> {
        let effects = app.take_effects().into_iter();
        let zones = effects.filter_map(|effect| match effect {
            Effect::Automation(AutomationRequest::Zone(zone)) => Some(zone),
            _ => None,
        });
        zones.collect()
    };
    let choose = |app: &mut App, city| {
        app.act(Action::Run(evolos_actions::Call::SetTimeZone(
            evolos_zones::named(city),
        )));
    };
    let mut app = started();
    app.automation_connected();
    assert_eq!(zones(&mut app), [""; 0], "nobody knows it yet");
    app.settings(SettingsEvent::AllSent);
    assert_eq!(zones(&mut app), ["UTC"]);
    assert_eq!(zones(&mut app), [""; 0]);
    choose(&mut app, "Berlin");
    assert_eq!(zones(&mut app), ["Europe/Berlin"]);
    app.automation_lost();
    choose(&mut app, "Tokyo");
    assert_eq!(zones(&mut app), [""; 0], "nobody is there to hear it");
    app.automation_connected();
    assert_eq!(zones(&mut app), ["Asia/Tokyo"]);
}

#[test]
fn an_old_call_does_not_happen_again() {
    let mut app = App::new();
    app.model_connected();
    for (user, text) in [(true, "Turn the lamp off at 10 pm"), (false, MAKE)] {
        app.model(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: false,
        });
    }
    app.model(ready(0));
    assert_eq!(last(&app), "A proposal for an automation.");
    assert_eq!((app.view, app.question), (View::Chat, None));
    assert_eq!(app.take_effects(), []);
}

/// Nobody has opened the view since these came.
#[test]
fn a_model_hears_of_automations_that_nobody_has_seen_yet() {
    let mut app = at_net();
    far(&mut app);
    app.show(View::Chat);
    app.view();
    plan(&mut app);
    let learned = learns(&mut app, "Turn the lamp off by itself in the evening");
    assert!(learned.contains("07:00"), "{learned}");
    app.automation(AutomationEvent::PlanGone(LAMP));
    answers(&mut app, "All right.");
    let learned = learns(&mut app, "Turn the lamp off by itself in the evening");
    assert!(!learned.contains("07:00"), "{learned}");
}

const NOT_SAVED: &str = "The automation that is open is not saved yet. Save or cancel it first, \
    then say it again.";

/// The number and the minute of each automation that is saved.
fn saved(app: &mut App) -> Vec<(Option<u32>, u16)> {
    let effects = does(app).into_iter();
    let plans = effects.filter_map(|effect| match effect {
        Effect::Automation(AutomationRequest::SavePlan { number, plan, .. }) => match plan.start {
            PlanStart::At { minute, .. } => Some((number, minute)),
            other => panic!("{other:?}"),
        },
        _ => None,
    });
    plans.collect()
}

fn save(app: &mut App) -> Vec<(Option<u32>, u16)> {
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Save)));
    saved(app)
}

/// The keyboard was in the net before, and Escape led to the chat.
fn at_chat_after_the_net() -> App {
    let mut app = at_net();
    app.show(View::Chat);
    app.act(Action::OpenAutomation);
    app.view();
    press(&mut app, keys::TAB);
    assert!(app.automation.focus().is_some());
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat);
    app
}

fn letters(app: &App) -> String {
    app.editor.letters().iter().collect()
}

#[test]
fn keys_for_the_next_message_do_not_save_a_proposal() {
    for usage in [keys::SPACE, keys::ENTER] {
        let mut app = at_chat_after_the_net();
        far(&mut app);
        enter(&mut app, "Turn the lamp off when it is 10 pm");
        does(&mut app);
        write(&mut app, "and the");
        answers(&mut app, MAKE);
        assert_eq!(app.view, View::Automation);
        assert_eq!(letters(&app), "and the");
        press(&mut app, usage);
        if usage == keys::SPACE {
            assert_eq!(letters(&app), "and the ", "it goes on in the line");
            press(&mut app, keys::ENTER);
        }
        assert_eq!(does(&mut app), []);
        assert!(app.automation.shows_net());
        // It is still there, and only this saves it.
        assert_eq!(save(&mut app), [(None, 1320)]);
    }
}

#[test]
fn a_second_enter_does_not_save_a_proposal() {
    for view in [View::Chat, View::Automation] {
        let mut app = at_chat_after_the_net();
        app.show(view);
        app.view();
        app.focus = app.field();
        enter(&mut app, "At 10 pm turn the lamp off");
        assert_eq!((app.view, app.focus), (View::Automation, None));
        for usage in [keys::ENTER, keys::SPACE, keys::ENTER] {
            press(&mut app, usage);
            assert_eq!(does(&mut app), []);
        }
        // Whoever goes to the button does save it.
        press(&mut app, keys::TAB);
        press(&mut app, keys::ENTER);
        assert_eq!(saved(&mut app), [(None, 1320)]);
    }
}

#[test]
fn a_key_for_something_in_the_net_does_not_save_a_proposal() {
    for answer in [MAKE, REMOVE] {
        let mut app = at_net();
        plan(&mut app);
        far(&mut app);
        select(&mut app);
        app.focus = app.field();
        enter(&mut app, "Turn the lamp off when it is 10 pm");
        does(&mut app);
        let is_node = |app: &App| {
            let focus = app.automation.focus();
            app.focus.is_none() && matches!(focus, Some(ThingChange::Net(Step::Node(_))))
        };
        for _ in 0..50 {
            if is_node(&app) {
                break;
            }
            press(&mut app, keys::TAB);
        }
        assert!(is_node(&app), "Tab never comes to a node");
        answers(&mut app, answer);
        assert_eq!((app.focus, app.automation.focus()), (None, None));
        press(&mut app, keys::ENTER);
        press(&mut app, keys::SPACE);
        assert_eq!(does(&mut app), []);
        // The next letters go to the line.
        write(&mut app, "no");
        assert_eq!(letters(&app), "no");
        assert_eq!(does(&mut app), []);
    }
}

/// The saved one, as a person selects it.
fn select(app: &mut App) {
    assert!(app.automation.propose_to_remove(LAMP));
    app.change_thing(ThingChange::Net(Step::AskToRemove(false)));
    app.view();
    assert_eq!(app.automation.meant(), Some(Meant::Plan(LAMP)));
}

/// No model has to be there, and nobody has opened the view before.
#[test]
fn a_single_time_is_read_without_a_model() {
    let mut app = at_net();
    app.show(View::Chat);
    enter(&mut app, "Turn the lamp off in 10 minutes");
    let hint = |app: &App| app.hint.clone().unwrap().0;
    assert!(hint(&app).contains("what time it is"), "{}", hint(&app));
    app.editor.clear();
    let started = 1_800_000_000_000;
    let source = evolos_protocol::TimeSource::Network;
    let time = evolos_protocol::TimeEvent::Time { started, source };
    app.setup.clock.event(time);
    enter(&mut app, "Turn the lamp off in 10 minutes");
    assert_eq!(app.view, View::Automation);
    assert_eq!(hint(&app), "Here it is. Look at it and select Save.");
    app.view();
    assert!(
        texts(&mut app).join(" ").contains("Only today at"),
        "{:?}",
        texts(&mut app)
    );
}

/// From the sentence to "Got it", with another view open.
#[test]
fn a_reminder_is_told_above_every_view_and_goes_then() {
    let mut app = at_net();
    let started = 1_800_000_000_000;
    let source = evolos_protocol::TimeSource::Network;
    let time = evolos_protocol::TimeEvent::Time { started, source };
    app.setup.clock.event(time);
    app.show(View::Chat);
    enter(&mut app, "Remind me in 1 minute to look at the oven");
    assert_eq!(app.hint.clone().unwrap().0, HERE);
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Save)));
    let effects = does(&mut app);
    let [Effect::Automation(AutomationRequest::SavePlan { id, plan, .. })] = &effects[..] else {
        panic!("{effects:?}");
    };
    let known = |last| {
        AutomationEvent::Plan(KnownPlan {
            number: 9,
            plan: plan.clone(),
            state: PlanState::Ready,
            last,
        })
    };
    app.automation(known(None));
    app.automation(AutomationEvent::Chosen { id: *id });
    app.act(Action::OpenChat);
    app.view();
    assert_eq!(app.alert_to_show(), None);
    app.tick(app.now + core::time::Duration::from_secs(120));
    app.automation(known(Some(evolos_protocol::LastRun {
        at: app.now,
        result: Some(Ok(())),
    })));
    app.view();
    let has = |app: &App, action| app.hits.iter().any(|(_, one)| *one == action);
    assert!(texts(&mut app).contains(&"Look at the oven".into()));
    let alert = app.alert_to_show();
    assert!(has(&app, Action::SeeAlert), "{alert:?}");
    assert!(!has(&app, Action::ShowAlert), "{alert:?}");
    app.take_effects();
    app.act(Action::SeeAlert);
    let gone = does(&mut app);
    assert!(
        matches!(
            gone[..],
            [Effect::Automation(AutomationRequest::RemovePlan {
                number: 9,
                ..
            })]
        ),
        "{gone:?}"
    );
    app.view();
    assert!(!has(&app, Action::SeeAlert));
}

#[test]
fn sunset_is_read_without_a_model_once_the_place_is_known() {
    let mut app = at_net();
    app.settings(evolos_protocol::SettingsEvent::AllSent);
    app.show(View::Chat);
    let sentence = "Turn the lamp on 30 minutes before sunset";
    enter(&mut app, sentence);
    let hint = |app: &App| app.hint.clone().unwrap().0;
    assert!(hint(&app).contains("where you are"), "{}", hint(&app));
    app.editor.clear();
    let berlin = evolos_zones::named("Berlin");
    app.act(Action::Run(evolos_actions::Call::SetTimeZone(berlin)));
    enter(&mut app, sentence);
    assert_eq!(app.view, View::Automation);
    assert_eq!(hint(&app), "Here it is. Look at it and select Save.");
    app.view();
    app.take_effects();
    app.change_thing(ThingChange::Net(Step::Draft(DraftStep::Save)));
    let effects = app.take_effects();
    let start = effects.iter().find_map(|effect| match effect {
        Effect::Automation(AutomationRequest::SavePlan { plan, .. }) => Some(&plan.start),
        _ => None,
    });
    let expected = PlanStart::Sun {
        sets: true,
        after: -30,
        days: evolos_protocol::EVERY_DAY,
    };
    assert_eq!(start, Some(&expected));
}

/// A model can make a daily one out of it, and that must not look like what was wished.
#[test]
fn a_wish_for_one_time_does_not_get_a_daily_one_without_a_word() {
    let mut app = at_net();
    far(&mut app);
    learns(&mut app, "Could you turn the lamp off tomorrow at 10 pm");
    answers(&mut app, MAKE);
    assert!(last(&app).contains("not only once"), "{}", last(&app));
    assert_eq!(app.take_effects(), []);
}

#[test]
fn a_proposal_can_be_changed_before_it_is_saved() {
    let mut app = at_net();
    far(&mut app);
    learns(&mut app, "Turn the lamp off when it is 10 pm");
    answers(&mut app, MAKE);
    learns(&mut app, "Ten minutes later");
    answers(&mut app, CHANGE);
    assert_eq!(last(&app), HERE);
    assert_eq!(save(&mut app), [(None, 1330)]);

    let mut app = at_net();
    far(&mut app);
    learns(&mut app, "Turn the lamp off when it is 10 pm");
    answers(&mut app, MAKE);
    learns(&mut app, "Remove it");
    answers(&mut app, REMOVE);
    assert!(last(&app).contains("not saved yet"), "{}", last(&app));
    assert_eq!(does(&mut app), []);
    assert_eq!(save(&mut app), [(None, 1320)], "it is still there");
}

#[test]
fn a_change_that_is_not_saved_is_changed_and_never_lost() {
    let later = CHANGE.replace("22:10", "22:20");
    for (answer, said, minute) in [(later.as_str(), HERE, 1340), (MAKE, NOT_SAVED, 1330)] {
        let mut app = at_net();
        plan(&mut app);
        far(&mut app);
        select(&mut app);
        learns(&mut app, "Turn it off instead at 10:10 pm");
        answers(&mut app, CHANGE);
        assert_eq!(last(&app), HERE);
        learns(&mut app, "Ten minutes later");
        answers(&mut app, answer);
        assert_eq!(last(&app), said);
        assert_eq!(app.view, View::Automation);
        assert_eq!(save(&mut app), [(Some(LAMP), minute)], "{said}");
    }

    // The same without a model. The sentence stays, so that it can be said again.
    let mut app = at_net();
    plan(&mut app);
    far(&mut app);
    select(&mut app);
    learns(&mut app, "Turn it off instead at 10:10 pm");
    answers(&mut app, CHANGE);
    app.show(View::Chat);
    app.view();
    let sentence = "At 11 pm turn the string off";
    enter(&mut app, sentence);
    assert_eq!(app.status(), (NOT_SAVED.into(), true));
    assert_eq!(
        (app.view, letters(&app).as_str()),
        (View::Automation, sentence)
    );
    assert_eq!(save(&mut app), [(Some(LAMP), 1330)]);
}

const SWITCH: &str =
    r#"{"name": "switch_device", "arguments": {"function": "lamp", "state": "off"}}"#;

#[test]
fn nothing_for_later_is_switched_at_once() {
    for text in [
        "Turn the lamp off at half past seven",
        "Turn the lamp off at 7",
        "Turn the lamp on at dusk",
        "Schalte die lamp um halb acht aus",
        "lamp off in 10 minutes",
        "lamp off at 10 pm",
        "Schalte die lamp morgen aus",
        "Turn the lamp on tomorrow morning",
    ] {
        let mut app = at_net();
        far(&mut app);
        app.show(View::Chat);
        app.view();
        let learned = learns(&mut app, text);
        assert!(learned.contains("make_automation"), "{text}: {learned}");
        answers(&mut app, SWITCH);
        assert!(matches!(app.question, Some(Question::Call(_))), "{text}");
        assert_eq!(does(&mut app), [], "{text}");
    }
    // Which lamp is only the answer to a question.
    let mut app = at_net();
    far(&mut app);
    app.show(View::Chat);
    app.view();
    learns(&mut app, "Turn it off at half past seven");
    answers(&mut app, "Which one do you mean?");
    learns(&mut app, "The lamp");
    answers(&mut app, SWITCH);
    assert!(matches!(app.question, Some(Question::Call(_))), "it asks");
    assert_eq!(does(&mut app), []);
}

#[test]
fn what_is_for_now_needs_no_card() {
    for text in [
        "Could you turn off the lamp in the living room",
        "Schalte lamp im Bad um",
        "I do not need the lamp any more",
    ] {
        let mut app = at_net();
        far(&mut app);
        app.show(View::Chat);
        app.view();
        // What was said before is over with a new order.
        learns(&mut app, "Turn the pump on at half past seven");
        answers(&mut app, "All right.");
        learns(&mut app, "Could you turn the string off");
        answers(&mut app, "All right.");
        let learned = learns(&mut app, text);
        assert!(!learned.contains("make_automation"), "{learned}");
        answers(&mut app, SWITCH);
        assert_eq!(app.question, None, "{text}");
        assert!(!does(&mut app).is_empty(), "{text}");
    }
}

#[test]
fn a_room_from_an_earlier_visit_does_not_decide() {
    for is_there in [true, false] {
        let mut app = at_net();
        let mut lamp = thing("lamp");
        (lamp.id.owner, lamp.harm) = ([9; 16], evolos_protocol::Harm::Harmless);
        lamp.room = Some("Cellar".into());
        app.automation(AutomationEvent::Thing(lamp));
        app.automation(AutomationEvent::NetDevice(NetDevice {
            owner: [9; 16],
            name: "Box in the cellar".into(),
            tags: vec![],
        }));
        app.view();
        let is_chosen = |app: &App| app.automation.selected_name().as_deref() == Some("Cellar");
        for _ in 0..50 {
            press(&mut app, keys::TAB);
            let focus = app.automation.focus();
            if let Some(node @ ThingChange::Net(Step::Node(_))) = focus {
                app.change_thing(node);
                app.view();
            }
            if is_chosen(&app) {
                break;
            }
        }
        assert!(is_chosen(&app), "nothing leads to the room");
        if !is_there {
            app.act(Action::OpenChat);
            app.view();
        }
        app.focus = app.field();
        enter(&mut app, "At 10 pm turn the lamp off");
        if is_there {
            assert_eq!(app.status(), (HERE.into(), false));
        } else {
            let (said, is_problem) = app.status();
            assert!(
                said.ends_with("Which one do you mean?") && is_problem,
                "{said}"
            );
            assert_eq!(app.view, View::Chat);
        }
        assert_eq!(does(&mut app), []);
    }
}
