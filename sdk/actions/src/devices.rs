//! What a person or a model can do with the devices that belong to this EvolOS.
//! A model learns of it only once there is a device. The names it uses are the
//! ones that a person gave: docs/adr/0027-device-management.md

use alloc::{format, string::String, vec::Vec};
use core::fmt;
use evolos_device::{MAX_NAME, PublicKey};

use crate::{Action, Choice, Kind, Parameter, words};

const FUNCTION: Parameter = Parameter {
    name: "function",
    description: "One of the names below",
    kind: Kind::Text,
    required: true,
};

const STATES: &[Choice] = &[
    Choice {
        value: "on",
        words: &["on", "an", "ein"],
    },
    Choice {
        value: "off",
        words: &["off", "aus"],
    },
];

pub const DEVICE_ACTIONS: [Action; 3] = [
    Action {
        name: "show_devices",
        description: "Shows the list of my own devices, which are not parts of this computer",
        parameters: &[],
    },
    Action {
        name: "read_device",
        description: "Measures whether something at a device is on or off",
        parameters: &[FUNCTION],
    },
    Action {
        name: "switch_device",
        description: "Switches something at a device on or off",
        parameters: &[
            FUNCTION,
            Parameter {
                name: "state",
                description: "The new state",
                kind: Kind::Choice(STATES),
                required: true,
            },
        ],
    },
];

/// The name of something that is connected to a device.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FunctionName {
    letters: [u8; MAX_NAME],
    length: usize,
}

impl FunctionName {
    pub fn new(name: &str) -> Option<Self> {
        let mut letters = [0; MAX_NAME];
        letters
            .get_mut(..name.len())?
            .copy_from_slice(name.as_bytes());
        (!name.is_empty()).then_some(FunctionName {
            letters,
            length: name.len(),
        })
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.letters[..self.length]).unwrap_or_default()
    }
}

impl fmt::Debug for FunctionName {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        self.as_str().fmt(to)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceFunction {
    /// `None` until EvolOS has found out which one is meant.
    pub device: Option<PublicKey>,
    pub name: FunctionName,
}

impl fmt::Debug for DeviceFunction {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        let device = self.device.map(|key| key.0[0]);
        write!(to, "{:?} of {device:?}", self.name)
    }
}

/// What a model has to know before a question about devices: the actions and
/// these names. `more` is how many other names there are.
pub fn about_devices(names: &[&str], more: usize) -> String {
    let tools: Vec<String> = DEVICE_ACTIONS.iter().map(Action::describe).collect();
    let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let mut text = format!(
        "I have devices of my own. For them you have these functions as well:\n{}\n",
        tools.join("\n")
    );
    if !names.is_empty() {
        text += &format!("Names at my devices: {}", names.join(", "));
        if more > 0 {
            text += &format!(", and {more} more");
        }
        text += ".\n";
    }
    text
}

fn place_in(text: &[String], name: &str) -> Option<(usize, usize)> {
    let name = words(name);
    if name.is_empty() {
        return None;
    }
    let place = text
        .windows(name.len())
        .position(|part| part == name.as_slice());
    place.map(|start| (start, start + name.len()))
}

/// Whether somebody wrote this name, with all of its words in a row.
pub fn is_written_in(name: &str, text: &str) -> bool {
    place_in(&words(text), name).is_some()
}

/// Whether somebody wrote this state.
pub fn says_state(on: bool, text: &str) -> bool {
    let value = if on { "on" } else { "off" };
    let state = STATES.iter().find(|one| one.value == value);
    let words = words(text);
    state.is_some_and(|one| words.iter().any(|word| one.words.contains(&word.as_str())))
}

/// Whether the text says nothing but to switch what has these names, and to
/// which state. Everything else is for a model.
pub fn wanted_state(text: &str, names: &[&str]) -> Option<bool> {
    const VERBS: [&str; 5] = ["turn", "switch", "schalte", "mach", "mache"];
    const EXTRA: [&str; 14] = [
        "please", "the", "my", "at", "of", "in", "bitte", "den", "die", "das", "der", "am", "im",
        "mein",
    ];
    let mut words = words(text);
    for name in names {
        if let Some((start, end)) = place_in(&words, name) {
            words.drain(start..end);
        }
    }
    words.retain(|word| !EXTRA.contains(&word.as_str()));
    let (verbs, rest): (Vec<&str>, Vec<&str>) = words
        .iter()
        .map(String::as_str)
        .partition(|word| VERBS.contains(word));
    let ([_], [state]) = (&verbs[..], &rest[..]) else {
        return None;
    };
    let state = STATES.iter().find(|one| one.words.contains(state))?;
    Some(state.value == "on")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ACTIONS, Answer, Call, may_be_call, read};

    #[test]
    fn a_state_has_to_be_written() {
        assert!(says_state(true, "Turn it ON, please"));
        assert!(says_state(false, "Schalte das aus"));
        assert!(!says_state(false, "Turn it on"));
        assert!(!says_state(true, "Do what it says"));
    }

    #[test]
    fn only_plain_orders_need_no_model() {
        let names = ["garden light", "Balcony"];
        for (text, state) in [
            ("Turn on the garden light", true),
            ("switch the Garden Light off, please", false),
            ("Turn the garden light at my balcony on", true),
            ("Schalte bitte garden light aus", false),
        ] {
            assert_eq!(wanted_state(text, &names), Some(state), "{text}");
        }
        for text in [
            "Do not turn on the garden light",
            "Turn on the garden light at noon",
            "Turn the garden light on and off",
            "Is the garden light on?",
            "garden light on",
            "Turn on the light",
            "Why does the garden light turn off",
        ] {
            assert_eq!(wanted_state(text, &names), None, "{text}");
        }
        assert!(is_written_in("light-2", "Is LIGHT 2 on?"));
        assert!(!is_written_in("light", "Is it lightning?"));
        assert!(!is_written_in("-", "a - b"));
    }

    #[test]
    fn a_model_can_ask_for_devices() {
        let light = DeviceFunction {
            device: None,
            name: FunctionName::new("garden light").unwrap(),
        };
        for (text, call) in [
            (
                r#"{"name": "show_devices", "arguments": {}}"#,
                Call::ShowDevices,
            ),
            (
                r#"{"name": "read_device", "arguments": {"function": "garden light"}}"#,
                Call::ReadDevice(light),
            ),
            (
                r#"{"name": "switch_device", "arguments": {"function": "garden light", "state": "On"}}"#,
                Call::SwitchDevice(light, true),
            ),
        ] {
            assert_eq!(read(text), Answer::Call(call));
            assert!(may_be_call(&text[..20]));
            assert!(DEVICE_ACTIONS.iter().any(|one| one.name == call.name()));
        }
        for arguments in [
            r#"{"function": "garden light"}"#,
            r#"{"function": "garden light", "state": "blue"}"#,
            r#"{"function": "a name that is much too long for it", "state": "on"}"#,
            r#"{"function": "", "state": "on"}"#,
            r#"{"function": "garden light", "state": "on", "agreed": "yes"}"#,
        ] {
            let text = format!(r#"{{"name": "switch_device", "arguments": {arguments}}}"#);
            assert_eq!(read(&text), Answer::Unusable, "{text}");
        }
    }

    #[test]
    fn a_model_learns_the_names_it_may_use() {
        let text = about_devices(&["garden light", "fan"], 3);
        assert!(text.contains("\"garden light\", \"fan\", and 3 more."));
        for action in &DEVICE_ACTIONS {
            assert!(text.contains(action.name));
            assert!(ACTIONS.iter().all(|other| other.name != action.name));
        }
        // The small model has to read it with the question.
        assert!(text.len() < 1200, "{} bytes", text.len());
        assert!(!about_devices(&[], 0).contains("Names"));
    }
}
