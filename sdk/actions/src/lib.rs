//! What EvolOS can do for whoever asks: a button, a written command, a model
//! or later a program outside. Every action is described once, in the form of
//! a tool of the Model Context Protocol (MCP).
//!
//! A [`Call`] is only a wish. Whoever carries it out checks who asked and
//! whether the user has to agree, see [`Call::consent`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::net::Ipv4Addr;
use evolos_protocol::{Address, Addressing};
use serde::Deserialize;
use serde_json::{Value, json};

/// What nearly every home network uses.
pub const USUAL_PREFIX: u8 = 24;

#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: &'static [Parameter],
    /// A question without any of these words is not about this action.
    topics: &'static [&'static str],
}

#[derive(Debug)]
pub struct Parameter {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: Kind,
    pub required: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Choice(&'static [&'static str]),
    /// Such as 192.168.1.50, or 192.168.1.50/24 if the prefix matters.
    Ip,
}

const NETWORK: &[&str] = &[
    "network",
    "internet",
    "connection",
    "address",
    "ip",
    "dhcp",
    "router",
    "gateway",
    "dns",
];

pub static ACTIONS: [Action; 5] = [
    Action {
        name: "set_keyboard",
        description: "Switches the layout of the keyboard",
        parameters: &[Parameter {
            name: "layout",
            description: "german has umlauts, and Y and Z the other way round",
            kind: Kind::Choice(&["us", "german"]),
            required: true,
        }],
        topics: &[
            "keyboard",
            "keyboards",
            // On a German keyboard with the US layout, the Y key writes a Z.
            "kezboard",
            "layout",
            "qwerty",
            "qwertz",
            "key",
            "keys",
            "typing",
            "umlaut",
            "umlauts",
        ],
    },
    Action {
        name: "set_address",
        description: "Gives this computer a fixed address in the network",
        parameters: &[
            Parameter {
                name: "address",
                description: "The new IP address of this computer",
                kind: Kind::Ip,
                required: true,
            },
            Parameter {
                name: "router",
                description: "The IP address of the router",
                kind: Kind::Ip,
                required: false,
            },
            Parameter {
                name: "dns",
                description: "The IP address of the DNS server",
                kind: Kind::Ip,
                required: false,
            },
        ],
        topics: NETWORK,
    },
    Action {
        name: "use_automatic_address",
        description: "Lets the network assign the address of this computer with DHCP",
        parameters: &[],
        topics: NETWORK,
    },
    Action {
        name: "restart",
        description: "Restarts this computer",
        parameters: &[],
        topics: &["restart", "restarting", "reboot", "rebooting"],
    },
    Action {
        name: "shut_down",
        description: "Turns this computer off",
        parameters: &[],
        topics: &["shut", "shutdown", "off", "power"],
    },
];

impl Action {
    /// As in the answer to `tools/list` of MCP.
    pub fn describe(&self) -> Value {
        let schema = |parameter: &Parameter| {
            let mut schema = json!({ "type": "string", "description": parameter.description });
            if let Kind::Choice(values) = parameter.kind {
                schema["enum"] = json!(values);
            }
            schema
        };
        let parameters = self.parameters.iter();
        let properties: serde_json::Map<String, Value> = parameters
            .clone()
            .map(|parameter| (parameter.name.to_string(), schema(parameter)))
            .collect();
        let required: Vec<&str> = parameters
            .filter(|parameter| parameter.required)
            .map(|parameter| parameter.name)
            .collect();
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
            },
        })
    }
}

/// Starts of sentences that ask for an answer and not for an action.
const QUESTIONS: &[&str] = &[
    "what", "whats", "who", "whose", "why", "which", "where", "how", "is", "are", "am", "was",
    "were", "does", "did", "do i", "do you", "do we", "do they",
];

fn only_asks(question: &str) -> bool {
    let mut sentences = question
        .split(['?', '!', '\n'])
        .flat_map(|part| part.split(". "))
        .map(|sentence| sentence.trim().to_lowercase().replace(['\'', '’'], ""))
        .filter(|sentence| !sentence.is_empty());
    sentences.all(|sentence| {
        QUESTIONS.iter().any(|start| {
            let rest = sentence.strip_prefix(start);
            rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        })
    })
}

/// The actions a question may be about. None if it only wants to know
/// something, because small models also act then.
pub fn meant(question: &str) -> Vec<&'static Action> {
    if only_asks(question) {
        return Vec::new();
    }
    let words: Vec<String> = question
        .split(|letter: char| !letter.is_alphanumeric() && letter != '.')
        .map(|word| word.trim_matches('.').to_lowercase())
        .collect();
    let has_ip = words.iter().any(|word| word.parse::<Ipv4Addr>().is_ok());
    ACTIONS
        .iter()
        .filter(|action| {
            let takes_ip = action.parameters.iter().any(|one| one.kind == Kind::Ip);
            has_ip && takes_ip
                || words
                    .iter()
                    .any(|word| action.topics.contains(&word.as_str()))
        })
        .collect()
}

/// Explains to a model how to ask for these actions.
pub fn instructions(actions: &[&Action]) -> String {
    let mut text = String::from("You can do this on this computer:\n");
    for action in actions {
        text += &format!("{}\n", action.describe());
    }
    text += "If I ask you to do one of these, do not explain. Answer only with the call, like \
             this: {\"name\": NAME, \"arguments\": {PARAMETER: VALUE}}\n\
             Use only values from my question. If I only ask something, answer in words.\n";
    text
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Us,
    German,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    SetKeyboard(Layout),
    SetAddress(Addressing),
    Restart,
    ShutDown,
}

/// When the user has to agree on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    Never,
    /// If somebody else than the user asked.
    ForOthers,
    Always,
}

impl Call {
    /// The [`Action`] behind it.
    pub fn name(&self) -> &'static str {
        match self {
            Call::SetKeyboard(_) => "set_keyboard",
            Call::SetAddress(Addressing::Automatic) => "use_automatic_address",
            Call::SetAddress(_) => "set_address",
            Call::Restart => "restart",
            Call::ShutDown => "shut_down",
        }
    }

    pub fn consent(&self) -> Consent {
        match self {
            Call::SetKeyboard(_) => Consent::Never,
            Call::SetAddress(Addressing::Automatic) => Consent::ForOthers,
            Call::SetAddress(_) | Call::Restart | Call::ShutDown => Consent::Always,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Words,
    Call(Call),
    /// Tries to be a call, but names something that does not exist.
    Unusable,
}

/// Reads the answer of a model. Only an answer that is nothing but one call
/// counts, so that an example inside a text does nothing.
pub fn read(answer: &str) -> Answer {
    if !may_be_call(answer) {
        return Answer::Words;
    }
    match serde_json::from_str::<Written>(unwrapped(answer)) {
        Ok(written) => written.call().map_or(Answer::Unusable, Answer::Call),
        Err(_) => Answer::Unusable,
    }
}

/// Whether an answer that is still being written looks like a call so far.
pub fn may_be_call(start: &str) -> bool {
    unwrapped(start).starts_with('{')
}

/// Models like to put a call into a block of code.
fn unwrapped(text: &str) -> &str {
    let text = text.trim_matches(|letter: char| letter == '`' || letter.is_whitespace());
    text.strip_prefix("json").unwrap_or(text).trim_start()
}

#[derive(Deserialize)]
struct Written {
    name: String,
    #[serde(default, alias = "parameters")]
    arguments: BTreeMap<String, String>,
}

impl Written {
    fn call(&self) -> Option<Call> {
        let action = ACTIONS.iter().find(|action| action.name == self.name)?;
        let is_known = |name: &String| action.parameters.iter().any(|one| one.name == name);
        if !self.arguments.keys().all(is_known) {
            return None;
        }
        match action.name {
            "set_keyboard" => match self.arguments.get("layout")?.to_lowercase().as_str() {
                "us" => Some(Call::SetKeyboard(Layout::Us)),
                "german" => Some(Call::SetKeyboard(Layout::German)),
                _ => None,
            },
            "set_address" => self.address().map(Call::SetAddress),
            "use_automatic_address" => Some(Call::SetAddress(Addressing::Automatic)),
            "restart" => Some(Call::Restart),
            "shut_down" => Some(Call::ShutDown),
            _ => None,
        }
    }

    fn address(&self) -> Option<Addressing> {
        let text = self.arguments.get("address")?;
        let (ip, prefix) = match text.split_once('/') {
            Some((ip, prefix)) => (ip, prefix.parse().ok()?),
            None => (text.as_str(), USUAL_PREFIX),
        };
        let optional = |name: &str| match self.arguments.get(name).map(String::as_str) {
            None | Some("") => Some(None),
            Some(text) => text.parse::<Ipv4Addr>().ok().map(Some),
        };
        let router = optional("router")?;
        let addressing = Addressing::Fixed {
            address: Address {
                ip: ip.parse().ok()?,
                prefix,
            },
            router,
            names: optional("dns")?.or(router),
        };
        addressing.is_usable().then_some(addressing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(router: Option<[u8; 4]>, names: Option<[u8; 4]>) -> Answer {
        Answer::Call(Call::SetAddress(Addressing::Fixed {
            address: Address {
                ip: [192, 168, 1, 50].into(),
                prefix: 24,
            },
            router: router.map(Into::into),
            names: names.map(Into::into),
        }))
    }

    #[test]
    fn every_action_can_be_called() {
        let router = Some([192, 168, 1, 1]);
        let calls = [
            (
                r#"{"layout": "German"}"#,
                Answer::Call(Call::SetKeyboard(Layout::German)),
            ),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1"}"#,
                fixed(router, router),
            ),
            ("{}", Answer::Call(Call::SetAddress(Addressing::Automatic))),
            ("{}", Answer::Call(Call::Restart)),
            ("{}", Answer::Call(Call::ShutDown)),
        ];
        assert_eq!(calls.len(), ACTIONS.len());
        for ((arguments, expected), action) in calls.into_iter().zip(&ACTIONS) {
            let name = action.name;
            let text = format!(r#"{{"name": "{name}", "arguments": {arguments}}}"#);
            assert_eq!(read(&text), expected, "{text}");
            assert!(matches!(expected, Answer::Call(call) if call.name() == name));
        }
    }

    #[test]
    fn the_description_has_the_form_of_mcp() {
        let text = ACTIONS[0].describe();
        assert_eq!(text["name"], "set_keyboard");
        let schema = &text["inputSchema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["layout"]["enum"][1], "german");
        assert_eq!(schema["required"][0], "layout");
        let required = &ACTIONS[1].describe()["inputSchema"]["required"];
        assert_eq!(required.as_array().unwrap().len(), 1);
    }

    #[test]
    fn values_are_read_with_care() {
        let router = Some([192, 168, 1, 1]);
        for (arguments, expected) in [
            (r#"{"address": "192.168.1.50/24"}"#, fixed(None, None)),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1", "dns": ""}"#,
                fixed(router, router),
            ),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1", "dns": "9.9.9.9"}"#,
                fixed(router, Some([9, 9, 9, 9])),
            ),
            (r#"{"address": "192.168.1.500"}"#, Answer::Unusable),
            (r#"{"address": "192.168.1.255"}"#, Answer::Unusable),
            (r#"{"address": "192.168.1.50/x"}"#, Answer::Unusable),
            (
                r#"{"address": "192.168.1.50", "router": "10.0.0.1"}"#,
                Answer::Unusable,
            ),
            (r#"{"router": "192.168.1.1"}"#, Answer::Unusable),
            (
                r#"{"address": "192.168.1.50", "force": "yes"}"#,
                Answer::Unusable,
            ),
        ] {
            let text = format!(r#"{{"name": "set_address", "arguments": {arguments}}}"#);
            assert_eq!(read(&text), expected, "{text}");
        }
    }

    #[test]
    fn only_a_call_alone_counts() {
        let call = r#"{"name": "restart", "arguments": {}}"#;
        for text in [
            call.to_string(),
            format!("```json\n{call}\n```"),
            format!("`{call}`"),
            format!("\n{call}\n"),
            r#"{"name": "restart"}"#.into(),
            r#"{"name": "restart", "parameters": {}}"#.into(),
        ] {
            assert_eq!(read(&text), Answer::Call(Call::Restart), "{text}");
        }
        for text in [
            "",
            "You can restart it.",
            &format!("For example: {call}"),
            "json is a format",
        ] {
            assert_eq!(read(text), Answer::Words, "{text}");
        }
        for text in [
            "{",
            "{}",
            &format!("{call} and {call}"),
            r#"{"name": "erase_disk", "arguments": {}}"#,
            r#"{"name": "set_keyboard", "arguments": {"layout": "klingon"}}"#,
            r#"{"name": "set_keyboard", "arguments": {}}"#,
            r#"{"name": "set_keyboard", "arguments": {"layout": 1}}"#,
            r#"{"name": "restart", "arguments": {"when": "now"}}"#,
            &"{\"x\":".repeat(100_000),
        ] {
            assert_eq!(read(text), Answer::Unusable);
        }
    }

    #[test]
    fn a_call_is_recognized_while_it_is_written() {
        for text in ["{", "```json\n{\"na", " {"] {
            assert!(may_be_call(text), "{text}");
        }
        for text in ["", "`", "Yes", "json"] {
            assert!(!may_be_call(text), "{text}");
        }
    }

    #[test]
    fn a_question_brings_only_the_actions_it_is_about() {
        let names = |question| -> Vec<&str> {
            let actions = meant(question);
            actions.iter().map(|action| action.name).collect()
        };
        assert_eq!(names("My keyboard is wrong."), ["set_keyboard"]);
        let address = ["set_address", "use_automatic_address"];
        assert_eq!(names("Fix my internet!"), address);
        assert_eq!(names("I want 192.168.1.50/24"), address[..1]);
        assert_eq!(names("Please reboot"), ["restart"]);
        assert_eq!(names("Turn it off."), ["shut_down"]);
        assert_eq!(names("Why is that? Restart it!"), ["restart"]);
        assert_eq!(names("Do a restart"), ["restart"]);
        assert_eq!(names("Isolate me, power off"), ["shut_down"]);
        for other in [
            "Tell me a joke",
            "What is a ship?",
            "Version 1.2.3",
            "",
            "What's a keyboard? Who invented it?",
            "is my address automatic",
            "Do you know my IP?",
        ] {
            assert!(names(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn dangerous_calls_need_consent() {
        assert_eq!(Call::Restart.consent(), Consent::Always);
        assert_eq!(Call::ShutDown.consent(), Consent::Always);
        let automatic = Call::SetAddress(Addressing::Automatic);
        assert_eq!(automatic.consent(), Consent::ForOthers);
        let layout = Call::SetKeyboard(Layout::German);
        assert_eq!(layout.consent(), Consent::Never);
    }

    #[test]
    fn the_instructions_name_every_action() {
        let all: Vec<&Action> = ACTIONS.iter().collect();
        let text = instructions(&all);
        for action in &ACTIONS {
            assert!(text.contains(action.name));
        }
    }
}
