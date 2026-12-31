//! Keeps which Wi-Fi the devices should use, see [`evolos_protocol::WifiRule`]. A rule
//! moves nothing, and nobody gets a password because of one:
//! docs/adr/0077-another-wi-fi-for-a-group.md

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    DeviceProblem, DevicesEvent, MAX_WIFI_RULES, Tag, WIFI_RULES_PER_MESSAGE, WifiName, WifiRule,
    wifi_for,
};

use crate::{
    device::Device,
    devices::{Devices, Output, failed},
};

/// As it is on the stick: the place and the name of the network.
pub type SavedRule = (Option<Tag>, String);

/// At most [`MAX_WIFI_RULES`], each place once.
#[derive(Default)]
pub struct Rules(Vec<WifiRule>);

impl Rules {
    /// What comes from the stick or from another manager can be anything.
    pub fn from_saved(saved: Vec<SavedRule>) -> Rules {
        let mut rules = Rules::default();
        for (place, network) in saved {
            let is_new = rules.0.iter().all(|rule| !is_same(&rule.place, &place));
            if is_new {
                // One that is refused is left out.
                let _ = rules.set(place, Some(WifiName(network)));
            }
        }
        rules
    }

    pub fn to_saved(&self) -> Vec<SavedRule> {
        let rules = self.0.iter();
        rules
            .map(|rule| (rule.place.clone(), rule.network.0.clone()))
            .collect()
    }

    /// Returns whether anything is different now. Without a network, the rule goes.
    fn set(
        &mut self,
        place: Option<Tag>,
        network: Option<WifiName>,
    ) -> Result<bool, DeviceProblem> {
        let is_possible = place.as_ref().is_none_or(Tag::is_valid)
            && network.as_ref().is_none_or(WifiName::is_possible);
        if !is_possible {
            return Err(DeviceProblem::NoRule);
        }
        let at = self.0.iter().position(|rule| is_same(&rule.place, &place));
        let new = network.map(|network| WifiRule { place, network });
        match (at, new) {
            (None, None) => return Ok(false),
            (Some(at), None) => drop(self.0.remove(at)),
            (Some(at), Some(new)) if self.0[at] == new => return Ok(false),
            (Some(at), Some(new)) => self.0[at] = new,
            (None, Some(_)) if self.0.len() >= MAX_WIFI_RULES => {
                return Err(DeviceProblem::TooManyRules);
            }
            (None, Some(new)) => self.0.push(new),
        }
        Ok(true)
    }

    /// The network in which this device should be.
    pub fn wanted(&self, folders: &[String], device: &Device) -> Option<&WifiName> {
        wifi_for(&self.0, folders, device.tags()).map(|rule| &rule.network)
    }

    /// All of them for the chat, also if there are none.
    pub fn show(&self) -> impl Iterator<Item = DevicesEvent> {
        let count = self.0.len().div_ceil(WIFI_RULES_PER_MESSAGE).max(1);
        (0..count).map(move |at| {
            let rules = self.0.iter().skip(at * WIFI_RULES_PER_MESSAGE);
            DevicesEvent::WifiRules {
                first: at == 0,
                rules: rules.take(WIFI_RULES_PER_MESSAGE).cloned().collect(),
                last: at + 1 == count,
            }
        })
    }
}

impl Devices {
    /// The answer to the `SetWifi` with this number. The new rules come before it.
    pub(crate) fn set_wifi(
        &mut self,
        id: u32,
        place: Option<Tag>,
        network: Option<WifiName>,
    ) -> Vec<Output> {
        let mut events = match self.wifi_rules.set(place, network) {
            Ok(true) => self.wifi_rules.show().collect(),
            Ok(false) => Vec::new(),
            Err(problem) => return failed(id, problem),
        };
        events.push(DevicesEvent::Done { id });
        events.into_iter().map(Output::Chat).collect()
    }
}

fn is_same(one: &Option<Tag>, other: &Option<Tag>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => one.is_like(other),
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Unreadable};
    use core::time::Duration;
    use evolos_device::PublicKey;
    use evolos_protocol::{DevicesRequest, MAX_NETWORK_NAME, MAX_TAG};
    use std::vec;

    fn ask(devices: &mut Devices, place: Option<Tag>, network: Option<&str>) -> Vec<Output> {
        let network = network.map(|name| WifiName(name.into()));
        let id = 7;
        let request = DevicesRequest::SetWifi { id, place, network };
        devices.handle(Input::Chat(request), Duration::ZERO)
    }

    /// The rules, if a person set them and nothing went wrong.
    fn set(devices: &mut Devices, place: &str, network: Option<&str>) -> Vec<WifiRule> {
        let mut outputs = ask(devices, Tag::read(place), network);
        assert_eq!(outputs.pop(), Some(done()));
        shown(outputs)
    }

    fn shown(outputs: Vec<Output>) -> Vec<WifiRule> {
        let parts = outputs.into_iter().filter_map(|output| match output {
            Output::Chat(DevicesEvent::WifiRules { rules, .. }) => Some(rules),
            _ => None,
        });
        parts.flatten().collect()
    }

    fn rule(place: &str, network: &str) -> WifiRule {
        WifiRule {
            place: Tag::read(place),
            network: WifiName(network.into()),
        }
    }

    fn done() -> Output {
        Output::Chat(DevicesEvent::Done { id: 7 })
    }

    #[test]
    fn what_cannot_be_a_rule_is_refused() {
        let no_tag = Tag {
            group: Some("Room".into()),
            value: String::new(),
        };
        let long = "x".repeat(33);
        for (place, network) in [
            (Some(no_tag), "Garage"),
            (None, ""),
            (Tag::read("Room: Garage"), long.as_str()),
        ] {
            let mut devices = Devices::default();
            let refused = failed(7, DeviceProblem::NoRule);
            assert_eq!(ask(&mut devices, place, Some(network)), refused);
            assert_eq!(devices.save(), Devices::default().save());
        }
    }

    #[test]
    fn a_rule_that_does_not_exist_can_go() {
        let mut devices = Devices::default();
        let place = Tag::read("Room: Garage");
        assert_eq!(ask(&mut devices, place, None), [done()]);
    }

    #[test]
    fn each_place_has_one_rule() {
        let mut devices = Devices::default();
        assert_eq!(set(&mut devices, "", Some("Home")), [rule("", "Home")]);
        set(&mut devices, "Room: Garage", Some("Garage"));
        let all = set(&mut devices, "room: garage", Some("Yard"));
        assert_eq!(all, [rule("", "Home"), rule("room: garage", "Yard")]);
        assert_eq!(
            set(&mut devices, "room: garage", Some("Yard")),
            [],
            "nothing is new"
        );
        assert_eq!(set(&mut devices, "", None), [rule("room: garage", "Yard")]);
    }

    #[test]
    fn there_is_room_for_sixteen() {
        let mut devices = Devices::default();
        for at in 0..MAX_WIFI_RULES {
            set(&mut devices, &format!("Room: {at}"), Some("Home"));
        }
        let refused = failed(7, DeviceProblem::TooManyRules);
        assert_eq!(ask(&mut devices, None, Some("Home")), refused);
        // One that is there can still change.
        let all = set(&mut devices, "Room: 3", Some("Garage"));
        assert_eq!(all.len(), MAX_WIFI_RULES);
        assert_eq!(all[3], rule("Room: 3", "Garage"));
    }

    #[test]
    fn a_new_chat_hears_of_the_rules_also_if_there_are_none() {
        let mut devices = Devices::default();
        let is_part = |output: &Output| {
            matches!(output, Output::Chat(DevicesEvent::WifiRules { first, last, .. })
                if *first && *last)
        };
        let connect = |devices: &mut Devices| devices.handle(Input::ChatConnected, Duration::ZERO);
        assert_eq!(
            connect(&mut devices)
                .iter()
                .filter(|it| is_part(it))
                .count(),
            1
        );
        for at in 0..WIFI_RULES_PER_MESSAGE + 1 {
            set(&mut devices, &format!("Room: {at}"), Some("Home"));
        }
        let outputs = connect(&mut devices);
        assert!(!outputs.iter().any(is_part), "they come in two parts");
        assert_eq!(shown(outputs).len(), WIFI_RULES_PER_MESSAGE + 1);
    }

    #[test]
    fn the_list_is_another_one_only_while_there_is_a_rule() {
        let mut devices = Devices::default();
        devices.add(PublicKey([1; 32]), "Gate", &[]).unwrap();
        let before = devices.save();
        assert_eq!(before[0], 1, "each EvolOS can read it");
        set(&mut devices, "", Some("Home"));
        set(&mut devices, "Room: Garage", Some("Garage"));
        let with_rules = devices.save();
        assert_eq!(with_rules[0], 7);
        let mut again = Devices::default();
        again.load(&with_rules).unwrap();
        assert_eq!(again.save(), with_rules);
        let all = shown(again.handle(Input::ChatConnected, Duration::ZERO));
        assert_eq!(all, [rule("", "Home"), rule("Room: Garage", "Garage")]);
        for place in ["", "Room: Garage"] {
            set(&mut again, place, None);
        }
        assert_eq!(again.save(), before);
    }

    /// With a unit, an introduction and everything else that has a version of its own.
    #[test]
    fn a_list_with_everything_keeps_its_version_without_a_rule() {
        let mut devices = Devices::default();
        devices.set_private_key([7; 32]);
        for (key, name) in [(1, "Gate"), (2, "Light")] {
            devices.add(PublicKey([key; 32]), name, &[]).unwrap();
        }
        devices.start_unit("Our home", Some([3; 16]));
        let introduction = evolos_protocol::Introduction {
            asks: PublicKey([1; 32]),
            name: "lamp".into(),
            acts: PublicKey([2; 32]),
            function: "light".into(),
        };
        let mut list = {
            let request = DevicesRequest::Updates {
                device: PublicKey([1; 32]),
                updates: evolos_protocol::Updates::Never,
            };
            devices.handle(Input::Chat(request), Duration::ZERO);
            crate::saved::SavedList::read(&devices.save()).unwrap()
        };
        list.0.introductions = vec![crate::saved::SavedIntroduction {
            asks: introduction.asks,
            name: introduction.name,
            acts: introduction.acts,
            function: introduction.function,
            state: crate::saved::SavedState::Known,
        }];
        let old = list.0.write(list.1.as_ref());
        assert_eq!(old[0], 6);
        let mut devices = Devices::default();
        devices.load(&old).unwrap();
        assert_eq!(devices.save(), old);
        set(&mut devices, "", Some("Home"));
        let new = devices.save();
        assert_eq!(new[0], 7);
        devices.load(&new).unwrap();
        assert_eq!(devices.save(), new);
        set(&mut devices, "", None);
        assert_eq!(devices.save(), old);
    }

    /// Whoever writes to the stick, or manages another EvolOS of the unit.
    #[test]
    fn rules_from_somewhere_else_can_be_anything() {
        let long = "x".repeat(MAX_NETWORK_NAME + 1);
        let place = |text: &str| Tag::read(text);
        let no_tag = Tag {
            group: None,
            value: "<b>".into(),
        };
        let mut saved = vec![
            (place("Room: Lab"), String::from("Lab")),
            (place("room: lab"), "Other".into()),
            (Some(no_tag), "Lab".into()),
            (None, String::new()),
            (None, long),
            (None, "Home\u{200b}".into()),
        ];
        assert_eq!(
            Rules::from_saved(saved.clone()).to_saved(),
            saved[..1].to_vec()
        );
        saved = (0..1000)
            .map(|at| (place(&format!("Room: {at}")), "Home".into()))
            .collect();
        let rules = Rules::from_saved(saved);
        assert_eq!(rules.to_saved().len(), MAX_WIFI_RULES);
    }

    #[test]
    fn a_damaged_list_with_rules_is_not_replaced() {
        let mut devices = Devices::default();
        let name = "x".repeat(MAX_TAG);
        for at in 0..3 {
            let place = format!("{at}{}: {name}", &name[1..]);
            set(&mut devices, &place, Some("Home"));
        }
        let data = devices.save();
        for bad in [&data[..data.len() - 1], &[data.clone(), vec![0]].concat()] {
            assert_eq!(devices.load(bad), Err(Unreadable));
            assert_eq!(devices.save(), data);
        }
        for place in 1..data.len() {
            for bits in [0x01, 0x80, 0xFF] {
                let mut broken = data.clone();
                broken[place] ^= bits;
                let mut devices = Devices::default();
                if devices.load(&broken).is_ok() {
                    let rules = shown(devices.handle(Input::ChatConnected, Duration::ZERO));
                    assert!(rules.iter().all(|rule| rule.network.is_possible()));
                }
            }
        }
    }
}
