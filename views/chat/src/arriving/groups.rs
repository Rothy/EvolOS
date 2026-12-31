//! The groups with a Wi-Fi of their own, on the card for a new device. One choice gives it
//! the tag and the Wi-Fi together.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::Tag;

use super::{Stage, Way, words::plain};
use crate::app::App;

impl App {
    /// Those of which devices can use the Wi-Fi, while the card asks which one. A device of
    /// the list keeps its tags.
    pub(crate) fn groups_on_card(&self) -> Vec<(Tag, String)> {
        let card = self.arriving.card.as_ref();
        let card = card.filter(|card| card.stage == Stage::Choose);
        let met = card.and_then(|card| self.arriving.met(card.port));
        if met.is_none_or(|met| met.known.is_some()) {
            return Vec::new();
        }
        let usable = self.around().usable();
        let is_usable = |name: &str| usable.iter().any(|one| one.name == name);
        let groups = self.devices.wifi_of_groups();
        let groups = groups.filter(|(_, network)| is_usable(network));
        groups
            .map(|(tag, network)| (tag.clone(), network.into()))
            .collect()
    }

    pub(super) fn groups_in_words(&self) -> Vec<(String, String)> {
        let groups = self.groups_on_card().into_iter();
        let in_words = groups.map(|(tag, network)| {
            let detail = format!("It gets this tag and the Wi-Fi \"{}\".", plain(&network));
            (tag.to_string(), detail)
        });
        in_words.collect()
    }

    pub(super) fn choose_group(&mut self, place: usize) {
        let Some((tag, name)) = self.groups_on_card().into_iter().nth(place) else {
            return;
        };
        let usable = self.around().usable().into_iter();
        let is_open = usable.filter(|one| one.name == name).any(|one| one.is_open);
        if let Some(card) = &mut self.arriving.card {
            let way = if is_open { Way::Open } else { Way::Known };
            card.way = Some(way(name));
            card.is_chosen = true;
            card.tag = Some(tag);
            self.go(Stage::Offer, String::new());
        }
    }

    /// The rules are other ones. `groups` stood on the card before.
    pub(crate) fn note_rules(&mut self, groups: &[(Tag, String)]) {
        self.propose_again();
        if let Some(port) = self.arriving.later.take() {
            self.arriving.done.retain(|&one| one != port);
        }
        if self.groups_on_card() != groups {
            // Another group can be below the finger now.
            self.card_says_something_else(self.focus_of_arrival());
        }
    }
}
