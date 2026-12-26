//! What a model has to know about this computer.

use alloc::{format, string::String, vec::Vec};

use crate::{ACTIONS, Action};

const WHO: &str = "You are the friendly assistant built into EvolOS, a free, open source \
    operating system with its own kernel, made by a community.";

const HANDBOOK: &str = "A question may bring a part of the handbook of EvolOS, which is always \
    right.";

const ACTING: &str = "You control this computer with your functions. If the user wants something \
    that a function does, or asks how to do it here, call it and do not explain. For everything \
    else, answer in words, in plain language and short. Most questions are about everyday life. \
    Answer those without mentioning EvolOS.";

const SCREEN: &str = "The screen shows this chat. EvolOS at the top left opens the views, which \
    are the small tools of the user. The gear at the top right opens EvolOS Setup with all \
    settings. EvolOS has no other programs and no files yet.";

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

fn tools() -> String {
    let tools: Vec<String> = ACTIONS.iter().map(Action::describe).collect();
    tools.join("\n")
}

/// What a model reads before a conversation: where it is, and what it can do
/// here.
pub fn about() -> String {
    let tools = tools();
    format!("{WHO} {TALKING}\n\n{SCREEN} {HANDBOOK}\n\n{SOMETIMES}\n{tools}\n\n{ONLY_THEN}")
}

/// Only for the decision whether a message is an order. As the start of a
/// conversation, it leads many models to a call for every question.
pub fn about_orders() -> String {
    let tools = tools();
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
        for text in [about(), about_orders()] {
            for action in &ACTIONS {
                assert!(text.contains(&format!("\n{}\n", action.describe())));
            }
            assert!(text.len() < 5000, "reading {} bytes takes time", text.len());
        }
    }
}
