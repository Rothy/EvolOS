//! What the model learns with a question, and what its answer may cause.

use alloc::{format, string::String};
use evolos_actions::{self as actions, Answer, Call, Layout};
use evolos_protocol::{Addressing, NetworkState};

use crate::{models, network};

/// What the chat shows if the answer was a call that cannot be used.
pub const UNUSABLE: &str = "That did not work. Please say it in other words.";

/// Comes before a question that needs it: facts, and the actions it may mean.
pub fn context(question: &str, state: Option<&NetworkState>, layout: Layout) -> Option<String> {
    let mut text = String::new();
    if network::is_meant(question) {
        text += &network::facts(state);
    }
    let actions = actions::meant(question);
    if !actions.is_empty() {
        text += &actions::instructions(&actions);
    }
    if actions.iter().any(|action| action.name == "set_keyboard") {
        let (now, other) = (layout.value(), layout.other().value());
        text += &format!(
            "The keyboard layout is {now} now. If I want to change it and name no layout, I mean \
             {other}.\n"
        );
    }
    (!text.is_empty()).then(|| text + "My question: ")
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
        Call::ShowHardware => "Here is the hardware of this PC.".into(),
        Call::Restart => "Restart this PC?".into(),
        Call::ShutDown => "Shut down this PC?".into(),
    }
}

pub fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Us => "US",
        Layout::German => "German",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::tests::online;

    const ADDRESS: &str = r#"{"name": "set_address", "arguments": {"address": "192.168.1.50/24", "router": "192.168.1.1"}}"#;
    const RESTART: &str = r#"{"name": "restart", "arguments": {}}"#;

    #[test]
    fn a_question_brings_what_the_model_needs() {
        let state = online();
        let context = |question| context(question, Some(&state), Layout::German);
        assert_eq!(context("Tell me a joke"), None);
        let keyboard = context("My keyboard is German").unwrap();
        assert!(keyboard.contains("set_keyboard") && !keyboard.contains("Router"));
        assert!(keyboard.contains("layout is german now") && keyboard.contains("I mean us"));
        let network = context("Am I online?").unwrap();
        assert!(network.contains("Router: 192.168.1.1") && !network.contains("set_"));
        let both = context("Change my IP").unwrap();
        assert!(both.contains("Router: 192.168.1.1") && both.contains("set_address"));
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
