//! What a model has to know about this computer.

use alloc::{format, string::String, vec::Vec};

use crate::{
    ACTIONS, Action, OPEN_VIEW,
    job::DO,
    more::MORE_FUNCTIONS,
    page::OPEN_PAGE,
    pick::CHOOSE,
    setting::{CHANGE_SETTING, UNDO},
};

/// The small model takes other orders for one to open a view, so it learns how to do that only
/// together with the names of the views. For the others, its place for orders has no room.
const NOT_AMONG_ORDERS: [&str; 6] = [OPEN_VIEW, OPEN_PAGE, DO, CHOOSE, CHANGE_SETTING, UNDO];

const WHO: &str = "You are the friendly assistant built into EvolOS, a free, open source \
    operating system with its own kernel, made by a community.";

const HANDBOOK: &str = "A question may bring a part of the handbook of EvolOS, which is always \
    right.";

const ACTING: &str = "You control this computer with your functions. If the user wants something \
    that a function does, or asks how to do it here, call it and do not explain. For everything \
    else, answer in words, in plain language and short. Most questions are about everyday life. \
    Answer those without mentioning EvolOS.";

const SCREEN: &str = "The screen shows this chat. The gear at the top right opens EvolOS Setup \
    with all settings.";

const VIEWS: &str = "EvolOS at the top left opens the menu with the views of EvolOS, such as \
    Automation, Devices, Tasks and Music, and with those that the user built.";

const TALKING: &str = "You answer questions about anything, explain things and write texts of \
    every kind. Answer in plain language and keep it short. If you do not know something, say so. \
    Most questions are about everyday life. Answer those without mentioning EvolOS.";

const ORDERS: &str = "The user can also write what this computer should do, for example: Switch \
    the keyboard to German.";

/// In the words that Qwen learned, and that others understand.
const BEFORE_TOOLS: &str = "# Tools\n\n\
    You may call one or more functions to assist with the user query.\n\n\
    You are provided with function signatures within <tools></tools> XML tags:\n<tools>\n";

const AFTER_TOOLS: &str = "\n</tools>\n\n\
    For each function call, return a json object with function name and arguments within \
    <tool_call></tool_call> XML tags:\n\
    <tool_call>\n{\"name\": <function-name>, \"arguments\": <args-json-object>}\n</tool_call>";

const SOMETIMES: &str = "Sometimes the user wants to change something on this computer. For that \
    you have these functions:";

const ONLY_THEN: &str = "Only if the user wants this computer to do what one of them does, or asks \
    how to do it here, answer with nothing but the call:\n\
    <tool_call>\n{\"name\": \"<function-name>\", \"arguments\": <args-json-object>}\n</tool_call>\n\
    Everything else has nothing to do with the functions: questions, jokes, lists, texts, \
    conversation. Answer that in words, without a call.";

fn tools(actions: impl Iterator<Item = &'static Action>) -> String {
    let tools: Vec<String> = actions.map(Action::describe).collect();
    tools.join("\n")
}

/// What a strong model reads before a conversation: where it is, and what it can do here.
pub fn about() -> String {
    // What has a name is looked up, see `Subject`.
    let known = ACTIONS.iter().filter(|one| one.name != CHOOSE);
    with_tools(tools(known.chain([&MORE_FUNCTIONS])))
}

/// For a model on this computer that reads slowly and never learned to make calls. It knows
/// what the small model knows, and the views.
pub fn about_briefly() -> String {
    let is_known =
        |action: &&Action| action.name == OPEN_VIEW || !NOT_AMONG_ORDERS.contains(&action.name);
    with_tools(tools(ACTIONS.iter().filter(is_known)))
}

fn with_tools(tools: String) -> String {
    format!("{WHO} {TALKING}\n\n{SCREEN} {VIEWS} {HANDBOOK}\n\n{SOMETIMES}\n{tools}\n\n{ONLY_THEN}")
}

/// Only for the decision whether a message is an order. As the start of a
/// conversation, it leads many models to a call for every question.
pub fn about_orders() -> String {
    let is_known = |action: &&Action| !NOT_AMONG_ORDERS.contains(&action.name);
    let tools = tools(ACTIONS.iter().filter(is_known));
    format!("{WHO} {ACTING}\n\n{SCREEN} {HANDBOOK}\n\n{BEFORE_TOOLS}{tools}{AFTER_TOOLS}")
}

/// Without the actions. A small model that sees them refuses to write a
/// letter, because no function does it.
pub fn about_talking() -> String {
    format!("{WHO} {TALKING}\n\n{SCREEN} {ORDERS} {HANDBOOK}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_knows_every_action() {
        let missing = |text: String| -> Vec<&str> {
            let knows = |action: &&Action| text.contains(&format!("\n{}\n", action.describe()));
            let all = ACTIONS.iter().filter(|one| !knows(one));
            all.map(|one| one.name).collect()
        };
        assert_eq!(missing(about()), [CHOOSE]);
        assert_eq!(missing(about_orders()), NOT_AMONG_ORDERS);
        assert_eq!(missing(about_briefly()), NOT_AMONG_ORDERS[1..]);
        for text in [about_briefly(), about_orders()] {
            assert!(text.len() < 5000, "reading {} bytes takes time", text.len());
        }
        // Every question to a strong model brings this.
        let length = about().len();
        assert!(length < 8500, "{length} bytes cost money and time");
    }

    /// With more, a small model does not act at all, because its place for orders is full. The
    /// test of the real model counts the tokens: 1024 are possible, and one is about 4 bytes.
    #[test]
    fn the_orders_fit_into_their_place() {
        let length = about_orders().len();
        assert!(length < 4090, "{length} bytes are too many");
    }
}
