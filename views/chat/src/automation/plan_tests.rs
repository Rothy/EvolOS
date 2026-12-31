//! Whatever a person or a model says, nothing but a proposal comes of it. Only the button
//! in the view saves one.

use super::*;
use super::{
    group_tests::with,
    tests::{HALL, texts},
};
use crate::{
    app::{Author, View, tests::*},
    line::{LITTLE, MUCH},
};
use evolos_automation_view::{Action as ThingChange, net::Step};
use evolos_protocol::{
    AutomationRequest, DevicesState, End, KnownPlan, ModelEvent, ModelRequest, Net, NetDevice,
    Plan, PlanDoes, PlanStart, PlanState, SettingsEvent, Target, ThingId, WindowEvent, in_parts,
    owner,
};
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
            r#"{"when": "sunset", "what": "lamp", "does": "on"}"#,
            "Sunrise and sunset",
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
        (NoPlan::NotNow, 0),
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

    // The search of a new automation keeps its letters.
    let mut app = at_net();
    app.change_thing(ThingChange::Net(Step::New));
    app.view();
    press(&mut app, keys::TAB);
    for _ in 0..40 {
        if !app.automation.leaves_letters() {
            break;
        }
        press(&mut app, keys::TAB);
    }
    assert!(!app.automation.leaves_letters(), "it has a list or a number");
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
