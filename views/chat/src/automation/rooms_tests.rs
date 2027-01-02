//! Another view of the rooms, from a sentence. It only changes what is shown.

use super::*;
use super::{
    group_tests::with,
    tests::{HALL, texts},
};
use crate::app::{View, tests::*};
use evolos_automation_view::{Action as ThingChange, net::Step};
use evolos_protocol::{
    AutomationRequest, DevicesState, End, ModelEvent, ModelRequest, Net, NetDevice, RoomPart,
    RoomView, in_parts, keys, owner,
};

/// The rooms, with a lamp and a pump.
pub(crate) fn at_rooms() -> App {
    let mut app = with(&["lamp", "pump"]);
    for (data, last) in in_parts(&(1_u32, Net::default())) {
        app.automation(AutomationEvent::Net { data, last });
    }
    app.automation(AutomationEvent::NetDevice(NetDevice {
        owner: owner(&HALL),
        name: "Box".into(),
        tags: [].into(),
    }));
    app.change_thing(ThingChange::Net(Step::Now));
    app.view();
    app.take_effects();
    app
}

pub(crate) fn says(app: &mut App, text: &str) {
    app.focus = app.field();
    enter(app, text);
    app.view();
}

pub(crate) fn is_there(app: &mut App, text: &str) -> bool {
    texts(app).iter().any(|one| one.contains(text))
}

/// What a model learns with this question.
fn learns(app: &mut App, question: &str) -> String {
    says(app, question);
    let effects = app.take_effects().into_iter();
    let told = effects.filter_map(|effect| match effect {
        Effect::Model(ModelRequest::Facts { text, .. }) => Some(text),
        _ => None,
    });
    told.collect()
}

#[test]
fn a_plain_sentence_changes_the_view_at_once() {
    let mut app = at_rooms();
    assert!(is_there(&mut app, "Pump"));
    says(&mut app, "Nur die Lampen, und größer");
    assert!(!is_there(&mut app, "Pump") && is_there(&mut app, "Lamp"));
    assert!(app.editor.is_blank() && app.messages.is_empty());
    assert_eq!(app.take_effects(), [], "nothing is switched or saved");

    says(&mut app, "save it as Evening");
    let sent = app.take_effects();
    let [Effect::Automation(AutomationRequest::SaveView { view, .. })] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!((&view.name[..], view.larger), ("Evening", 1));
    assert_eq!(view.only, [RoomPart::Lamps]);
    says(&mut app, "everything");
    assert!(is_there(&mut app, "Pump"));
}

/// The same words are about something else in any other place.
#[test]
fn it_is_only_about_the_open_rooms() {
    let mut app = at_rooms();
    app.change_thing(ThingChange::Net(Step::ToNet));
    app.view();
    assert!(!app.order_rooms("only the lamps"));
    app.show(View::Chat);
    assert!(!app.order_rooms("only the lamps"));
}

#[test]
fn what_is_about_something_else_goes_on() {
    let mut app = at_rooms();
    for text in ["show my devices", "add milk to my list", "settings"] {
        assert!(!app.order_rooms(text), "{text}");
    }
    says(&mut app, "turn the lamp on");
    let sent = app.take_effects();
    assert!(!sent.is_empty(), "the lamp goes on");
    says(&mut app, "turn the lamp off at 22:00");
    assert!(app.automation.asks_in_net(), "a proposal");
}

#[test]
fn a_model_gets_what_nobody_here_understands() {
    let mut app = at_rooms();
    app.model(ModelEvent::By(Some(flash())));
    let learned = learns(&mut app, "only what makes light, please");
    assert!(learned.contains("change_rooms"), "{learned}");
    assert!(learned.contains("lamp") && learned.contains("pump"));
    let call = r#"{"name": "change_rooms", "arguments": {"only": "lamps", "size": "larger"}}"#;
    app.model(text(0, call));
    app.model(done(0, End::Finished, 90));
    app.view();
    assert!(!is_there(&mut app, "Pump"));
    assert_eq!(app.messages.last().unwrap().text, "The view shows it now.");
    assert!(app.question.is_none(), "nobody has to agree");
}

#[test]
fn a_model_cannot_change_rooms_that_are_not_open() {
    let mut app = at_rooms();
    app.show(View::Chat);
    app.model(ModelEvent::By(Some(flash())));
    let learned = learns(&mut app, "Tell me a story about lamps");
    assert!(!learned.contains("change_rooms"), "{learned}");
    app.model(text(
        0,
        r#"{"name": "change_rooms", "arguments": {"only": "lamps"}}"#,
    ));
    app.model(done(0, End::Finished, 90));
    assert_ne!(app.messages.last().unwrap().text, "The view shows it now.");
}

#[test]
fn an_unknown_name_is_said_by_a_model_answer_too() {
    let mut app = at_rooms();
    app.model(ModelEvent::By(Some(flash())));
    learns(&mut app, "only the sauna");
    app.model(text(
        0,
        r#"{"name": "change_rooms", "arguments": {"only": "sauna"}}"#,
    ));
    app.model(done(0, End::Finished, 90));
    let said = &app.messages.last().unwrap().text;
    assert!(said.contains("called \"sauna\""), "{said}");
    assert!(is_there(&mut app, "Pump"), "nothing has changed");
}

/// In the chat, with two kept views.
pub(crate) fn with_kept() -> App {
    let mut app = at_rooms();
    for (number, part, name) in [(1, RoomPart::Lamps, "Hall wall"), (2, RoomPart::Others, "")] {
        let view = RoomView {
            net: 1,
            only: [part].into(),
            name: name.into(),
            ..RoomView::default()
        };
        app.automation(AutomationEvent::View { number, view });
    }
    app.act(Action::BackToChat);
    app.view();
    app.take_effects();
    app
}

fn shows_lamps(app: &mut App) -> bool {
    app.view();
    app.view == View::Automation && is_there(app, "Lamp") && !is_there(app, "Pump")
}

#[test]
fn a_kept_view_is_in_the_menu() {
    let mut app = with_kept();
    app.act(Action::ShowViews);
    app.view();
    assert!(is_there(&mut app, "Hall wall"));
    assert_eq!(app.focus, Some(Action::OpenRooms(1)));
    press(&mut app, keys::ENTER);
    assert!(app.shown.is_none() && shows_lamps(&mut app));
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.view, View::Chat, "it leads back at once");
    app.automation(AutomationEvent::ViewGone(1));
    app.act(Action::ToggleCells);
    assert!(!is_there(&mut app, "Hall wall"));
}

#[test]
fn its_name_opens_it_without_a_model() {
    for text in [
        "Hall wall",
        "show hall wall",
        "Hall",
        "zeig mir bitte Hall wall",
    ] {
        let mut app = with_kept();
        says(&mut app, text);
        assert!(shows_lamps(&mut app), "{text}");
        assert!(app.messages.is_empty() && app.editor.is_blank(), "{text}");
    }
    for text in ["mach hall wall an", "turn hall wall off", "hall wall on"] {
        let mut app = with_kept();
        says(&mut app, text);
        assert_eq!(app.view, View::Chat, "{text}");
    }
}

#[test]
fn a_model_opens_it_by_its_name() {
    let mut app = with_kept();
    let told = learns(
        &mut app,
        "open the view for the wall please, if there is one",
    );
    assert!(told.contains("Hall wall"), "{told}");
    let call = r#"{"name": "open_view", "arguments": {"name": "hall wall"}}"#;
    app.model(text(0, call));
    app.model(done(0, End::Finished, 90));
    assert!(shows_lamps(&mut app));
    assert_eq!(app.messages.last().unwrap().text, "Here is Hall wall.");
}

#[test]
fn a_sentence_that_worked_gets_no_warning() {
    let mut app = at_rooms();
    app.model(ModelEvent::Unavailable("MODEL.GGU is missing".into()));
    says(&mut app, "only the lamps");
    assert!(!is_there(&mut app, "Pump"));
    assert!(is_there(&mut app, "Simple sentences work here."));
    assert!(!app.status().1 && !is_there(&mut app, "MODEL.GGU"));
    says(&mut app, "how nice it is at home");
    assert!(app.status().1 && is_there(&mut app, "Say it more simply."));
    assert!(!app.editor.is_blank(), "the words stay");
    app.show(View::Chat);
    app.hint = None;
    assert!(app.status().1, "the chat needs it");
}

/// The line is there before the first device, so it takes what somebody writes.
#[test]
fn letters_go_into_the_line_without_any_device() {
    let mut app = started();
    app.automation_connected();
    app.automation(AutomationEvent::Devices(DevicesState::Active));
    for page in [Step::ToNet, Step::Now, Step::Things] {
        app.show(View::Automation);
        app.change_thing(ThingChange::Net(page));
        app.view();
        assert!(is_there(&mut app, "No devices yet"), "{page:?}");
        press(&mut app, keys::A);
        press(&mut app, keys::A);
        assert_eq!(app.editor.text(), "aa", "{page:?}");
        assert_eq!(app.focus, app.field());
        app.editor.clear();
        app.leave_focus();
    }
}
