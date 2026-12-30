//! Which Wi-Fi the devices should use, see [`evolos_protocol::WifiRule`]. This EvolOS keeps
//! no rules yet, so it says that there is no room for one.

use alloc::vec::Vec;
use evolos_protocol::{DeviceProblem, DevicesEvent, Tag, WifiName};

use crate::devices::{Output, failed};

/// The answer to the `SetWifi` with this number.
pub(crate) fn set(id: u32, place: Option<&Tag>, network: Option<&WifiName>) -> Vec<Output> {
    let is_rule = place.is_none_or(Tag::is_valid) && network.is_none_or(WifiName::is_possible);
    if !is_rule {
        return failed(id, DeviceProblem::NoRule);
    }
    match network {
        Some(_) => failed(id, DeviceProblem::TooManyRules),
        None => Vec::from([Output::Chat(DevicesEvent::Done { id })]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Devices, Input};
    use core::time::Duration;
    use evolos_protocol::DevicesRequest;
    use std::string::String;

    /// What the chat hears after this wish.
    fn answers(place: Option<Tag>, network: Option<&str>) -> Vec<Output> {
        let network = network.map(|name| WifiName(name.into()));
        let id = 7;
        let request = DevicesRequest::SetWifi { id, place, network };
        Devices::default().handle(Input::Chat(request), Duration::ZERO)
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
            let refused = failed(7, DeviceProblem::NoRule);
            assert_eq!(answers(place, Some(network)), refused);
        }
    }

    #[test]
    fn a_rule_that_does_not_exist_can_go() {
        let done = Output::Chat(DevicesEvent::Done { id: 7 });
        assert_eq!(answers(Tag::read("Room: Garage"), None), [done]);
    }
}
