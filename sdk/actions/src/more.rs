//! What a strong model looks up before it uses it. Each question would bring a list of
//! everything that EvolOS can do, so it only names the subjects. See
//! docs/adr/0079-the-ai-can-do-what-a-person-can.md

use alloc::{format, string::String, vec::Vec};

use crate::{
    ACTIONS, Action, Kind, Parameter,
    job::{self, DO},
    may_begin_with,
    pick::{self, CHOOSE},
    written,
};

pub const MORE: &str = "more_functions";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Music,
    Models,
    Network,
    Drivers,
    Devices,
    /// Its connections, and what it does together with others.
    DeviceParts,
    /// What many of them get at once.
    DeviceGroups,
    Unit,
    OldDevice,
    Cells,
}

/// With what somebody can do there, so that a model knows when to look.
const SUBJECTS: [(Subject, &str, &str); 10] = [
    (Subject::Music, "music", "play a song, jump in it"),
    (
        Subject::Models,
        "models",
        "load, stop loading, use or remove an AI model, let only this PC answer",
    ),
    (Subject::Network, "network", "join a Wi-Fi"),
    (
        Subject::Drivers,
        "drivers",
        "build, load, start, stop or remove a driver",
    ),
    (
        Subject::Devices,
        "devices",
        "open, rename, change or remove a whole device or computer, run Automation there",
    ),
    (
        Subject::DeviceParts,
        "device_parts",
        "pair by USB; add, change or remove a sensor, switch or pin; let one use another",
    ),
    (
        Subject::DeviceGroups,
        "device_groups",
        "choose the Wi-Fi of all devices or a group, move them there, tag all",
    ),
    (
        Subject::Unit,
        "unit",
        "start, show, join, leave or end a unit of computers, take over devices, run Automation \
         here",
    ),
    (
        Subject::OldDevice,
        "old_device",
        "go on with an old device for a second life, stop or forget it",
    ),
    (
        Subject::Cells,
        "cells",
        "restart a part of EvolOS, open a failed view again",
    ),
];

impl Subject {
    pub fn name(self) -> &'static str {
        let mut all = SUBJECTS.iter();
        all.find(|one| one.0 == self).map_or("", |one| one.1)
    }

    /// What somebody can say before for the dialogs that this function opens there.
    pub(crate) fn proposal(self, function: &str) -> Option<&'static str> {
        Some(match (self, function) {
            (Subject::Devices, CHOOSE) | (Subject::DeviceGroups, DO) => {
                "What the user wants there, such as the new name, the tags, the group or the \
                 Wi-Fi. Leave it out if the user did not say it"
            }
            (Subject::DeviceParts, CHOOSE) => {
                "What the user said of a sensor or switch, such as: fan, switch, pin 4. Or the \
                 other device and its output. Else leave it out"
            }
            _ => return None,
        })
    }

    /// How a model asks for it.
    pub fn call(self) -> String {
        let name = self.name();
        format!(r#"{{"name": "{MORE}", "arguments": {{"about": "{name}"}}}}"#)
    }

    /// What the model reads then, as a message after its call.
    pub fn functions(self) -> String {
        let name = self.name();
        let has_some = |one: &&Action| match one.name {
            CHOOSE => pick::about(Some(self)).next().is_some(),
            DO => job::about(Some(self)).next().is_some(),
            _ => false,
        };
        let all = ACTIONS.iter().filter(has_some);
        let all: Vec<String> = all.map(|one| one.describe_for(Some(self))).collect();
        let all = all.join("\n");
        format!(
            "For \"{name}\", you also have this:\n{all}\n\nNow answer my last message. If you \
             need this for it, answer with nothing but the call."
        )
    }
}

/// The function that leads to all others.
pub(crate) static MORE_FUNCTIONS: Action = Action {
    name: MORE,
    // Tried with a real model: "what no other function does" was not clear enough.
    description: "Call this first whenever the user names a certain song, AI model, Wi-Fi, \
                  driver, device, computer or unit. It shows the functions that find it by its \
                  name, and no other function can do that",
    parameters: &[Parameter {
        name: "about",
        description: "",
        kind: Kind::Subject,
        required: true,
    }],
};

/// For the enumeration of a tool.
pub(crate) fn names() -> String {
    let names = SUBJECTS.iter().map(|one| format!("\"{}\"", one.1));
    names.collect::<Vec<_>>().join(", ")
}

pub(crate) fn descriptions() -> String {
    let all = SUBJECTS.iter().map(|one| format!("{}: {}", one.1, one.2));
    all.collect::<Vec<_>>().join(". ")
}

/// What a model wants to look up with this answer.
pub fn looked_up(answer: &str) -> Option<Subject> {
    let written = written(answer)??;
    let about = written.argument("about").filter(|_| written.name == MORE)?;
    let about = about.trim().to_lowercase();
    let mut all = SUBJECTS.iter();
    Some(all.find(|one| one.1 == about)?.0)
}

/// Whether an answer that is still being written can become one of these. The user does not
/// see it.
pub fn may_look_up(start: &str) -> bool {
    may_begin_with(start, MORE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, JOBS, MARK, PICKS, about, read};

    /// The names of the functions in this text. Each has to be a line of its own.
    fn tools(functions: &str) -> Vec<String> {
        let tools = functions.lines().filter(|line| line.starts_with('{'));
        let name = |tool: &str| {
            let tool: serde_json::Value = serde_json::from_str(tool).unwrap();
            tool["function"]["name"].as_str().unwrap().into()
        };
        tools.map(name).collect()
    }

    #[test]
    fn a_model_finds_everything_that_has_a_name() {
        let about = about();
        let lookup = MORE_FUNCTIONS.describe();
        assert!(about.contains(&lookup));
        for pick in &PICKS {
            assert!(!about.contains(pick.name), "{}", pick.name);
            let subject = pick.subject;
            assert!(lookup.contains(&format!("{}: ", subject.name())));
            let functions = subject.functions();
            assert!(functions.contains(pick.description));
            assert!(functions.len() < 1500, "{} bytes", functions.len());
            let others = PICKS.iter().filter(|one| one.subject != subject);
            for other in others {
                assert!(!functions.contains(other.name), "{}", other.name);
            }
            assert!(tools(&functions).iter().any(|name| name == "choose"));
        }
        for job in JOBS.iter().filter(|one| one.subject.is_some()) {
            assert!(!about.contains(job.name), "{}", job.name);
            let functions = job.subject.unwrap().functions();
            assert!(functions.contains(job.description));
            assert!(functions.len() < 1500, "{} bytes", functions.len());
            assert!(tools(&functions).iter().any(|name| name == "do"));
            assert!(!functions.contains("play_music"));
        }
        let tool: serde_json::Value = serde_json::from_str(&lookup).unwrap();
        assert_eq!(tool["function"]["name"], MORE);
    }

    #[test]
    fn a_call_for_more_is_recognised_while_it_is_written() {
        for (subject, ..) in SUBJECTS {
            let call = subject.call();
            let marked = format!("{MARK}\n{call}\n</tool_call>");
            for answer in [call, marked] {
                assert_eq!(looked_up(&answer), Some(subject));
                for (end, _) in answer.char_indices().skip(1) {
                    assert!(may_look_up(&answer[..end]), "{}", &answer[..end]);
                }
                // The chat has nothing to do with it.
                assert_eq!(read(&answer), Answer::Unusable);
            }
        }
        let other = r#"{"name": "restart", "arguments": {}}"#;
        assert_eq!(read(other), Answer::Call(Call::Restart));
        for answer in [
            "Hello",
            "{\"a\": 1}",
            other,
            "<b>",
            "more_functions are fun",
        ] {
            assert!(!may_look_up(answer), "{answer}");
            assert_eq!(looked_up(answer), None);
        }
        let unknown = r#"{"name": "more_functions", "arguments": {"about": "love"}}"#;
        assert_eq!(looked_up(unknown), None);
        assert_eq!(read(unknown), Answer::Unusable);
    }
}
