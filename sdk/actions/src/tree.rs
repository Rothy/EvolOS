//! How the small model on this PC finds what somebody wants, when its fixed list does not have
//! it: a few short questions, first about the area, then about what is there, then about the
//! value. Each has a few words to choose from. See
//! docs/adr/0079-the-ai-can-do-what-a-person-can.md
//!
//! The texts were measured with the real model, see `tree_tests.rs` in `services/model`. Measure
//! again after a change.

use alloc::{format, string::String, vec::Vec};

use crate::{has_one_of, starts_with_one_of, words};

pub struct Area {
    pub name: &'static str,
    /// With what somebody says who wants something there.
    pub about: &'static str,
    /// Ends the sentence "The computer ...".
    pub does: &'static str,
    pub entries: &'static [Entry],
}

pub struct Entry {
    pub name: &'static str,
    /// What it does, and after the first sentence what somebody says who wants it.
    pub about: &'static str,
    pub then: Then,
}

pub enum Then {
    /// Such as `{"name": "restart"}`. A `$number` or a `$zone` in it is what the user wrote.
    Call(&'static str),
    Values(&'static [Value]),
    /// Somebody else knows more about it, such as the names of the devices.
    Talk,
}

pub struct Value {
    pub name: &'static str,
    pub about: &'static str,
    pub call: &'static str,
}

const fn entry(name: &'static str, about: &'static str, call: &'static str) -> Entry {
    let then = Then::Call(call);
    Entry { name, about, then }
}

const fn with(name: &'static str, about: &'static str, values: &'static [Value]) -> Entry {
    let then = Then::Values(values);
    Entry { name, about, then }
}

const fn talk(name: &'static str, about: &'static str) -> Entry {
    let then = Then::Talk;
    Entry { name, about, then }
}

const fn value(name: &'static str, about: &'static str, call: &'static str) -> Value {
    Value { name, about, call }
}

macro_rules! call {
    ($name:literal) => {
        concat!(r#"{"name": ""#, $name, r#"", "arguments": {}}"#)
    };
    ($name:literal, $($argument:literal: $value:literal),+) => {
        concat!(
            r#"{"name": ""#, $name, r#"", "arguments": {"#,
            call!(@ $($argument: $value),+),
            "}}"
        )
    };
    (@ $argument:literal: $value:literal) => {
        concat!("\"", $argument, "\": \"", $value, "\"")
    };
    (@ $argument:literal: $value:literal, $($rest:tt)+) => {
        concat!("\"", $argument, "\": \"", $value, "\", ", call!(@ $($rest)+))
    };
}

pub const TREE: &[Area] = &[
    Area {
        name: "sound",
        about: "how loud this computer is, silence. \"Lauter bitte\", \"it is too quiet\", \"sei still\", \"test the speakers\"",
        does: "changes or tests the sound of the computer",
        entries: &[
            with(
                "volume",
                "makes it louder or quieter. \"Lauter\", \"too loud\", \"volume 60\"",
                &[
                    value(
                        "louder",
                        "\"it is too quiet\", \"lauter\"",
                        call!("change_setting", "setting": "volume", "value": "louder"),
                    ),
                    value(
                        "quieter",
                        "\"it is too loud\", \"leiser\"",
                        call!("change_setting", "setting": "volume", "value": "quieter"),
                    ),
                    value(
                        "number",
                        "\"volume 60\"",
                        call!("change_setting", "setting": "volume", "value": "$number"),
                    ),
                ],
            ),
            with(
                "mute",
                "turns the sound off or on again. \"Be silent\", \"Ton aus\", \"Ton wieder an\"",
                &[
                    value(
                        "silent",
                        "\"be silent\", \"Ton aus\", \"mute\"",
                        call!("change_setting", "setting": "mute", "value": "on"),
                    ),
                    value(
                        "audible",
                        "\"Ton wieder an\", \"I want to hear you\"",
                        call!("change_setting", "setting": "mute", "value": "off"),
                    ),
                ],
            ),
            entry(
                "test",
                "plays a melody to test the speakers. \"Test the speakers\"",
                call!("do", "what": "test_sound"),
            ),
        ],
    },
    Area {
        name: "keyboard",
        about: "layout and letters of the keyboard. \"The y and z keys are swapped\", \"deutsche Tastatur\"",
        does: "changes the keyboard layout of the computer",
        entries: &[with(
            "layout",
            "changes the layout of the keyboard",
            &[
                value(
                    "us",
                    "American, English",
                    call!("set_keyboard", "layout": "us"),
                ),
                value(
                    "german",
                    "with ä, ö and ü, Y and Z are swapped",
                    call!("set_keyboard", "layout": "german"),
                ),
            ],
        )],
    },
    Area {
        name: "clock",
        about: "time zone and time of this computer. \"use the time of Paris\", \"the time is wrong\", \"stell die Uhr\"",
        does: "sets the clock or the time zone of the computer",
        entries: &[
            entry(
                "zone",
                "sets the time zone. \"use the time of Paris\", \"Zeitzone New York\"",
                call!("set_time_zone", "city": "$zone"),
            ),
            entry(
                "check",
                "gets the right time from the network. \"The time is wrong\", \"stell die Uhr\"",
                call!("do", "what": "check_clock"),
            ),
        ],
    },
    Area {
        name: "network",
        about: "Wi-Fi, cable, internet, IP address. \"I am offline\", \"connect to my Wi-Fi\", \"neue IP-Adresse\"",
        does: "changes or tests the network connection of the computer",
        entries: &[
            entry(
                "check",
                "tests the connection. \"I am offline\", \"no internet\"",
                call!("check_network"),
            ),
            entry(
                "join",
                "connects to a Wi-Fi. \"Connect to Wi-Fi\", \"ins WLAN\"",
                call!("open_page", "page": "network"),
            ),
            entry(
                "leave",
                "disconnects from the Wi-Fi. \"Trenne das WLAN\"",
                call!("do", "what": "leave_wifi"),
            ),
            entry(
                "automatic",
                "lets the network assign the IP address. \"Use DHCP\"",
                call!("use_automatic_address"),
            ),
            // Its numbers have to be exact, so the person writes them there.
            entry(
                "fixed",
                "sets a fixed IP address. \"Address 10.0.0.5\"",
                call!("open_page", "page": "network"),
            ),
        ],
    },
    Area {
        name: "updates",
        about: "new versions of EvolOS. \"Are you up to date?\", \"aktualisiere dich\"",
        does: "looks for updates of the computer or installs them",
        entries: &[
            entry(
                "search",
                "looks for a new version. \"Are you up to date?\"",
                call!("do", "what": "find_update"),
            ),
            entry(
                "install",
                "installs the new version. \"Aktualisiere dich jetzt\"",
                call!("do", "what": "install_update"),
            ),
            with(
                "automatic",
                "decides whether updates happen by themselves. \"Update every night\", \"ask me before you update\"",
                &[
                    value(
                        "on",
                        "\"update every night\"",
                        call!("change_setting", "setting": "updates", "value": "automatic"),
                    ),
                    value(
                        "off",
                        "\"ask me before you update\"",
                        call!("change_setting", "setting": "updates", "value": "manual"),
                    ),
                ],
            ),
        ],
    },
    Area {
        name: "models",
        about: "the AI models that answer. \"Get a better model\", \"use the AI of my other computer\"",
        does: "adds or removes AI models on the computer",
        entries: &[
            entry(
                "find",
                "looks for models in the network. \"Use the AI of my other computer\"",
                call!("find_models"),
            ),
            entry(
                "load",
                "downloads a better model. \"Get a better model\"",
                call!("do", "what": "get_model"),
            ),
            entry(
                "remove",
                "deletes a model. \"Remove the large model\"",
                call!("open_page", "page": "models"),
            ),
        ],
    },
    Area {
        name: "music",
        about: "songs on a stick. \"Play my songs\", \"nächstes Lied\", \"stop the music\"",
        does: "plays or stops music",
        entries: &[
            entry(
                "play",
                "plays a song or goes on. \"Play my songs\", \"weiter\"",
                call!("open_page", "page": "music"),
            ),
            entry(
                "pause",
                "stops the song. \"Stop the music\"",
                call!("do", "what": "pause_music"),
            ),
            entry(
                "next",
                "plays the next song. \"Nächstes Lied\"",
                call!("do", "what": "next_song"),
            ),
            entry(
                "previous",
                "plays the song before. \"Zurück zum Lied davor\"",
                call!("do", "what": "previous_song"),
            ),
        ],
    },
    // The conversation knows the names of the devices, and what an automation needs.
    Area {
        name: "devices",
        about: "lamps, sensors and boards in the house. \"Light off\", \"Heizung an\", \"how humid is it in the bathroom?\", \"add my new board\"",
        does: "shows, switches or measures devices in the house",
        entries: &[
            entry(
                "show",
                "shows the list of the devices. \"My devices\"",
                call!("open_page", "page": "devices"),
            ),
            talk(
                "switch",
                "turns a lamp or an output on or off. \"Light off\", \"Heizung an\"",
            ),
            talk(
                "measure",
                "reads a sensor, such as the temperature. \"How humid is it in the bathroom?\"",
            ),
            entry(
                "pair",
                "adds a new device. \"Add my new board\"",
                call!("open_page", "page": "devices"),
            ),
        ],
    },
    Area {
        name: "automation",
        about: "what happens by itself, at a time or after a sensor. \"Every morning at seven open the blinds\", \"wenn es dunkel wird, Lampe an\"",
        does: "makes or shows automations in the house",
        entries: &[
            talk(
                "make",
                "makes an automation, for a time or for something that happens. \"Every morning at seven open the blinds\"",
            ),
            entry(
                "show",
                "shows all automations. \"My automations\"",
                call!("open_page", "page": "automation"),
            ),
            entry(
                "remove",
                "deletes an automation. \"Lösche die Automation\"",
                call!("open_page", "page": "automation"),
            ),
        ],
    },
    Area {
        name: "tasks",
        about: "the list of what the user has to do for this house. \"What is left to do at home?\", \"I watered the plants\"",
        does: "shows or finishes tasks of the user",
        entries: &[
            entry(
                "show",
                "shows what is left to do. \"What is left to do?\"",
                call!("open_page", "page": "tasks"),
            ),
            entry(
                "finish",
                "says that a task is done. \"I watered the plants\"",
                call!("open_page", "page": "tasks"),
            ),
        ],
    },
    Area {
        name: "tools",
        about: "small programs on the screen, such as a timer or a list. \"I want to keep score\", \"mach mir eine Checkliste\", \"open my calculator\"",
        does: "makes or opens a small tool on the screen",
        entries: &[
            entry(
                "make",
                "makes a new tool. \"I want to keep score\", \"eine Checkliste\"",
                call!("make_tool"),
            ),
            entry(
                "open",
                "opens a tool that is there. \"Open my calculator\"",
                call!("open_page", "page": "views"),
            ),
        ],
    },
    Area {
        name: "computer",
        about: "power, camera, hardware, disks. \"Switch yourself off\", \"Neustart\", \"which processor is this?\", \"open the camera\"",
        does: "restarts the computer, turns it off or shows its hardware or camera",
        entries: &[
            entry(
                "restart",
                "restarts the computer. \"Neustart\"",
                call!("restart"),
            ),
            entry(
                "off",
                "turns the computer off. \"Switch yourself off\"",
                call!("shut_down"),
            ),
            entry(
                "camera",
                "shows the picture of the camera. \"Open the camera\"",
                call!("show_camera"),
            ),
            entry(
                "hardware",
                "shows the parts and their drivers. \"Which processor is this?\"",
                call!("show_hardware"),
            ),
            entry(
                "install",
                "puts EvolOS on a disk. \"Put EvolOS on the disk\"",
                call!("open_page", "page": "disks"),
            ),
            entry(
                "settings",
                "opens the settings. \"Open the settings\"",
                call!("open_settings"),
            ),
        ],
    },
];

const WHAT_AREA: &str = "You control this computer. What does the user want it to change, do or \
    show?";

/// Before the user and what the computer would do. The answer is yes or no.
pub const IS_MEANT: &str = "You check whether a computer understood its user. You read what the \
    user wrote and what the computer would do. Answer with yes or no only.\n\
    \"Lauter bitte\", makes it louder: yes\n\
    \"I am offline\", tests the connection: yes\n\
    \"Write a song about summer\", plays a song: no\n\
    \"Why is the sea so loud?\", makes it louder: no\n\
    \"Is my new board there?\", shows the list of the devices: yes\n\
    \"Play something by the Beatles\", plays a song: yes\n\
    \"I watered the plants\", says that a task is done: yes\n\
    \"Erzähl mir etwas über Lampen\", turns a lamp on or off: no";

/// Such as `"Lauter bitte", makes it louder:`.
pub fn is_meant(text: &str, does: &str) -> String {
    format!("\"{text}\", {does}:")
}

fn question(what: &str, lines: impl Iterator<Item = (&'static str, &'static str)>) -> String {
    let lines: Vec<String> = lines
        .map(|(name, about)| format!("{name}: {about}"))
        .collect();
    let lines = lines.join("\n");
    format!("{what} Answer with one of these words only.\n{lines}")
}

/// Asks for one of the [`TREE`].
pub fn about_areas() -> String {
    question(WHAT_AREA, TREE.iter().map(|one| (one.name, one.about)))
}

impl Area {
    /// Asks for one of its entries.
    pub fn question(&self) -> String {
        let what = format!(
            "The user wants something about {}. What exactly?",
            self.name
        );
        question(&what, self.entries.iter().map(|one| (one.name, one.about)))
    }
}

impl Entry {
    pub fn does(&self) -> &'static str {
        self.about.split(". ").next().unwrap_or_default()
    }

    /// Asks for one of its values.
    pub fn question(&self) -> Option<String> {
        let Then::Values(values) = &self.then else {
            return None;
        };
        let what = format!(
            "The user wrote about this: {}. What do they want?",
            self.does()
        );
        let lines = values.iter().map(|one| (one.name, one.about));
        Some(question(&what, lines))
    }
}

/// Starts of texts that never want something from this computer. Asking the model about them
/// would only make the user wait. "What is left to do?" and "Wie warm ist es?" can be more.
const NEVER: [&str; 34] = [
    "why",
    "who",
    "whose",
    "when",
    "write",
    "tell",
    "explain",
    "describe",
    "translate",
    "thanks",
    "thank",
    "hello",
    "hi",
    "imagine",
    "summarize",
    "compare",
    "i wonder",
    "warum",
    "wieso",
    "weshalb",
    "wer",
    "wessen",
    "wann",
    "schreib",
    "schreibe",
    "erzähl",
    "erzähle",
    "erklär",
    "erkläre",
    "beschreibe",
    "übersetze",
    "danke",
    "hallo",
    "formuliere",
];

pub fn may_be_order(text: &str) -> bool {
    let words = words(text);
    !words.is_empty() && !starts_with_one_of(&words, &NEVER)
}

/// Starts of questions. If the conversation already knows facts for one, such as the address of
/// this computer, the answer is worth more than a page.
const ASKS: [&str; 24] = [
    "what", "whats", "which", "where", "how", "is", "are", "am", "was", "were", "do", "does",
    "did", "has", "have", "wie", "wo", "welche", "welcher", "welches", "ist", "sind", "bin",
    "habe ich",
];

pub fn is_question(text: &str) -> bool {
    starts_with_one_of(&words(text), &ASKS)
}

/// The call with what the user wrote. None if something in it is missing.
pub fn filled(call: &str, text: &str) -> Option<String> {
    let mut call = String::from(call);
    if call.contains("$number") {
        let words = words(text);
        let number = words.iter().find_map(|word| word.parse::<u32>().ok())?;
        call = call.replace("$number", &format!("{number}"));
    }
    if call.contains("$zone") {
        // Who only says where they live may want to talk about it.
        const CLOCK: [&str; 5] = ["clock", "time", "uhr", "uhrzeit", "zeit"];
        const ZONE: [&str; 3] = ["zone", "timezone", "zeitzone"];
        let words = words(text);
        let names_zone = has_one_of(&words, &ZONE);
        let mut all = evolos_zones::ZONES.iter();
        let city = match all.find(|zone| zone.is_in(text)) {
            Some(zone) if names_zone || has_one_of(&words, &CLOCK) => zone.name,
            // EvolOS shows the list.
            None if names_zone => "",
            _ => return None,
        };
        call = call.replace("$zone", city);
    }
    Some(call)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, read};

    fn calls() -> Vec<&'static str> {
        let entries = TREE.iter().flat_map(|area| area.entries);
        let calls = entries.flat_map(|entry| match &entry.then {
            Then::Call(call) => [*call].into(),
            Then::Values(values) => values.iter().map(|one| one.call).collect(),
            Then::Talk => Vec::new(),
        });
        calls.collect()
    }

    #[test]
    fn every_way_ends_at_a_call() {
        assert!(calls().len() > 30);
        for call in calls() {
            let whole = filled(call, "Set the clock to 30 in Berlin").unwrap();
            assert!(matches!(read(&whole), Answer::Call(_)), "{whole}");
        }
    }

    #[test]
    fn every_question_is_short_and_has_different_names() {
        for area in TREE {
            let mut names: Vec<&str> = area.entries.iter().map(|one| one.name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), area.entries.len(), "{}", area.name);
            assert!(area.question().len() < 800);
            for entry in area.entries {
                assert!(!entry.does().is_empty() && !entry.does().contains('"'));
                assert_eq!(
                    entry.question().is_some(),
                    matches!(entry.then, Then::Values(_))
                );
            }
        }
        assert!(about_areas().len() < 2500);
    }

    #[test]
    fn most_questions_about_the_world_cost_no_time() {
        for text in [
            "Warum sind Flugzeuge so laut?",
            "Write a poem about lamps",
            "Danke!",
            "",
        ] {
            assert!(!may_be_order(text), "{text}");
        }
        for text in [
            "What is left to do?",
            "Wie warm ist es im Keller?",
            "Whisper",
        ] {
            assert!(may_be_order(text), "{text}");
        }
    }

    #[test]
    fn only_what_the_user_wrote_is_filled_in() {
        let volume = call!("change_setting", "setting": "volume", "value": "$number");
        assert!(
            filled(volume, "Lautstärke auf 25 bitte")
                .unwrap()
                .contains("\"25\"")
        );
        assert_eq!(filled(volume, "Lautstärke auf die Hälfte"), None);
        let zone = call!("set_time_zone", "city": "$zone");
        let call = filled(zone, "I moved to Tokyo, adapt the clock").unwrap();
        let Answer::Call(Call::SetTimeZone(Some(tokyo))) = read(&call) else {
            panic!("{call}");
        };
        assert_eq!(tokyo.city(), "Tokyo");
        let call = filled(zone, "Change my time zone").unwrap();
        assert_eq!(read(&call), Answer::Call(Call::SetTimeZone(None)));
        for text in ["I live in Tokyo", "I am off to work", "Is it time?"] {
            assert_eq!(filled(zone, text), None, "{text}");
        }
    }
}
