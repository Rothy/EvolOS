//! Finds out how far the way into the internet works and connects other cells
//! with servers close to this PC and in the internet, without the hardware.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod arp;
mod check;
mod connections;
mod frames;
mod internet;
mod line;
mod mdns;
#[cfg(test)]
mod router;
mod search;
mod sites;
mod sockets;
mod times;
mod units;

pub use connections::Allowed;
pub use internet::is_known;
pub use line::Line;
pub use sites::Sites;

use alloc::string::String;
use core::time::Duration;
use evolos_protocol::{NetworkCard, NetworkStage, NetworkState};
use smoltcp::time::Instant;

const LONGEST_PROBLEM: usize = 80;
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

/// The state while no driver works. `waited` tells for how long, `problem` what
/// the last driver said.
pub fn without_driver(
    cards: &[NetworkCard],
    waited: Duration,
    problem: Option<&str>,
) -> NetworkState {
    let card = card_in_use(cards);
    let may_start = waited < PATIENCE && problem.is_none();
    let stage = match card {
        None => NetworkStage::NoCard,
        Some(card) if card.has_driver && may_start => NetworkStage::Starting,
        Some(_) => NetworkStage::NoDriver,
    };
    NetworkState {
        stage,
        card,
        hardware_address: None,
        automatic: true,
        address: None,
        router: None,
        names: None,
        problem: problem.map(readable),
    }
}

/// Text of a driver, made fit to show.
fn readable(text: &str) -> String {
    let letters = text.chars().filter(|letter| !letter.is_control());
    letters.take(LONGEST_PROBLEM).collect()
}

/// The first card with a driver, or else one with a cable.
pub fn card_in_use(cards: &[NetworkCard]) -> Option<NetworkCard> {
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
            let state = without_driver(cards, Duration::from_secs(seconds), None);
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
    fn a_driver_that_gives_up_is_reported_at_once() {
        let card = NetworkCard {
            vendor: 1,
            device: 3,
            wireless: false,
            has_driver: true,
        };
        let state = without_driver(&[card], Duration::ZERO, Some("does not reset"));
        assert_eq!(state.stage, NetworkStage::NoDriver);
        assert_eq!(state.problem.as_deref(), Some("does not reset"));
        let long = "a\nb\u{1b}".repeat(1000);
        let state = without_driver(&[card], Duration::ZERO, Some(&long));
        assert_eq!(state.problem, Some("ab".repeat(LONGEST_PROBLEM / 2)));
    }
}
