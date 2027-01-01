//! Where something is in EvolOS. A person gets there with the menu or Setup, and with a
//! sentence or the AI just the same.

use alloc::{format, string::String, vec::Vec};

use crate::{ordered, says};

pub const OPEN_PAGE: &str = "open_page";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageId {
    Views,
    Cells,
    Devices,
    Automation,
    Now,
    Things,
    Tasks,
    Music,
    Upcycling,
    Keyboard,
    Clock,
    Models,
    Keys,
    Network,
    Hardware,
    Sound,
    Sharing,
    Parts,
    Disks,
    Updates,
    Power,
}

#[derive(Debug)]
pub struct Page {
    pub id: PageId,
    /// In a call.
    pub name: &'static str,
    /// As on the screen.
    pub title: &'static str,
    /// For a model.
    pub description: &'static str,
    /// What is left of "Open the tasks, please" without the small words.
    phrases: &'static [&'static str],
}

pub static PAGES: [Page; 21] = [
    Page {
        id: PageId::Views,
        name: "views",
        title: "Your views",
        description: "the menu with all views",
        phrases: &["views", "menu", "ansichten", "menü"],
    },
    Page {
        id: PageId::Cells,
        name: "cells",
        title: "Cells",
        description: "the running parts of EvolOS and their memory",
        phrases: &["cells", "zellen", "running programs"],
    },
    Page {
        id: PageId::Devices,
        name: "devices",
        title: "Devices",
        description: "boards, sensors and lamps in the house, and other computers with EvolOS",
        phrases: &["geräte", "sensors", "sensoren", "lamps", "lampen"],
    },
    Page {
        id: PageId::Automation,
        name: "automation",
        title: "Automation",
        description: "what happens by itself in the house",
        phrases: &[
            "automation",
            "automations",
            "automationen",
            "automatisierung",
            "automatisierungen",
        ],
    },
    Page {
        id: PageId::Now,
        name: "rooms",
        title: "Now",
        description: "what is on or open now",
        phrases: &[
            "now",
            "rooms",
            "what is on",
            "which lamps are on",
            "is everything off",
            "is everything closed",
            "jetzt",
            "räume",
            "zimmer",
            "was ist an",
            "was ist offen",
            "welche lampen sind an",
            "ist alles aus",
            "ist alles geschlossen",
        ],
    },
    Page {
        id: PageId::Things,
        name: "things",
        title: "Things",
        description: "all outputs, sensors and groups",
        phrases: &["things", "dinge"],
    },
    Page {
        id: PageId::Tasks,
        name: "tasks",
        title: "Tasks",
        description: "what somebody has to take care of in the house",
        phrases: &["tasks", "task list", "aufgaben", "aufgabenliste"],
    },
    Page {
        id: PageId::Music,
        name: "music",
        title: "Music",
        description: "the songs on a stick",
        phrases: &["music", "songs", "musik", "lieder"],
    },
    Page {
        id: PageId::Upcycling,
        name: "old_devices",
        title: "Upcycling",
        description: "gives an old device a second life",
        phrases: &["upcycling", "old devices", "alte geräte"],
    },
    Page {
        id: PageId::Keyboard,
        name: "keyboard",
        title: "Keyboard",
        description: "the layout of the keyboard",
        phrases: &[
            "keyboard",
            "tastatur",
            "einstellungen",
            "tastatureinstellungen",
        ],
    },
    Page {
        id: PageId::Clock,
        name: "clock",
        title: "Time zone",
        description: "time zone and time",
        phrases: &["clock", "uhr", "zeitzone", "zeitzonen"],
    },
    Page {
        id: PageId::Models,
        name: "models",
        title: "Language model",
        description: "the AI models that can answer",
        phrases: &[
            "models",
            "ai models",
            "modelle",
            "sprachmodelle",
            "ki modelle",
        ],
    },
    Page {
        id: PageId::Keys,
        name: "keys",
        title: "Your keys",
        description: "where the user unlocks saved keys and passwords",
        phrases: &["keys", "schlüssel", "saved passwords", "passwörter"],
    },
    Page {
        id: PageId::Network,
        name: "network",
        title: "Network",
        description: "cable, Wi-Fi in reach and addresses. The user joins a Wi-Fi there",
        phrases: &[
            "network",
            "networks",
            "wifi",
            "wlan",
            "netzwerk",
            "netzwerke",
            "connect wifi",
            "join wifi",
            "verbinde wlan",
            "mit wlan verbinden",
            "verbinde dich mit wlan",
        ],
    },
    Page {
        id: PageId::Hardware,
        name: "hardware",
        title: "Hardware",
        description: "the parts of this computer and their drivers",
        phrases: &["hardware", "drivers", "treiber"],
    },
    Page {
        id: PageId::Sound,
        name: "sound",
        title: "Sound",
        description: "volume and speakers",
        phrases: &["sound", "speakers", "ton", "lautsprecher"],
    },
    Page {
        id: PageId::Sharing,
        name: "sharing",
        title: "Sharing",
        description: "what may be given away of what EvolOS builds",
        phrases: &["sharing", "teilen"],
    },
    Page {
        id: PageId::Parts,
        name: "parts",
        title: "Install",
        description: "parts of EvolOS that can be added and removed, such as the music player",
        phrases: &[
            "parts",
            "install",
            "install parts",
            "remove parts",
            "teile",
            "installieren",
            "teile installieren",
            "teile entfernen",
        ],
    },
    Page {
        id: PageId::Disks,
        name: "disks",
        title: "Runs from",
        description: "disks of this computer. The user installs EvolOS there",
        phrases: &[
            "disks",
            "festplatten",
            "install evolos",
            "installiere evolos",
            "evolos installieren",
        ],
    },
    Page {
        id: PageId::Updates,
        name: "updates",
        title: "Updates",
        description: "new versions of EvolOS",
        phrases: &["updates", "aktualisierungen"],
    },
    Page {
        id: PageId::Power,
        name: "power",
        title: "Power",
        description: "restart and shut down",
        phrases: &["energie"],
    },
];

impl PageId {
    pub fn page(self) -> &'static Page {
        let mut all = PAGES.iter();
        all.find(|one| one.id == self).unwrap_or(&PAGES[0])
    }
}

/// For the enumeration of a tool.
pub(crate) fn names() -> String {
    let names = PAGES.iter().map(|one| format!("\"{}\"", one.name));
    names.collect::<Vec<_>>().join(", ")
}

pub(crate) fn descriptions() -> String {
    let all = PAGES.iter();
    let all = all.map(|one| format!("{}: {}", one.name, one.description));
    all.collect::<Vec<_>>().join(". ")
}

pub(crate) fn called(name: &str) -> Option<PageId> {
    let mut all = PAGES.iter();
    Some(all.find(|one| one.name == name)?.id)
}

/// Understands "Open the tasks" and "Zeig mir meine Geräte", but no other text about them.
pub fn page_wish(text: &str) -> Option<PageId> {
    let wanted = ordered(text);
    let mut all = PAGES.iter();
    Some(all.find(|one| says(&wanted, one.phrases))?.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Call, read};

    #[test]
    fn every_page_has_its_own_name_and_phrases() {
        let mut phrases: Vec<&str> = Vec::new();
        for page in &PAGES {
            assert_eq!(page.id.page().name, page.name);
            let answer = format!(
                r#"{{"name": "{OPEN_PAGE}", "arguments": {{"page": "{}"}}}}"#,
                page.name
            );
            assert_eq!(read(&answer), Answer::Call(Call::OpenPage(page.id)));
            for phrase in page.phrases {
                assert_eq!(page_wish(phrase), Some(page.id), "{phrase}");
                assert!(!phrases.contains(phrase), "{phrase} has two pages");
                phrases.push(phrase);
            }
        }
        let answer = r#"{"name": "open_page", "arguments": {"page": "attic"}}"#;
        assert_eq!(read(answer), Answer::Unusable);
    }

    #[test]
    fn simple_sentences_need_no_model() {
        for (text, page) in [
            ("Open the tasks, please", PageId::Tasks),
            ("Zeig mir meine Geräte", PageId::Devices),
            ("Öffne bitte die Einstellungen", PageId::Keyboard),
            ("Show me all my automations", PageId::Automation),
            ("What is on now?", PageId::Now),
            ("Zeig mir alle Räume", PageId::Now),
            ("Ist alles aus?", PageId::Now),
            ("Go to the network settings", PageId::Network),
            ("Connect to my Wi-Fi", PageId::Network),
        ] {
            assert_eq!(page_wish(text), Some(page), "{text}");
        }
        for text in [
            "",
            "open",
            "What are tasks?",
            "Do not open the tasks",
            "Write about music",
            "Zeig mir ein Rezept",
            "Which devices are the best?",
        ] {
            assert_eq!(page_wish(text), None, "{text}");
        }
    }
}
