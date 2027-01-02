//! What the model learns with a question, and what its answer may cause.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{self as actions, Answer, Call, Consent, Layout};
use evolos_handbook as handbook;
use evolos_protocol::{Addressing, NetworkState};
use evolos_setup::{Setup, layout_name, models, network};

use crate::{
    devices::{quoted, state},
    orders::texts_of,
    settings,
    things::card_of,
};

/// What the chat shows if the answer was a call that cannot be used.
pub const UNUSABLE: &str = "That did not work. Please say it in other words.";

/// What the chat shows if a model wants to open a view that is not there.
pub const NO_VIEW: &str = "You have no view with this name yet. Write \"I need\" and what it \
    should do, and EvolOS builds it.";

/// What a model learns with a question about the views.
pub fn about_views(names: &[&str]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let names = names.join(", ");
    format!(
        "I have these views: {names}. If I want to see or use one of them, answer with nothing but \
         {{\"name\": \"open_view\", \"arguments\": {{\"name\": \"<name of the view>\"}}}}\n"
    )
}

/// What a model learns later, because it does not remember its calls.
pub fn did(asked: &str, answer: &str) -> String {
    format!("Just before, I wrote \"{asked}\" and you answered: {answer}\n")
}

/// Comes before a question that needs it. `did` is what just happened. With
/// `in_words`, the user does not want a tool.
pub fn context(question: &str, setup: &Setup, did: Option<&str>, in_words: bool) -> Option<String> {
    let mut text = String::from(did.unwrap_or_default());
    if depends_on_time(question)
        && let Some(time) = setup.clock.sentence()
    {
        text += &format!("{time}\n");
    }
    if let Some(facts) = handbook::facts(question) {
        text += &facts;
    }
    if network::is_meant(question) {
        text += &network::facts(&setup.network);
    }
    text += &setup.facts(question);
    if in_words {
        text += "Answer in words. I do not want a tool.\n";
    }
    (!text.is_empty()).then(|| text + "My question: ")
}

pub(crate) fn words(text: &str) -> Vec<String> {
    let words = text.split(|letter: char| !letter.is_alphanumeric() && letter != '\'');
    words
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether somebody asks for nothing but the time or the date. The clock knows
/// them, a model does not.
pub fn asks_for_time(text: &str) -> bool {
    const QUESTION: [&str; 3] = ["what", "what's", "whats"];
    // Without one of them, "What is time?" is a question for a model.
    const NOW: [&str; 6] = ["it", "the", "now", "today", "today's", "todays"];
    const EXTRA: [&str; 3] = ["is", "right", "please"];
    let words = words(text);
    let has = |some: &[&str]| words.iter().any(|word| some.contains(&word.as_str()));
    let is_small = |word: &&str| [&QUESTION[..], &NOW, &EXTRA].concat().contains(word);
    let rest = words
        .iter()
        .map(String::as_str)
        .filter(|word| !is_small(word));
    match rest.collect::<Vec<_>>()[..] {
        ["time" | "date"] if words.len() == 1 => true,
        ["time" | "date" | "day"] => has(&QUESTION) && has(&NOW),
        _ => false,
    }
}

/// Such as "What can I do tomorrow?".
fn depends_on_time(question: &str) -> bool {
    const DAYS: [&str; 5] = ["today", "today's", "tomorrow", "yesterday", "tonight"];
    const PARTS: [&str; 6] = ["time", "date", "day", "weekday", "month", "year"];
    let words = words(question);
    let asks = |pair: &[String]| {
        matches!(pair[0].as_str(), "what" | "which") && PARTS.contains(&pair[1].as_str())
    };
    words.iter().any(|word| DAYS.contains(&word.as_str())) || words.windows(2).any(asks)
}

/// Reads an answer to this question. No value that the model made up counts.
pub fn read(answer: &str, question: &str, lines: &[NetworkState], current: Layout) -> Answer {
    let Answer::Call(call) = actions::read(answer) else {
        return actions::read(answer);
    };
    let known = match call {
        Call::SetAddress(addressing) => {
            network::without_inventions(addressing, question, lines).map(Call::SetAddress)
        }
        Call::FindModels(computer) => Some(Call::FindModels(models::without_inventions(
            computer, question,
        ))),
        Call::SetKeyboard(layout) => Some(Call::SetKeyboard(layout.as_meant_in(question, current))),
        _ => Some(call),
    };
    known.map_or(Answer::Unusable, Answer::Call)
}

/// Whether the user wrote about exactly this. Then a mistake of the model is
/// unlikely, and it needs no card.
pub fn is_named(call: Call, question: &str) -> bool {
    // On a German keyboard with the US layout, the Y key writes a Z.
    const KEYBOARD: [&str; 6] = [
        "keyboard", "kezboard", "tastatur", "layout", "umlaut", "qwert",
    ];
    const CLOCK: [&str; 5] = ["zone", "clock", "uhr", "zeitzone", "timezone"];
    let words = words(question);
    let is_about = |names: &[&str]| {
        let mut all = words.iter();
        all.any(|word| names.iter().any(|name| word.starts_with(name)))
    };
    match call {
        Call::SetKeyboard(_) => is_about(&KEYBOARD),
        Call::SetTimeZone(Some(zone)) => is_about(&CLOCK) && zone.is_in(question),
        Call::Set(id, change) => change.is_written_in(id, question),
        Call::Do(id) => id.is_meant_in(question),
        Call::Undo => is_about(&["undo", "take", "back", "rückgängig", "zurück"]),
        _ => false,
    }
}

/// The same if the model has read foreign text for this question. Such a text can say what to
/// do, so the words of the user have to say exactly this. What they cannot say that
/// clearly needs a card.
pub fn is_ordered(call: Call, question: &str) -> bool {
    let orders = actions::tree::may_be_order(question) && !actions::tree::is_question(question);
    orders
        && match call {
            // Which one that is, only the words of the user decide.
            Call::SwitchDevice(_, on) => actions::says_state(on, question),
            Call::Set(id, change) => change.is_exactly_in(id, question),
            _ => is_named(call, question),
        }
}

/// What the chat shows instead of a call. A question if it still needs a yes.
pub fn sentence(call: Call, is_named: bool) -> String {
    match call {
        Call::SetKeyboard(layout) if is_named => {
            format!("The keyboard layout is now {}.", layout_name(layout))
        }
        Call::SetKeyboard(layout) => format!("Switch the keyboard to {}?", layout_name(layout)),
        Call::SetTimeZone(None) => "Here are the time zones.".into(),
        Call::SetTimeZone(Some(zone)) if is_named => format!("Time zone: {}.", zone.city()),
        Call::SetTimeZone(Some(zone)) => format!("Set the time zone to {}?", zone.city()),
        Call::SetAddress(Addressing::Automatic) => "Use an automatic address?".into(),
        Call::SetAddress(Addressing::Fixed { address, .. }) => {
            format!("Use the address {}?", network::address(address))
        }
        Call::CheckNetwork => "Here is your network.".into(),
        Call::FindModels(None) => "Look for models in your network?".into(),
        Call::FindModels(Some(computer)) => format!("Look for models on {computer}?"),
        Call::OpenSettings => "Here are the settings.".into(),
        Call::ShowHardware => "Here is the hardware of this PC.".into(),
        Call::MakeTool => "A small tool for this.".into(),
        Call::OpenView => "Here is the view.".into(),
        Call::UseView => "Used the open view.".into(),
        Call::ChangeView => "Another version of the view.".into(),
        Call::MakeAutomation => "A proposal for an automation.".into(),
        Call::ChangeAutomation => "Another version of the automation.".into(),
        Call::RemoveAutomation => "Remove the automation?".into(),
        Call::ChangeRooms => "Another view of the rooms.".into(),
        Call::ShowDevices => "Here are your devices.".into(),
        Call::ReadDevice(function) => format!("Measuring {}.", quoted(&function)),
        Call::SwitchDevice(function, on) if is_named => {
            format!("Switching {} {}.", quoted(&function), state(on))
        }
        Call::SwitchDevice(function, on) => format!("Switch {} {}?", quoted(&function), state(on)),
        Call::ShowCamera => "Open the camera?".into(),
        Call::OpenPage(page) => format!("Opened: {}.", page.page().title),
        Call::Do(id) if is_named || id.job().consent == Consent::Never => texts_of(id).done.into(),
        Call::Do(id) => texts_of(id).question.into(),
        Call::Set(id, change) => settings::told(id, change, is_named),
        Call::Choose(id) => card_of(id).0.into(),
        Call::Undo if is_named => "The last change is taken back.".into(),
        Call::Undo => "Take the last change back?".into(),
        Call::Restart => "Restart this PC?".into(),
        Call::ShutDown => "Shut down this PC?".into(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::tests::{enter, started};
    use crate::{
        app::Effect,
        automation::apart_tests::{self, CELLAR, KITCHEN},
        drivers::tests::plug,
        music::tests::play_music,
        settings::tests::plug_speakers,
    };
    use evolos_actions::JobId;
    use evolos_protocol::{
        Address, AnalysisStep, DevicesEvent, DevicesRequest, NetworkStage, Plugged, PluggedState,
        Step, TimeEvent, TimeSource,
    };
    use evolos_setup::Section;
    use evolos_zones::named;
    use std::{fs, path::Path};

    pub fn online() -> NetworkState {
        NetworkState {
            stage: NetworkStage::Online,
            card: None,
            hardware_address: Some([2, 0, 0, 0, 0, 1]),
            automatic: true,
            address: Some(Address {
                ip: [192, 168, 1, 50].into(),
                prefix: 24,
            }),
            router: Some([192, 168, 1, 1].into()),
            names: None,
            speed: None,
            problem: None,
        }
    }

    /// 24 December 2026, 15:04 in UTC.
    pub fn time() -> TimeEvent {
        TimeEvent::Time {
            started: 1_798_124_640_000,
            source: TimeSource::Network,
        }
    }

    const ADDRESS: &str = r#"{"name": "set_address", "arguments": {"address": "192.168.1.50/24", "router": "192.168.1.1"}}"#;
    const RESTART: &str = r#"{"name": "restart", "arguments": {}}"#;

    #[test]
    fn a_question_brings_what_the_model_needs() {
        let mut setup = Setup::default();
        setup.network = vec![online()];
        setup.layout = Layout::German;
        assert_eq!(context("What can I do today?", &setup, None, false), None);
        setup.clock.event(time());
        let in_words = context("Tell me a joke", &setup, None, true).unwrap();
        assert!(in_words.contains("in words") && in_words.ends_with("My question: "));
        let context = |question| context(question, &setup, None, false);
        assert_eq!(context("Tell me a joke"), None);
        let network = context("Am I online?").unwrap();
        assert!(network.contains("Router: 192.168.1.1"));
        for question in ["What can I do today?", "Which year is a leap year?"] {
            let time = context(question).unwrap();
            assert!(time.starts_with("It is 15:04 UTC on Thursday, 24 December 2026.\n"));
        }
        for question in ["What takes time?", "I had a bad day"] {
            assert_eq!(context(question), None);
        }
        let handbook = context("Can I install apps on this PC?").unwrap();
        assert!(handbook.contains("no app store") && !handbook.contains("Router"));
        let both = context("Is there wifi or another network?").unwrap();
        assert!(both.contains("enter its password") && both.contains("Router"));
    }

    #[test]
    fn the_handbook_explains_all_settings_and_actions() {
        let sections = Section::ALL.map(|section| format!("{section:?}"));
        let actions = actions::ACTIONS
            .iter()
            .chain(&actions::CAMERA_ACTIONS)
            .chain(&actions::AUTOMATION_ACTIONS)
            .chain(&actions::ROOMS_ACTIONS);
        let actions = actions.map(|action| action.name.into());
        let there: Vec<String> = sections.into_iter().chain(actions).collect();
        let covered: Vec<&str> = handbook::topics().flat_map(|one| one.covers()).collect();
        for name in &there {
            let is_covered = covered.contains(&name.as_str());
            assert!(is_covered, "no topic in sdk/handbook/topics covers {name}");
        }
        for name in covered {
            assert!(there.iter().any(|one| one == name), "{name} is gone");
        }
    }

    #[test]
    fn the_handbook_names_what_is_on_the_screen() {
        fn read(path: &Path) -> String {
            if path.is_file() {
                return fs::read_to_string(path).unwrap();
            }
            let inside = fs::read_dir(path).unwrap();
            inside.map(|one| read(&one.unwrap().path())).collect()
        }
        let sources = [
            "src",
            "../setup/src",
            "../automation/src",
            "../devices/src",
            "../workshop/src",
            "../analysis/src",
        ]
        .map(|folder| read(&Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)))
        .concat();
        for topic in handbook::topics() {
            for label in topic.text.split("**").skip(1).step_by(2) {
                let is_there = sources.contains(&format!("\"{label}\""));
                assert!(is_there, "{} names {label:?}", topic.name);
            }
        }
    }

    #[test]
    fn what_the_handbook_says_to_write_works() {
        for topic in handbook::topics() {
            for text in topic.text.split('`').skip(1).step_by(2) {
                let mut app = started();
                app.setup.network = vec![online()];
                // So that every layout and zone is another one.
                let other = if text.ends_with("US") {
                    Layout::German
                } else {
                    Layout::Us
                };
                app.setup.layout = other;
                let before = (app.view, app.setup.layout, app.setup.clock.zone.name);
                let camera = evolos_protocol::UsbDevice {
                    classes: vec![0x0E_0200],
                    ..Default::default()
                };
                plug(&mut app, &[camera]);
                if text.contains("the screen of") || text.starts_with("operate ") {
                    // Somebody has to know which computer that is.
                    app.device(crate::afar::tests::unit());
                }
                let job = actions::job_wish(text);
                if let Some(JobId::EndUnit | JobId::AutomationHere) = job {
                    app.device(apart_tests::unit(CELLAR, CELLAR, KITCHEN));
                } else if job == Some(JobId::LeaveUnit) {
                    app.device(apart_tests::unit(KITCHEN, CELLAR, CELLAR));
                }
                if job == Some(JobId::GoOnDriver) {
                    crate::workshop::tests::go_to(&mut app, Step::Stuck);
                } else if job == Some(JobId::GoOnAnalysis) {
                    crate::upcycling::tests::go_to(&mut app, AnalysisStep::Photo);
                }
                if let Some(JobId::PairUsb | JobId::LookAtUsb) = job {
                    let lamp = PluggedState::Embedded {
                        name: "Lamp".into(),
                        chip: "ESP32-C3".into(),
                        firmware: "0.10.0".into(),
                        id: [1; 6],
                    };
                    for (port, state) in [(1, PluggedState::Waiting), (2, lamp)] {
                        let name = "Board".into();
                        app.device(DevicesEvent::Plugged(Plugged { port, name, state }));
                    }
                    app.take_effects();
                }
                if topic.name == "music" {
                    play_music(&mut app);
                }
                if topic.name == "sound" {
                    plug_speakers(&mut app);
                    enter(&mut app, "quieter");
                }
                let loudness = app.setup.loudness();
                enter(&mut app, text);
                let does_it = app.take_effects().iter().any(|effect| {
                    let runs = DevicesRequest::RunAutomation(CELLAR);
                    let looks = DevicesRequest::Look { port: 1 };
                    matches!(effect, Effect::OwnFiles(_) | Effect::Player(_))
                        || *effect == Effect::Devices(runs)
                        || *effect == Effect::Devices(looks)
                });
                let is_understood = if does_it {
                    true
                } else if actions::is_wish_for_view(text) {
                    !app.shelf.catalog().find(text).is_empty()
                } else if actions::is_wish_for_change(text) {
                    true
                } else {
                    let after = (app.view, app.setup.layout, app.setup.clock.zone.name);
                    let has_changed = before != after || loudness != app.setup.loudness();
                    app.question.is_some() || app.shown.is_some() || has_changed
                };
                assert!(is_understood, "{} says {text:?}", topic.name);
            }
        }
    }

    #[test]
    fn the_clock_answers_only_simple_questions() {
        for text in [
            "What time is it?",
            "what's the time",
            "Time",
            "What is the date today?",
            "What's today's date?",
            "What day is it?",
        ] {
            assert!(asks_for_time(text), "{text}");
        }
        for text in [
            "",
            "today",
            "It is time",
            "What is time?",
            "What time is it in Tokyo?",
            "What is a date?",
        ] {
            assert!(!asks_for_time(text), "{text}");
        }
    }

    #[test]
    fn invented_values_do_not_count() {
        let read = |answer: &str, question: &str, state: &[NetworkState]| {
            read(answer, question, state, Layout::Us)
        };
        let ask = "Give me 192.168.1.50, the router is 192.168.1.1";
        assert!(matches!(read(ADDRESS, ask, &[]), Answer::Call(_)));
        assert!(matches!(
            read(ADDRESS, "Keep my address", &[online()]),
            Answer::Call(_)
        ));
        for question in ["Fix my network", "I want the IP 192.168.1.50"] {
            assert_eq!(read(ADDRESS, question, &[]), Answer::Unusable);
        }
        let us = r#"{"name": "set_keyboard", "arguments": {"layout": "us"}}"#;
        let german = Answer::Call(Call::SetKeyboard(Layout::German));
        for question in ["I have a German keyboard", "Keyboard umschalten"] {
            assert_eq!(read(us, question, &[]), german, "{question}");
        }
        let find = r#"{"name": "find_models", "arguments": {"computer": "192.168.1.1"}}"#;
        let everywhere = Answer::Call(Call::FindModels(None));
        assert_eq!(read(find, "Find models in my network", &[]), everywhere);
        assert_eq!(read("{}", "Write some JSON", &[]), Answer::Words);
        assert_eq!(
            read(RESTART, "Please restart", &[]),
            Answer::Call(Call::Restart)
        );
        let berlin = Call::SetTimeZone(named("Berlin"));
        assert!(is_named(berlin, "Stelle die Uhr auf Berlin"));
        for question in ["Set the right time zone", "How late is it in Berlin?"] {
            assert!(!is_named(berlin, question), "{question}");
        }
        let german = Call::SetKeyboard(Layout::German);
        for question in ["I have a German kezboard", "Tastaturlayout wechseln"] {
            assert!(is_named(german, question), "{question}");
        }
        assert!(!is_named(german, "Tell me a joke about Germans"));
        assert!(!is_named(Call::Restart, "Restart"));
    }
}
