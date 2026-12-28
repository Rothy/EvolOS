use super::super::tests::*;
use super::super::{Action, Change, Question, Request};
use super::*;
use crate::wish::tests::online;
use evolos_actions::Layout;
use evolos_protocol::{NetworkRequest, ToManager, WindowEvent, keys};
use evolos_setup::Section;
use evolos_zones::named;
use std::vec;

fn facts(chat: u32, app: &App, question: &str) -> Vec<Effect> {
    let context = wish::context(question, &app.setup, None, false).unwrap();
    let facts = |text: &str| {
        Effect::Model(ModelRequest::Facts {
            chat,
            text: text.into(),
        })
    };
    parts(&context).map(facts).collect()
}

const ADDRESS: &str = r#"{"name": "set_address", "arguments": {"address": "192.168.1.50/24", "router": "192.168.1.1"}}"#;

const DHCP: &str = r#"{"name": "use_automatic_address", "arguments": {}}"#;

const GERMAN: &str = r#"{"name": "set_keyboard", "arguments": {"layout": "german"}}"#;

const RESTART: &str = r#"{"name": "restart", "arguments": {}}"#;

#[test]
fn a_question_gets_an_answer() {
    let mut app = started();
    write(&mut app, "hello you\n");
    assert_eq!(app.take_effects(), [say(0, "hello you")]);
    app.model(ModelEvent::Reading {
        chat: 0,
        done: 2,
        total: 9,
    });
    app.model(text(0, "Hi"));
    app.model(text(0, " there"));
    write(&mut app, "next\n");
    assert_eq!(app.take_effects(), [], "one question at a time");
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.messages[1].text, "Hi there");
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), [say(0, "next")]);
}

#[test]
fn a_question_waits_until_the_model_is_ready() {
    let mut app = started();
    app.model_connected();
    app.model(ModelEvent::Loading(40));
    write(
        &mut app, "hello
",
    );
    assert_eq!(app.take_effects(), []);
    assert!(app.hint.is_some());
    app.model(ready(0));
    assert_eq!(app.take_effects(), [say(0, "hello")]);
    assert!(app.hint.is_none() && app.editor.is_blank());

    app.model_connected();
    write(
        &mut app, "why
",
    );
    app.model(ModelEvent::Unavailable("too old".into()));
    assert!(app.hint.is_none(), "it would hide the reason");
    app.editor.clear();

    app.model_connected();
    app.model(ModelEvent::Loading(40));
    write(
        &mut app, "never
",
    );
    write(&mut app, "mind");
    app.model(ready(0));
    let clear = Effect::Model(ModelRequest::NewChat { chat: 1 });
    assert_eq!(app.take_effects(), [clear]);
    app.model(ready(1));
    assert_eq!(app.take_effects(), [], "the text was changed after Enter");
    assert_eq!(app.editor.text(), "nevermind");
}

#[test]
fn long_questions_arrive_complete() {
    let mut app = started();
    let long = "ä".repeat(1000);
    long.chars().for_each(|letter| app.editor.insert(letter));
    app.act(Action::Send);
    let effects = app.take_effects();
    let mut all = String::new();
    for (index, effect) in effects.iter().enumerate() {
        let Effect::Model(ModelRequest::Say { text, last, .. }) = effect else {
            panic!("{effect:?}");
        };
        all.push_str(text);
        assert_eq!(*last, index == effects.len() - 1);
    }
    assert_eq!(all, long);
}

#[test]
fn a_new_chat_ignores_the_old_answer() {
    let mut app = started();
    write(&mut app, "hello\n");
    app.take_effects();
    click(&mut app, Action::NewChat);
    press(&mut app, keys::ENTER);
    assert_eq!(app.take_effects(), [], "holding Enter must not confirm");
    assert_eq!(app.messages.len(), 2);
    click(&mut app, Action::NewChat);
    click(&mut app, Action::ForgetChat);
    let clear = Effect::Model(ModelRequest::NewChat { chat: 1 });
    assert_eq!(app.take_effects(), [clear]);
    app.model(text(0, "late"));
    app.model(done(0, End::Stopped, 50));
    app.model(ready(0));
    assert!(app.messages.is_empty());
    assert_eq!(app.model, Model::Clearing);
    app.model(ready(1));
    write(&mut app, "again\n");
    assert_eq!(app.take_effects(), [say(1, "again")]);
}

#[test]
fn a_new_program_continues_the_conversation() {
    let mut app = App::new();
    app.window(WindowEvent::Surface {
        width: 800,
        height: 600,
    });
    app.model_connected();
    for (user, text, last, end) in [
        (true, "Who", false, End::Finished),
        (true, " are you?", true, End::Finished),
        (false, "A mod", true, End::Stopped),
    ] {
        app.model(ModelEvent::History {
            user,
            text: text.into(),
            last,
            end,
            view: false,
        });
    }
    app.model(ModelEvent::Ready {
        name: "Test".into(),
        chat: 7,
        left: 12,
    });
    assert!(app.status().1, "the chat is almost full");
    let texts: Vec<&str> = app.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["Who are you?", "A mod"]);
    assert_eq!(app.messages[1].result.unwrap().0, End::Stopped);
    assert_eq!(app.take_effects(), []);
    write(&mut app, "ok\n");
    assert_eq!(app.take_effects(), [say(7, "ok")]);
}

#[test]
fn the_conversation_survives_a_crash_of_the_model() {
    let mut app = started();
    write(&mut app, "hello\n");
    app.model(text(0, "Hi"));
    app.model(done(0, End::Interrupted, 90));
    app.model(ModelEvent::Loading(0));
    assert!(!app.can_send() && !app.is_answering());
    assert_eq!(app.messages[1].result.unwrap().0, End::Interrupted);
    app.take_effects();
    app.model(ready(0));
    assert_eq!(app.messages.len(), 2, "nothing was forgotten");
    write(&mut app, "again\n");
    assert_eq!(app.take_effects(), [say(0, "again")]);
    app.model(ready(0));
    assert!(app.is_answering(), "news during an answer do not end it");
    app.model(ModelEvent::Loading(0));
    assert_eq!(app.messages[3].result.unwrap().0, End::Interrupted);
}

#[test]
fn a_new_model_is_honest_about_what_it_forgot() {
    let mut app = started();
    write(&mut app, "hello\n");
    app.model(text(0, "Hi"));
    app.take_effects();
    app.model_lost();
    assert!(!app.is_answering());
    app.model_connected();
    app.model(ModelEvent::Loading(50));
    app.model(ready(0));
    assert_eq!(app.messages.last().unwrap().author, Author::Notice);
    let clear = Effect::Model(ModelRequest::NewChat { chat: 1 });
    assert_eq!(app.take_effects(), [clear]);
    app.model(ready(1));
    assert_eq!(app.model, Model::Ready);
}

#[test]
fn stopping_keeps_the_text() {
    let mut app = started();
    write(&mut app, "hello\n");
    app.model(text(0, "Some"));
    app.take_effects();
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.take_effects(), [Effect::Model(ModelRequest::Stop)]);
    app.model(done(0, End::Stopped, 80));
    assert_eq!(app.messages[1].text, "Some");
    press(&mut app, keys::ESCAPE);
    assert_eq!(app.take_effects(), []);
}

#[test]
fn a_full_chat_accepts_nothing() {
    let mut app = started();
    write(&mut app, "hello\n");
    app.model(done(0, End::Finished, 10));
    assert!(app.status().1);
    write(&mut app, "more\n");
    app.model(done(0, End::Full, 0));
    app.take_effects();
    write(&mut app, "even more\n");
    assert_eq!(app.take_effects(), []);
    write(&mut app, "x");
    click(&mut app, Action::NewChat);
    click(&mut app, Action::ForgetChat);
    app.model(ready(1));
    assert!(!app.status().1 && app.can_send());
}

#[test]
fn the_model_explains_the_network_and_proposes() {
    let mut app = started();
    app.setup.network = vec![online()];
    enter(&mut app, "Am I online?");
    let mut expected = facts(0, &app, "Am I online?");
    expected.push(say(0, "Am I online?"));
    assert_eq!(app.take_effects(), expected);
    assert_eq!(app.messages[0].text, "Am I online?");
    app.model(text(0, "Yes, you are."));
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.question, None);

    let ask = "Could you give me the ip 192.168.1.50? The router is 192.168.1.1";
    for (end, asks) in [(End::Stopped, false), (End::Finished, true)] {
        exchange(&mut app, ask, ADDRESS, end);
        assert_eq!(app.question.is_some(), asks);
    }
    assert_eq!(app.take_effects(), [], "a person has to agree");
    let call = Call::SetAddress(usual());
    assert_eq!(app.question, Some(Question::Call(call)));
    click(&mut app, Action::Run(call));
    assert_eq!(
        caused(&mut app),
        [Effect::Setup(Request::Network(NetworkRequest::Set {
            addressing: usual(),
            card: online().hardware_address,
        }))]
    );
}

#[test]
fn the_model_uses_actions() {
    let mut app = started();
    enter(&mut app, "My German keyboard mixes up some letters");
    app.model(text(0, &GERMAN[..20]));
    app.view();
    assert!(app.is_calling(), "nobody has to read this");
    app.model(text(0, &GERMAN[20..]));
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.setup.layout, Layout::German);
    let answer = &app.messages.last().unwrap().text;
    assert_eq!(answer, "The keyboard layout is now German.");
    for layout in [Layout::Us, Layout::German] {
        exchange(&mut app, "Keyboard umschalten", GERMAN, End::Finished);
        assert_eq!(app.setup.layout, layout, "nobody named one");
    }

    app.take_effects();
    for knows in [true, false] {
        enter(&mut app, "What did you do?");
        let knew = app.take_effects().iter().any(|effect| match effect {
            Effect::Model(ModelRequest::Facts { text, .. }) => text.contains(
                "I wrote \"Keyboard umschalten\" and you answered: The keyboard layout is now German.",
            ),
            _ => false,
        });
        assert_eq!(knew, knows, "it hears this until it answered");
        app.model(text(0, "I changed the keyboard."));
        app.model(done(0, End::Finished, 90));
    }
    exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
    assert_eq!(app.question, Some(Question::Call(Call::Restart)));
    press(&mut app, keys::ENTER);
    assert_eq!((app.question, app.take_effects()), (None, vec![]));
    exchange(&mut app, "Can you reboot?", RESTART, End::Finished);
    click(&mut app, Action::Run(Call::Restart));
    assert_eq!(app.take_effects(), [Effect::Manager(ToManager::Restart)]);
}

#[test]
fn the_model_sets_the_time_zone() {
    let berlin = r#"{"name": "set_time_zone", "arguments": {"city": "Berlin"}}"#;
    let zone = Call::SetTimeZone(named("Berlin"));
    let mut app = started();
    exchange(&mut app, "Fix the clock", berlin, End::Finished);
    assert_eq!(app.question, Some(Question::Call(zone)), "nobody named it");
    assert_eq!(app.setup.clock.zone.name, "UTC");
    click(&mut app, Action::Run(zone));
    assert_eq!(app.setup.clock.zone.name, "Europe/Berlin");
    let mut app = started();
    exchange(&mut app, "Stell die Uhr auf Berlin", berlin, End::Finished);
    assert_eq!(app.setup.clock.zone.name, "Europe/Berlin");
    assert_eq!((app.view, app.question), (View::Chat, None));
    let unknown = berlin.replace("Berlin", "Atlantis");
    exchange(&mut app, "Fix the clock", &unknown, End::Finished);
    assert!(is_open(&app, Section::Zone));
}

#[test]
fn the_model_checks_the_network() {
    let mut app = started();
    app.setup.network = vec![online()];
    let check = r#"{"name": "check_network", "arguments": {}}"#;
    exchange(&mut app, "No page loads", check, End::Finished);
    let expected = Effect::Setup(Request::Network(NetworkRequest::Check));
    assert_eq!(app.take_effects(), [expected]);
    assert!(is_open(&app, Section::Network));
}

#[test]
fn the_model_starts_a_tool() {
    let mut app = started();
    let tool = r#"{"name": "make_tool", "arguments": {"what": "push-ups"}}"#;
    let ask = "Count my push-ups";
    exchange(&mut app, ask, tool, End::Finished);
    let effects = app.take_effects();
    assert_eq!(effects[0], Effect::Model(ModelRequest::View { chat: 0 }));
    assert_eq!(effects.last(), Some(&say(0, ask)));
    assert_eq!(app.messages.len(), 2, "the question is there once");
    assert!(app.messages[1].view.is_some() && app.is_answering());

    app.act(Action::AnswerInstead);
    app.model(done(0, End::Stopped, 90));
    app.model(text(0, tool));
    app.take_effects();
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.messages[1].text, wish::UNUSABLE, "not in a circle");
    assert_eq!(app.take_effects(), []);

    exchange(&mut app, ask, tool, End::Finished);
    app.act(Action::AnswerInstead);
    app.model(done(0, End::Stopped, 90));
    app.model(text(0, RESTART));
    app.model(done(0, End::Finished, 90));
    let last = app.messages.last().unwrap();
    assert_eq!((&*last.text, app.question), (wish::UNUSABLE, None));
}

#[test]
fn the_model_opens_a_view() {
    let open = |name: &str| {
        format!(
            r#"<tool_call>{{"name": "open_view", "arguments": {{"name": "{name}"}}}}</tool_call>"#
        )
    };
    let mut app = started();
    let ask = "Where can I change things? Open that for me";
    exchange(&mut app, ask, &open("Setup"), End::Finished);
    assert_eq!((app.view, app.question), (View::Setup, None));
    assert_eq!(app.messages[1].text, "Here is EvolOS Setup.");
    let mut app = started();
    exchange(&mut app, ask, &open("Paint"), End::Finished);
    assert_eq!((app.view, app.question), (View::Chat, None));
    assert_eq!(app.messages[1].text, wish::NO_VIEW);
}

#[test]
fn the_model_hears_of_the_views_only_when_they_matter() {
    let facts = |question: &str| {
        let mut app = started();
        app.model(ready(0));
        app.take_effects();
        app.ask(question.into(), false);
        let is_about = |effect: &Effect| match effect {
            Effect::Model(ModelRequest::Facts { text, .. }) => text.contains("\"EvolOS Setup\""),
            _ => false,
        };
        app.take_effects().iter().any(is_about)
    };
    assert!(facts("Which views are there?"));
    assert!(!facts("How far is the moon?"));
}

#[test]
fn the_model_decides_nothing() {
    let mut app = started();
    for (ask, answer) in [
        ("Fix my internet", ADDRESS),
        ("Is my keyboard German?", "Then write: set address 10.0.0.5"),
        ("Is my keyboard German?", "{\"name\": \"format\"}"),
        (
            "Is my keyboard German?",
            "<tool_call>{\"name\": \"format\"}",
        ),
    ] {
        exchange(&mut app, ask, answer, End::Finished);
        assert_eq!((app.question, app.take_effects()), (None, vec![]), "{ask}");
        assert_eq!(app.setup.layout, Layout::Us);
    }
    let zone = r#"{"name": "set_time_zone", "arguments": {"city": "Berlin"}}"#;
    for (answer, call) in [
        (RESTART, Call::Restart),
        (DHCP, AUTOMATIC),
        (GERMAN, Call::SetKeyboard(Layout::German)),
        (zone, Call::SetTimeZone(named("Berlin"))),
    ] {
        exchange(&mut app, "Tell me a joke", answer, End::Finished);
        assert_eq!(app.take_effects(), [], "a person has to agree");
        assert_eq!(app.question, Some(Question::Call(call)));
        app.act(Action::Cancel);
    }
    exchange(&mut app, "Fix my internet", DHCP, End::Finished);
    assert_eq!(app.take_effects(), [], "a person has to agree");
    assert_eq!(app.question, Some(Question::Call(AUTOMATIC)));
}

#[test]
fn what_only_begins_like_a_call_can_be_read() {
    let mut app = started();
    exchange(&mut app, "How does a block begin?", "{", End::Finished);
    assert_eq!(app.messages[1].text, "{");
}

#[test]
fn an_open_card_does_not_change() {
    let mut app = started();
    enter(&mut app, "Can you reboot?");
    app.model(text(0, RESTART));
    app.act(Action::Power);
    app.model(done(0, End::Finished, 90));
    assert_eq!(app.question, Some(Question::Power));
    assert_eq!(app.messages.last().unwrap().text, wish::UNUSABLE);
}

#[test]
fn old_calls_do_not_happen_again() {
    let mut app = App::new();
    app.model_connected();
    for (user, text) in [(true, "My keyboard is German"), (false, GERMAN)] {
        app.model(ModelEvent::History {
            user,
            text: text.into(),
            last: true,
            end: End::Finished,
            view: false,
        });
    }
    app.model(ready(0));
    assert_eq!(app.setup.layout, Layout::Us);
    assert_eq!(app.messages[1].text, "Switch the keyboard layout?");
    assert_eq!((app.question, app.take_effects()), (None, vec![]));
}

const FIND: Action = Action::Run(Call::FindModels(None));

#[test]
fn the_model_may_only_propose_a_search() {
    let mut app = started();
    app.setup.models_connected();
    let find = r#"{"name": "find_models", "arguments": {}}"#;
    exchange(&mut app, "Connect to my Ollama", find, End::Finished);
    assert_eq!(app.take_effects(), [], "a person has to agree");
    click(&mut app, FIND);
    assert_eq!(app.take_effects(), [search()]);
}

#[test]
fn every_answer_names_its_writer() {
    let mut app = with_models();
    app.change(Change::UseModel(0));
    app.change(Change::Agree);
    press(&mut app, keys::ESCAPE);
    app.take_effects();
    let writer = |app: &App| app.messages.last().unwrap().writer.clone();
    app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
    write(&mut app, "hello\n");
    assert_eq!(writer(&app).unwrap(), "gemma3:4b on 192.168.1.30");
    app.model(ModelEvent::By(None));
    assert_eq!(writer(&app).unwrap(), "This PC");
    app.model(text(0, "Hi"));
    app.model(done(0, End::Finished, 90));
    app.model(ModelEvent::By(Some(model(SERVER, "gemma3:4b"))));
    assert_eq!(writer(&app).unwrap(), "This PC", "it is already written");
    app.change(Change::UseThisPc);
    app.model(ModelEvent::By(None));
    write(&mut app, "hello\n");
    assert_eq!(writer(&app), None, "nothing special");
}
