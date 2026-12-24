//! What the model learns with a question, and what its answer may cause.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{self as actions, Answer, Call, Layout};
use evolos_protocol::{Addressing, NetworkState};
use evolos_setup::{Setup, layout_name, models, network};

/// What the chat shows if the answer was a call that cannot be used.
pub const UNUSABLE: &str = "That did not work. Please say it in other words.";

/// Comes before a question that needs it: facts, and the actions it may mean.
pub fn context(question: &str, setup: &Setup) -> Option<String> {
    let mut text = String::new();
    if depends_on_time(question)
        && let Some(time) = setup.clock.sentence()
    {
        text += &format!("{time}\n");
    }
    if network::is_meant(question) {
        text += &network::facts(setup.network.as_ref());
    }
    let actions = actions::meant(question);
    if !actions.is_empty() {
        text += &actions::instructions(&actions);
    }
    if actions.iter().any(|action| action.name == "set_keyboard") {
        let (now, other) = (setup.layout.value(), setup.layout.other().value());
        text += &format!(
            "The keyboard layout is {now} now. If I want to change it and name no layout, I mean \
             {other}.\n"
        );
    }
    (!text.is_empty()).then(|| text + "My question: ")
}

fn words(text: &str) -> Vec<String> {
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

/// Reads an answer to this question. The model may only use what it was told
/// about, and no value it made up.
pub fn read(answer: &str, question: &str, state: Option<&NetworkState>, current: Layout) -> Answer {
    let offered = actions::meant(question);
    match actions::read(answer) {
        Answer::Call(call) => {
            let known = match call {
                Call::SetAddress(addressing) => {
                    network::without_inventions(addressing, question, state).map(Call::SetAddress)
                }
                Call::FindModels(computer) => Some(Call::FindModels(models::without_inventions(
                    computer, question,
                ))),
                Call::SetKeyboard(layout) => layout.is_meant_in(question, current).then_some(call),
                _ => Some(call),
            };
            let was_offered = offered.iter().any(|action| action.name == call.name());
            known
                .filter(|_| was_offered)
                .map_or(Answer::Unusable, Answer::Call)
        }
        Answer::Unusable if offered.is_empty() => Answer::Words,
        other => other,
    }
}

/// What the chat shows instead of a call.
pub fn sentence(call: Call) -> String {
    match call {
        Call::SetKeyboard(layout) => {
            format!("The keyboard layout is now {}.", layout_name(layout))
        }
        Call::SetAddress(Addressing::Automatic) => "Use an automatic address?".into(),
        Call::SetAddress(Addressing::Fixed { address, .. }) => {
            format!("Use the address {}?", network::address(address))
        }
        Call::FindModels(None) => "Look for models in your network?".into(),
        Call::FindModels(Some(computer)) => format!("Look for models on {computer}?"),
        Call::OpenSettings => "Here are the settings.".into(),
        Call::ShowHardware => "Here is the hardware of this PC.".into(),
        Call::Restart => "Restart this PC?".into(),
        Call::ShutDown => "Shut down this PC?".into(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use evolos_protocol::{Address, NetworkStage, TimeEvent, TimeSource};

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
        setup.network = Some(online());
        setup.layout = Layout::German;
        assert_eq!(context("What can I do today?", &setup), None);
        setup.clock.event(time());
        let context = |question| context(question, &setup);
        assert_eq!(context("Tell me a joke"), None);
        let keyboard = context("My keyboard is German").unwrap();
        assert!(keyboard.contains("set_keyboard") && !keyboard.contains("Router"));
        assert!(keyboard.contains("layout is german now") && keyboard.contains("I mean us"));
        let network = context("Am I online?").unwrap();
        assert!(network.contains("Router: 192.168.1.1") && !network.contains("set_"));
        let both = context("Change my IP").unwrap();
        assert!(both.contains("Router: 192.168.1.1") && both.contains("set_address"));
        for question in ["What can I do today?", "Which year is a leap year?"] {
            let time = context(question).unwrap();
            assert!(time.starts_with("It is 15:04 UTC on Thursday, 24 December 2026.\n"));
        }
        for question in ["What takes time?", "I had a bad day"] {
            assert_eq!(context(question), None);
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
    fn only_offered_actions_with_known_addresses_count() {
        let read = |answer: &str, question: &str, state: Option<&NetworkState>| {
            read(answer, question, state, Layout::Us)
        };
        let ask = "Give me 192.168.1.50, the router is 192.168.1.1";
        assert!(matches!(read(ADDRESS, ask, None), Answer::Call(_)));
        assert!(matches!(
            read(ADDRESS, "Keep my address", Some(&online())),
            Answer::Call(_)
        ));
        for question in ["Fix my network", "I want the IP 192.168.1.50"] {
            assert_eq!(read(ADDRESS, question, None), Answer::Unusable);
        }
        let layout = r#"{"name": "set_keyboard", "arguments": {"layout": "us"}}"#;
        let answer = read(layout, "I have a German keyboard", None);
        assert_eq!(answer, Answer::Unusable);
        let answer = read(layout, "Change the keyboard", None);
        assert_eq!(answer, Answer::Unusable, "it is US already");
        let layout = r#"{"name": "set_keyboard", "arguments": {"layout": "german"}}"#;
        let answer = read(layout, "Change the keyboard", None);
        assert_eq!(answer, Answer::Call(Call::SetKeyboard(Layout::German)));
        assert_eq!(read(RESTART, "Fix my network", None), Answer::Unusable);
        let find = r#"{"name": "find_models", "arguments": {"computer": "192.168.1.1"}}"#;
        let everywhere = Answer::Call(Call::FindModels(None));
        assert_eq!(read(find, "Find models in my network", None), everywhere);
        assert_eq!(read(RESTART, "Write some JSON", None), Answer::Unusable);
        assert_eq!(read("{}", "Write some JSON", None), Answer::Words);
        assert_eq!(
            read(RESTART, "Please restart", None),
            Answer::Call(Call::Restart)
        );
    }
}
