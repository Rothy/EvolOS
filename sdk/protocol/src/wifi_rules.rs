//! Which Wi-Fi the devices should use: one for all, and another one for some groups. A
//! group is a tag, such as "Room: Garage".
//!
//! A rule only says what should be. It holds no password, it moves no device, and nobody
//! gets a password because of it. A device moves only after a person agreed to a
//! [`crate::DevicesRequest::Move`] that names it.

use alloc::string::{String, ToString};
use core::{cmp::Reverse, fmt};
use serde::{Deserialize, Serialize};

use crate::{MAX_NETWORK_NAME, Tag};

/// The one for all devices is among them.
pub const MAX_WIFI_RULES: usize = 16;
/// Most rules in one [`crate::DevicesEvent::WifiRules`]. It also has to fit into a message
/// between two computers, which has less room.
pub const WIFI_RULES_PER_MESSAGE: usize = 7;

/// The name of a network, letter for letter as its access point says it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiName(pub String);

impl WifiName {
    /// Whether a rule can have this name. What comes from another cell, from the stick or
    /// from another manager can be anything. A person agrees to what they read, so
    /// everything in it has to be visible.
    pub fn is_possible(&self) -> bool {
        let name = &self.0;
        (1..=MAX_NETWORK_NAME).contains(&name.len())
            && name.trim() == name
            && !name.contains("  ")
            && name.chars().all(can_be_seen)
    }
}

/// Not so for the letters that Unicode calls default ignorable, for those that only change
/// the picture before them, and for each space but the usual one.
fn can_be_seen(letter: char) -> bool {
    let is_hidden = matches!(
        letter,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{20e3}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{1f3fb}'..='\u{1f3ff}'
            | '\u{e0000}'..='\u{e0fff}'
    );
    letter == ' ' || !(is_hidden || letter.is_control() || letter.is_whitespace())
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for WifiName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("WifiName")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiRule {
    /// The devices with this tag, or all of them. No two rules have the same one.
    pub place: Option<Tag>,
    pub network: WifiName,
}

/// The rule that counts for a device with these tags. A group goes before all devices.
/// Of several groups, the one of the innermost folder counts, and the ones that make no
/// folder come last, in the order of the alphabet.
///
/// Whoever shows the rules and whoever moves the devices both ask here, so they never
/// say different things. `folders` is what [`crate::DevicesEvent::Folders`] says.
pub fn wifi_for<'a>(
    rules: &'a [WifiRule],
    folders: &[String],
    tags: &[Tag],
) -> Option<&'a WifiRule> {
    let counts = |rule: &&WifiRule| match &rule.place {
        Some(place) => tags.iter().any(|tag| tag.is_like(place)),
        None => true,
    };
    let order = |rule: &&WifiRule| {
        let place = rule.place.as_ref();
        let level = place.and_then(|place| folders.iter().position(|group| place.is_in(group)));
        let text = place.map(|place| place.to_string().to_lowercase());
        (place.is_none(), Reverse(level), text)
    };
    rules.iter().filter(counts).min_by_key(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DevicesEvent, DevicesRequest, MAX_TAG, link, read_tags};
    use evolos_cell::api::MAX_MESSAGE;
    use std::{format, vec, vec::Vec};

    /// "Room: Garage = Lab" is a rule for a group, and "= Home" the one for all.
    fn rules(all: &[&str]) -> Vec<WifiRule> {
        let rule = |text: &&str| {
            let (place, network) = text.split_once('=').unwrap();
            WifiRule {
                place: Tag::read(place),
                network: WifiName(network.trim().into()),
            }
        };
        all.iter().map(rule).collect()
    }

    fn wanted(rules: &[WifiRule], folders: &[&str], tags: &str) -> Option<String> {
        let folders: Vec<String> = folders.iter().map(|&one| one.into()).collect();
        let rule = wifi_for(rules, &folders, &read_tags(tags).unwrap())?;
        Some(rule.network.0.clone())
    }

    #[test]
    fn a_group_goes_before_all_devices() {
        let all = rules(&["= Home", "Room: Garage = Garage"]);
        assert_eq!(wanted(&all, &[], ""), Some("Home".into()));
        assert_eq!(wanted(&all, &[], "Room: Kitchen"), Some("Home".into()));
        assert_eq!(wanted(&all, &[], "Room: Garage"), Some("Garage".into()));
        assert_eq!(wanted(&all, &[], "room: garage"), Some("Garage".into()));
        // Another group with the same value, and a word without a group.
        assert_eq!(
            wanted(&all, &[], "Place: Garage, garage"),
            Some("Home".into())
        );
        assert_eq!(wanted(&all[1..], &[], "Room: Kitchen"), None);
        assert_eq!(wanted(&[], &[], "Room: Garage"), None);
    }

    #[test]
    fn of_several_groups_the_innermost_folder_counts() {
        let mut all = rules(&[
            "= Home",
            "Zone: 1 = Zone",
            "Room: Lab = Lab",
            "Place: Berlin = Berlin",
            "important = Safe",
        ]);
        // The order of the rules changes nothing, so it is the same on each manager.
        for _ in 0..all.len() {
            let tags = "Zone: 1, important, Room: Lab, Place: Berlin";
            let wanted = |folders| wanted(&all, folders, tags);
            assert_eq!(wanted(&["Place", "Room"]), Some("Lab".into()));
            assert_eq!(wanted(&["room", "place"]), Some("Berlin".into()));
            assert_eq!(wanted(&["Zone"]), Some("Zone".into()));
            assert_eq!(wanted(&["Floor"]), Some("Safe".into()));
            all.rotate_left(1);
        }
    }

    #[test]
    fn a_name_has_the_length_of_a_network() {
        for (length, is_possible) in [(0, false), (1, true), (32, true), (33, false)] {
            assert_eq!(WifiName("x".repeat(length)).is_possible(), is_possible);
        }
    }

    /// Else a rule from another manager could look like one that a person knows.
    #[test]
    fn everything_in_a_name_can_be_seen() {
        for name in ["Harbour", "Caf\u{e9} 2.4 GHz", "\u{5bb6}", "a-b_c.d (5)"] {
            assert!(WifiName(name.into()).is_possible(), "{name}");
        }
        for hidden in [
            '\0',
            '\t',
            '\n',
            '\u{7f}',
            '\u{85}',
            '\u{a0}',
            '\u{ad}',
            '\u{34f}',
            '\u{61c}',
            '\u{115f}',
            '\u{17b4}',
            '\u{180e}',
            '\u{2003}',
            '\u{200b}',
            '\u{200d}',
            '\u{200e}',
            '\u{200f}',
            '\u{2028}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2066}',
            '\u{206f}',
            '\u{20e3}',
            '\u{3000}',
            '\u{3164}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{fff9}',
            '\u{1f3fb}',
            '\u{1f3ff}',
            '\u{e0061}',
            '\u{e0100}',
        ] {
            for name in [format!("Har{hidden}bour"), format!("Harbour{hidden}")] {
                assert!(!WifiName(name).is_possible(), "{hidden:?}");
            }
        }
        for name in [" ", " Harbour", "Harbour ", "Har  bour"] {
            assert!(!WifiName(name.into()).is_possible(), "{name:?}");
        }
    }

    #[test]
    fn the_longest_messages_fit() {
        let part = || "x".repeat(MAX_TAG);
        let rule = WifiRule {
            place: Some(Tag {
                group: Some(part()),
                value: part(),
            }),
            network: WifiName("x".repeat(MAX_NETWORK_NAME)),
        };
        let event = DevicesEvent::WifiRules {
            first: true,
            rules: vec![rule.clone(); WIFI_RULES_PER_MESSAGE],
            last: true,
        };
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
        let request = DevicesRequest::SetWifi {
            id: u32::MAX,
            place: rule.place,
            network: Some(rule.network),
        };
        assert!(link::encode(&request).len() <= MAX_MESSAGE);
    }

    #[test]
    fn the_name_of_a_network_is_never_printed() {
        let all = rules(&["Room: Garage = Harbour"]);
        let network = Some(all[0].network.clone());
        let (id, place) = (1, None);
        let set = DevicesRequest::SetWifi { id, place, network };
        let (first, last) = (true, true);
        let told = DevicesEvent::WifiRules {
            first,
            rules: all,
            last,
        };
        for text in [format!("{set:?}"), format!("{told:?}")] {
            assert!(!text.contains("Harbour"), "{text}");
        }
    }
}
