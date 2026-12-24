//! What EvolOS can do for whoever asks: a button, a written command, a model
//! or later a program outside. Every action is described once, in the form of
//! a tool of the Model Context Protocol (MCP).
//!
//! A [`Call`] is only a wish. Whoever carries it out checks who asked and
//! whether the user has to agree, see [`Call::consent`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod about;
mod computer;
mod wish;

pub use about::ABOUT;
pub use computer::RemoteComputer;
pub use wish::is_wish_for_view;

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
    /// A question without all words of one of these is not about this action.
    topics: &'static [&'static [&'static str]],
    /// Whether it has to be an order. "My friend had to restart" is none.
    only_orders: bool,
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
    Choice(&'static [Choice]),
    /// Such as 192.168.1.50, or 192.168.1.50/24 if the prefix matters.
    Ip,
    /// Another computer, such as 192.168.1.30 or 192.168.1.30:11434.
    Computer,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: &'static str,
    /// Without one of these words, the user did not choose it. Models make
    /// choices up.
    words: &'static [&'static str],
}

const LAYOUTS: &[Choice] = &[
    Choice {
        value: "us",
        words: &[
            "us",
            "u.s",
            "usa",
            "american",
            "english",
            "qwerty",
            "englisch",
            "englische",
            "amerikanisch",
        ],
    },
    Choice {
        value: "german",
        words: &[
            "german", "germany", "umlaut", "umlauts", "qwertz", "deutsch", "deutsche", "umlaute",
        ],
    },
];

/// Whoever needs the German layout may also ask for it in German.
const KEYBOARD: &[&str] = &["keyboard", "kezboard", "layout", "tastatur"];

/// How many words apart is still close.
const CLOSE: usize = 3;

/// Close to the keyboard, one of these means the layout that is not in use.
/// "I have to change the batteries of my keyboard" does not.
const CHANGE: &[&str] = &[
    "change",
    "switch",
    "toggle",
    "swap",
    "swapped",
    "wrong",
    "other",
    "different",
    "fix",
    "instead",
    "ändern",
    "ändere",
    "wechseln",
    "wechsle",
    "umstellen",
    "andere",
    "falsch",
    "falsche",
    "vertauscht",
];

const NETWORK: &[&[&str]] = &[
    &["network"],
    &["internet"],
    &["connection"],
    &["address"],
    &["ip"],
    &["dhcp"],
    &["router"],
    &["gateway"],
    &["dns"],
];

const HARDWARE: &[&[&str]] = &[
    &["show", "hardware"],
    &["list", "hardware"],
    &["check", "hardware"],
    &["scan", "hardware"],
    &["see", "hardware"],
    &["my", "hardware"],
    &["show", "devices"],
    &["list", "devices"],
    &["show", "drivers"],
    &["list", "drivers"],
    &["missing", "driver"],
    &["missing", "drivers"],
];

const SETTINGS: &[&[&str]] = &[
    &["settings"],
    &["open", "setup"],
    &["show", "setup"],
    &["time", "zone"],
    &["timezone"],
];

pub static ACTIONS: [Action; 8] = [
    Action {
        name: "set_keyboard",
        description: "Switches the layout of the keyboard",
        parameters: &[Parameter {
            name: "layout",
            description: "german has umlauts, and Y and Z the other way round",
            kind: Kind::Choice(LAYOUTS),
            required: true,
        }],
        topics: &[
            &["keyboard"],
            &["keyboards"],
            // On a German keyboard with the US layout, the Y key writes a Z.
            &["kezboard"],
            &["layout"],
            &["qwerty"],
            &["qwertz"],
            &["key"],
            &["keys"],
            &["typing"],
            &["umlaut"],
            &["umlauts"],
            &["tastatur"],
        ],
        only_orders: false,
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
        only_orders: false,
    },
    Action {
        name: "use_automatic_address",
        description: "Lets the network assign the address of this computer with DHCP",
        parameters: &[],
        topics: NETWORK,
        only_orders: false,
    },
    Action {
        name: "find_models",
        description: "Looks for AI models on other computers in the network",
        parameters: &[Parameter {
            name: "computer",
            description: "The IP address of the computer, if the user names one",
            kind: Kind::Computer,
            required: false,
        }],
        topics: &[
            &["find", "models"],
            &["find", "model"],
            &["search", "models"],
            &["scan", "models"],
            &["look", "models"],
            &["other", "models"],
            &["connect", "model"],
            &["ollama"],
        ],
        only_orders: false,
    },
    Action {
        name: "open_settings",
        description: "Opens the settings: keyboard, time zone, language model, network and power",
        parameters: &[],
        topics: SETTINGS,
        only_orders: false,
    },
    Action {
        name: "show_hardware",
        description: "Shows the devices of this computer and which drivers are missing",
        parameters: &[],
        topics: HARDWARE,
        only_orders: false,
    },
    Action {
        name: "restart",
        description: "Restarts this computer",
        parameters: &[],
        topics: &[&["restart"], &["reboot"]],
        only_orders: true,
    },
    Action {
        name: "shut_down",
        description: "Turns this computer off",
        parameters: &[],
        topics: &[
            &["shut", "down"],
            &["shutdown"],
            &["turn", "off"],
            &["switch", "off"],
            &["power", "off"],
            &["power", "down"],
        ],
        only_orders: true,
    },
];

impl Action {
    /// As in the answer to `tools/list` of MCP.
    pub fn describe(&self) -> Value {
        let schema = |parameter: &Parameter| {
            let mut schema = json!({ "type": "string", "description": parameter.description });
            if let Kind::Choice(choices) = parameter.kind {
                let values: Vec<&str> = choices.iter().map(|choice| choice.value).collect();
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
    "what",
    "whats",
    "who",
    "whose",
    "why",
    "which",
    "where",
    "how",
    "is",
    "are",
    "am",
    "was",
    "were",
    "does",
    "did",
    "do i",
    "do you",
    "do we",
    "do they",
    "tell",
    "can you tell",
    "could you tell",
    "can you explain",
    "could you explain",
    "explain",
    "describe",
    "write",
    "translate",
    "i want to know",
    "i wonder",
];

/// Starts of orders for the actions that need one.
const ORDERS: &[&str] = &[
    "restart",
    "reboot",
    "shut",
    "shutdown",
    "turn",
    "switch",
    "power",
    "do",
    "can you",
    "could you",
    "would you",
    "will you",
    "you can",
    "you should",
    "i want",
    "i need",
    "i would like",
    "id like",
    "lets",
];

const FILLERS: &[&str] = &[
    "please", "ok", "okay", "now", "and", "then", "just", "so", "hey",
];

fn starts_with_one_of(words: &[String], starts: &[&str]) -> bool {
    starts.iter().any(|start| {
        let mut words = words.iter();
        start
            .split(' ')
            .all(|word| words.next().is_some_and(|next| next == word))
    })
}

/// The parts of a text with their words in small letters.
fn parts(text: &str, end: fn(char) -> bool) -> impl Iterator<Item = Vec<String>> {
    text.split(end)
        .flat_map(|part| part.split(". "))
        .map(words)
        .filter(|words| !words.is_empty())
}

fn words(text: &str) -> Vec<String> {
    text.replace(['\'', '’'], "")
        .split(|letter: char| !letter.is_alphanumeric() && letter != '.')
        .map(|word| word.trim_matches('.').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

fn only_asks(question: &str) -> bool {
    parts(question, |letter| matches!(letter, '?' | '!' | '\n'))
        .all(|sentence| starts_with_one_of(&sentence, QUESTIONS))
}

/// The actions a question may be about. None if it only wants to know
/// something, because small models also act then.
pub fn meant(question: &str) -> Vec<&'static Action> {
    if only_asks(question) {
        return Vec::new();
    }
    let all = words(question);
    let orders: Vec<Vec<String>> = parts(question, |letter| {
        matches!(letter, '?' | '!' | '\n' | ',' | ';' | ':')
    })
    .map(|mut words| {
        let is_filler = |word: &String| FILLERS.contains(&word.as_str());
        let start = words.iter().take_while(|word| is_filler(word)).count();
        words.split_off(start)
    })
    .filter(|words| starts_with_one_of(words, ORDERS))
    .collect();
    ACTIONS
        .iter()
        .filter(|action| {
            if action.only_orders {
                orders.iter().any(|words| action.is_topic_of(words))
            } else {
                action.is_topic_of(&all)
                    && (action.has_choices_in(&all)
                        || action.name == "set_keyboard" && means_other_layout(&all))
            }
        })
        .collect()
}

impl Action {
    fn is_topic_of(&self, words: &[String]) -> bool {
        let has = |word: &&str| words.iter().any(|one| one == word);
        let takes_ip = self.parameters.iter().any(|one| one.kind == Kind::Ip);
        takes_ip && words.iter().any(|word| word.parse::<Ipv4Addr>().is_ok())
            || self.topics.iter().any(|topic| topic.iter().all(has))
    }

    fn has_choices_in(&self, words: &[String]) -> bool {
        self.parameters
            .iter()
            .all(|parameter| match parameter.kind {
                Kind::Choice(choices) if parameter.required => {
                    choices.iter().any(|choice| choice.is_in(words))
                }
                _ => true,
            })
    }
}

impl Choice {
    fn is_in(&self, words: &[String]) -> bool {
        words.iter().any(|word| self.words.contains(&word.as_str()))
    }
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

impl Layout {
    pub fn other(self) -> Self {
        match self {
            Layout::Us => Layout::German,
            Layout::German => Layout::Us,
        }
    }

    /// As in a call.
    pub fn value(self) -> &'static str {
        LAYOUTS[self as usize].value
    }

    /// Whether a question names this layout, or wants another one than the
    /// `current` without a name.
    pub fn is_meant_in(self, question: &str, current: Self) -> bool {
        let words = words(question);
        if LAYOUTS.iter().any(|layout| layout.is_in(&words)) {
            LAYOUTS[self as usize].is_in(&words)
        } else {
            self != current && means_other_layout(&words)
        }
    }
}

fn means_other_layout(words: &[String]) -> bool {
    let places = |list: &'static [&str]| {
        let all = words.iter().enumerate();
        all.filter(|(_, word)| list.contains(&word.as_str()))
            .map(|(place, _)| place)
    };
    places(KEYBOARD).any(|one| places(CHANGE).any(|other| one.abs_diff(other) <= CLOSE))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    SetKeyboard(Layout),
    SetAddress(Addressing),
    /// In the whole network, or on this computer.
    FindModels(Option<RemoteComputer>),
    OpenSettings,
    ShowHardware,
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
            Call::FindModels(_) => "find_models",
            Call::OpenSettings => "open_settings",
            Call::ShowHardware => "show_hardware",
            Call::Restart => "restart",
            Call::ShutDown => "shut_down",
        }
    }

    pub fn consent(&self) -> Consent {
        match self {
            Call::SetKeyboard(_) | Call::OpenSettings | Call::ShowHardware => Consent::Never,
            Call::SetAddress(Addressing::Automatic) | Call::FindModels(_) => Consent::ForOthers,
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
            "find_models" => match self.arguments.get("computer").map(String::as_str) {
                None | Some("") => Some(Call::FindModels(None)),
                Some(text) => Some(Call::FindModels(Some(text.parse().ok()?))),
            },
            "open_settings" => Some(Call::OpenSettings),
            "show_hardware" => Some(Call::ShowHardware),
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
            (
                r#"{"computer": "192.168.1.30"}"#,
                Answer::Call(Call::FindModels(Some("192.168.1.30".parse().unwrap()))),
            ),
            ("{}", Answer::Call(Call::OpenSettings)),
            ("{}", Answer::Call(Call::ShowHardware)),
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
    fn models_are_searched_everywhere_or_on_one_computer() {
        let read = |arguments: &str| {
            read(&format!(
                r#"{{"name": "find_models", "arguments": {arguments}}}"#
            ))
        };
        for arguments in ["{}", r#"{"computer": ""}"#] {
            assert_eq!(read(arguments), Answer::Call(Call::FindModels(None)));
        }
        for computer in ["my server", "ollama.com", "192.168.1"] {
            let arguments = format!(r#"{{"computer": "{computer}"}}"#);
            assert_eq!(read(&arguments), Answer::Unusable, "{computer}");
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
        for layout in [
            "My keyboard is German.",
            "Can you change my keyboard?",
            "The keyboard layout is wrong",
            "My keyboard types z instead of y. What can I do?",
            "Stelle die Tastatur auf Deutsch",
            "Kannst du meine Tastatur umstellen?",
        ] {
            assert_eq!(names(layout), ["set_keyboard"], "{layout}");
        }
        let address = ["set_address", "use_automatic_address"];
        assert_eq!(names("Fix my internet!"), address);
        assert_eq!(names("I want 192.168.1.50/24"), address[..1]);
        for find in [
            "Find other models in my network",
            "Can you connect to my Ollama server?",
            "I have Ollama running on my other PC",
        ] {
            assert!(names(find).contains(&"find_models"), "{find}");
        }
        for show in ["Show me the hardware", "I think a driver is missing"] {
            assert_eq!(names(show), ["show_hardware"]);
        }
        for open in ["Open the settings", "My time zone is wrong"] {
            assert_eq!(names(open), ["open_settings"]);
        }
        assert_eq!(names("Please reboot"), ["restart"]);
        assert_eq!(names("Turn it off."), ["shut_down"]);
        assert_eq!(names("Why is that? Restart it!"), ["restart"]);
        assert_eq!(names("Do a restart"), ["restart"]);
        assert_eq!(names("Isolate me, power off"), ["shut_down"]);
        assert_eq!(names("The PC is slow, please restart it"), ["restart"]);
        assert_eq!(names("I'd like to turn this thing off"), ["shut_down"]);
        assert_eq!(names("Could you please reboot?"), ["restart"]);
        for other in [
            "Tell me a joke",
            "What is a ship?",
            "Version 1.2.3",
            "",
            "What's a keyboard? Who invented it?",
            "is my address automatic",
            "Do you know my IP?",
            "My new keyboard is beautiful",
            "How do I change the keyboard?",
            "I lost my key and have to change the lock",
            "I have to change the batteries of my keyboard, any tips?",
            "Can you tell me who invented the German keyboard?",
            "I'm off to work",
            "The power is gone, my friend had to restart the race",
            "We took the day off and shut the door",
            "Write a story about a German keyboard",
            "What is Ollama?",
            "I am looking for a model railway",
            "I am a truck driver",
        ] {
            assert!(names(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_layout_belongs_to_its_words() {
        for current in [Layout::Us, Layout::German] {
            let is_meant = |layout: Layout, question| layout.is_meant_in(question, current);
            assert!(is_meant(Layout::German, "I need UMLAUTS!"));
            assert!(!is_meant(Layout::Us, "I need UMLAUTS!"));
            assert!(is_meant(Layout::Us, "the U.S. layout"));
            assert!(!is_meant(Layout::German, "Change the keyboard to US"));
            assert!(is_meant(current.other(), "Change the keyboard"));
            assert!(!is_meant(current, "Change the keyboard"));
            assert!(!is_meant(current.other(), "My keyboard is loud"));
        }
        for layout in [Layout::Us, Layout::German] {
            let value = layout.value();
            assert!(layout.is_meant_in(value, layout));
            let text =
                format!(r#"{{"name": "set_keyboard", "arguments": {{"layout": "{value}"}}}}"#);
            assert_eq!(read(&text), Answer::Call(Call::SetKeyboard(layout)));
        }
    }

    #[test]
    fn dangerous_calls_need_consent() {
        assert_eq!(Call::Restart.consent(), Consent::Always);
        assert_eq!(Call::ShutDown.consent(), Consent::Always);
        let automatic = Call::SetAddress(Addressing::Automatic);
        assert_eq!(automatic.consent(), Consent::ForOthers);
        assert_eq!(Call::FindModels(None).consent(), Consent::ForOthers);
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
