//! The one table of the parts of EvolOS. The manager, Setup and the menu are made from it.
//! Why there are parts: docs/adr/0080-parts-that-come-when-needed.md
//!
//! A new cell comes into [`BASE`] or into a part, or a test of the manager fails. The base
//! is only for what a PC needs to start, show something and take input, answer with a model,
//! save, go online, and get, check and remove a part.
#![no_std]

use evolos_protocol::SystemPart;

/// What belongs to a part.
#[derive(Debug)]
pub struct About {
    pub part: SystemPart,
    /// On the screen.
    pub name: &'static str,
    /// Their names, as the manager knows them.
    pub cells: &'static [&'static str],
    /// On the stick, and used by nothing else.
    pub files: &'static [&'static str],
    /// It does nothing without them. Whoever removes one of them also removes this part.
    pub needs: &'static [SystemPart],
    /// It can do more with them, but works without.
    pub uses: &'static [SystemPart],
    /// EvolOS offers the part to whoever has one of these.
    pub offered_for: &'static [Hardware],
    /// `None` as long as nobody can remove it yet. Then nothing offers that either.
    pub choice: Option<Choice>,
}

/// What a person reads and what happens when they install or remove a part.
#[derive(Debug)]
pub struct Choice {
    /// Its name among the settings on the stick.
    pub setting: &'static str,
    /// What it does and how to open it.
    pub sentence: &'static str,
    /// What ends when somebody removes it.
    pub stops: &'static str,
    /// What is still there afterwards.
    pub stays: &'static str,
    pub ending: Ending,
}

/// How a part ends when somebody removes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Nothing outside of its cells goes on, so they just end. A part that switches
    /// something outside needs another way here: it is asked first, and has some time.
    AtOnce,
}

/// Something that a person plugs in. The base notices it also without the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hardware {
    /// A microcontroller at USB.
    Board,
    Camera,
}

/// Cells that are always there. The drivers come with the hardware, and are neither here
/// nor in a part.
pub const BASE: [&str; 22] = [
    "display", "chat", "model", "picker", "network", "fetcher", "clock", "storage", "library",
    "keys", "updates", "wifi", "sound", "view 1", "view 2", "view 3", "view 4", "install",
    "driver 1", "driver 2", "driver 3", "driver 4",
];

pub static PARTS: [About; 10] = [
    About {
        cells: &["player"],
        files: &["PLAYER.ELF"],
        choice: Some(Choice {
            setting: "part.music",
            sentence: "Plays the music on a stick. Write \u{201c}play music\u{201d}, or select \
                       Music in the menu.",
            stops: "Music that plays now stops.",
            stays: "Your music files stay on their stick.",
            ending: Ending::AtOnce,
        }),
        ..part(SystemPart::Music, "Music")
    },
    About {
        cells: &["tasks"],
        files: &["TASKS.ELF"],
        ..part(SystemPart::Tasks, "Tasks")
    },
    About {
        cells: &["devices"],
        files: &["DEVICES.ELF", "ESP32C3.EFW"],
        offered_for: &[Hardware::Board],
        ..part(SystemPart::Devices, "Devices")
    },
    About {
        cells: &["automate"],
        files: &["AUTOMATE.ELF"],
        // Also without any device: it reaches the other computers of the unit through it.
        needs: &[SystemPart::Devices],
        uses: &[SystemPart::Tasks],
        ..part(SystemPart::Automation, "Automation")
    },
    About {
        cells: &["analysis"],
        files: &["ANALYSIS.ELF"],
        // The helper that measures is one of the devices.
        uses: &[SystemPart::Devices],
        ..part(SystemPart::Upcycling, "Upcycling")
    },
    About {
        cells: &["workshop", "trial"],
        files: &["WORKSHOP.ELF"],
        ..part(SystemPart::Workshop, "Workshop")
    },
    About {
        cells: &["web"],
        // Its cell runs the program of `fetcher`, which is in the base.
        files: &["PAGE.ELF"],
        ..part(SystemPart::WebPages, "Web pages")
    },
    About {
        cells: &["camera"],
        files: &["CAMERA.ELF", "VIEWER.ELF"],
        // For a camera that does not follow the standard.
        uses: &[SystemPart::Workshop],
        offered_for: &[Hardware::Camera],
        ..part(SystemPart::Camera, "Camera")
    },
    About {
        cells: &["sharing"],
        files: &["SHARING.ELF"],
        ..part(SystemPart::Sharing, "Sharing")
    },
    About {
        cells: &["remote"],
        files: &["REMOTE.ELF", "AFAR.ELF"],
        needs: &[SystemPart::Devices],
        ..part(SystemPart::OtherComputers, "Other computers")
    },
];

const fn part(part: SystemPart, name: &'static str) -> About {
    About {
        part,
        name,
        cells: &[],
        files: &[],
        needs: &[],
        uses: &[],
        offered_for: &[],
        choice: None,
    }
}

pub fn about(part: SystemPart) -> &'static About {
    // A test checks that they are in the same order.
    &PARTS[part as usize]
}

/// The part that this cell belongs to. `None` for the base and the drivers.
pub fn part_of(cell: &str) -> Option<&'static About> {
    PARTS.iter().find(|about| about.cells.contains(&cell))
}

/// Those that a person can install and remove.
pub fn choices() -> impl Iterator<Item = (&'static About, &'static Choice)> {
    let all = PARTS.iter();
    all.filter_map(|about| Some((about, about.choice.as_ref()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{MAX_SETTING_NAME, VIEW_CELLS};

    #[test]
    fn each_part_is_found() {
        for (place, one) in PARTS.iter().enumerate() {
            assert_eq!(one.part as usize, place);
            assert_eq!(about(one.part).name, one.name);
            for cell in one.cells {
                assert_eq!(
                    part_of(cell).unwrap().part,
                    one.part,
                    "{cell} is in one part"
                );
                assert!(!BASE.contains(cell), "{cell}");
            }
            assert!(!one.cells.is_empty() && !one.files.is_empty());
        }
        assert!(part_of("chat").is_none());
        assert!(VIEW_CELLS.iter().all(|view| BASE.contains(view)));
    }

    #[test]
    fn no_part_needs_itself_in_a_circle() {
        for one in &PARTS {
            assert!(one.uses.iter().all(|used| !one.needs.contains(used)));
            for &needed in one.needs {
                assert!(needed != one.part && about(needed).needs.is_empty());
            }
        }
    }

    /// Until step 5 of the decision, nothing removes a part together with another one.
    #[test]
    fn only_a_part_that_stands_alone_can_be_removed() {
        for (one, choice) in choices() {
            assert!(one.needs.is_empty(), "{}", one.name);
            assert!(PARTS.iter().all(|other| !other.needs.contains(&one.part)));
            assert!(choice.setting.starts_with("part."));
            assert!(choice.setting.len() <= MAX_SETTING_NAME);
            for text in [choice.sentence, choice.stops, choice.stays] {
                assert!(text.ends_with('.'));
            }
        }
        assert_eq!(choices().count(), 1, "only the music, until now");
    }
}
