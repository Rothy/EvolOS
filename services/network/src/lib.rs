//! Finds out how far the way into the internet works and connects other cells
//! with servers close to this PC and in the internet, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod arp;
mod check;
mod choice;
mod connections;
mod frames;
mod internet;
mod line;
mod lines;
mod mdns;
mod passed;
#[cfg(test)]
mod router;
mod search;
mod sites;
mod sockets;
mod times;
mod units;

pub use connections::Allowed;
pub use internet::is_known;
pub use lines::{LineId, Network};
pub use passed::{Passed, SmallCell};
pub use sites::Sites;

use alloc::string::String;
use core::time::Duration;
use evolos_protocol::{MAX_PROBLEM, NetworkCard, NetworkStage, NetworkState};
use smoltcp::time::Instant;

/// How long the network may take to assign an address before the user should
/// look into it.
const PATIENCE: Duration = Duration::from_secs(8);

/// Where the servers of a connection are. Each side has its own numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Home,
    /// Devices with EvolOS, also at home.
    Devices,
    /// Other managers of the unit, also at home.
    Units,
    Internet,
    /// Servers of web pages.
    Sites,
}

impl Side {
    pub const ALL: [Side; 5] = [
        Side::Home,
        Side::Devices,
        Side::Units,
        Side::Internet,
        Side::Sites,
    ];
}

pub(crate) fn instant(now: Duration) -> Instant {
    Instant::from_micros(now.as_micros() as i64)
}

/// The state while no driver says anything. `waited` tells for how long.
fn without_driver(cards: &[NetworkCard], waited: Duration) -> NetworkState {
    let card = first_card(cards);
    let stage = match card {
        None => NetworkStage::NoCard,
        Some(card) if card.has_driver && waited < PATIENCE => NetworkStage::Starting,
        Some(_) => NetworkStage::NoDriver,
    };
    without_line(stage, card, None)
}

fn without_line(
    stage: NetworkStage,
    card: Option<NetworkCard>,
    problem: Option<String>,
) -> NetworkState {
    NetworkState {
        stage,
        card,
        hardware_address: None,
        automatic: true,
        address: None,
        router: None,
        names: None,
        speed: None,
        problem,
    }
}

/// Text of a driver, made fit to show.
fn readable(text: &str) -> String {
    let mut fit = String::new();
    for letter in text.chars().filter(|letter| !letter.is_control()) {
        if fit.len() + letter.len_utf8() > MAX_PROBLEM {
            break;
        }
        fit.push(letter);
    }
    fit
}

/// The first card with a driver, or else one with a cable.
fn first_card(cards: &[NetworkCard]) -> Option<NetworkCard> {
    let with_driver = cards.iter().find(|card| card.has_driver);
    let with_cable = || cards.iter().find(|card| !card.wireless);
    with_driver
        .or_else(with_cable)
        .or_else(|| cards.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_card_is_reported() {
        let card = |device, wireless, has_driver| NetworkCard {
            vendor: 1,
            device,
            wireless,
            has_driver,
        };
        let stage = |cards: &[NetworkCard], seconds| {
            let state = without_driver(cards, Duration::from_secs(seconds));
            (state.stage, state.card.map(|card| card.device))
        };
        assert_eq!(stage(&[], 0), (NetworkStage::NoCard, None));
        let foreign = [card(1, true, false), card(2, false, false)];
        assert_eq!(stage(&foreign, 0), (NetworkStage::NoDriver, Some(2)));
        assert_eq!(stage(&foreign[..1], 0), (NetworkStage::NoDriver, Some(1)));
        let known = [card(1, false, false), card(3, false, true)];
        assert_eq!(stage(&known, 0), (NetworkStage::Starting, Some(3)));
        assert_eq!(stage(&known, 60), (NetworkStage::NoDriver, Some(3)));
    }

    #[test]
    fn the_text_of_a_driver_is_made_readable() {
        assert_eq!(readable("does not reset"), "does not reset");
        let long = "a\nb\u{1b}".repeat(1000);
        assert_eq!(readable(&long), "ab".repeat(MAX_PROBLEM / 2));
        assert_eq!(readable(&"\u{1F600}".repeat(1000)).len(), MAX_PROBLEM);
    }
}
