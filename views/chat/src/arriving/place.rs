//! Whether a device that is in the list is also where EvolOS reaches it. Then nobody has
//! to do anything.

use alloc::string::String;
use evolos_device::Link;
use evolos_protocol::DeskState;

use super::{Stage, after::REACHED_WITHIN, words};
use crate::app::App;

pub(super) enum Place {
    /// It needs nobody, at least for now.
    Fine,
    /// It says that it is in this Wi-Fi, but EvolOS does not reach it there.
    Unreached(String),
    /// It is new, or it has lost its Wi-Fi.
    Missing,
}

impl App {
    pub(super) fn place_of(&mut self, port: u32) -> Place {
        let (now, has_network, has_list) = (self.now, self.has_network(), self.has_list());
        let mut talks = self.arriving.talks.iter_mut();
        let Some(talk) = talks.find(|talk| talk.met.port == port) else {
            return Place::Missing;
        };
        let Some(key) = talk.met.known else {
            return Place::Missing;
        };
        if !has_network {
            // It is not the fault of the device.
            talk.until = now + REACHED_WITHIN;
        }
        let has_waited = now >= talk.until;
        let is_connected = self.devices.is_connected(key);
        match &talk.met.network.link {
            Link::Connected { .. } if is_connected && has_waited => {
                if !self.arriving.done.contains(&port) {
                    self.arriving.done.push(port);
                }
            }
            Link::Connected { name, .. } if has_waited && has_list => {
                return Place::Unreached(name.as_str().into());
            }
            Link::Connected { .. } => {}
            // The list can be right, or it has not noticed yet.
            _ if is_connected => {}
            _ => return Place::Missing,
        }
        if !talk.is_told
            && let Some(name) = self.devices.name_of(key)
        {
            talk.is_told = true;
            self.hint = Some((words::in_the_list(name), false));
        }
        Place::Fine
    }

    /// Whether this computer knows how the devices are, and can add a new one. Either it
    /// keeps the list, or the one that does answers.
    pub(super) fn has_list(&self) -> bool {
        match self.devices.desk() {
            DeskState::Here => self.devices.keeps_list(),
            desk => desk == DeskState::Open,
        }
    }

    /// Whether this PC has an address. As long as nobody says anything about it, it has.
    fn has_network(&self) -> bool {
        let lines = &self.setup.network;
        lines.is_empty() || lines.iter().any(|line| line.address.is_some())
    }

    /// Closes a card that asks for a Wi-Fi as soon as EvolOS reaches the device.
    pub(super) fn close_if_reached(&mut self) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        let asks = matches!(
            card.stage,
            Stage::Offer | Stage::Choose | Stage::Unlock | Stage::Type | Stage::Failed
        );
        let known = self.arriving.met(card.port).and_then(|met| met.known);
        let Some(key) = known.filter(|key| asks && self.devices.is_connected(*key)) else {
            return;
        };
        let hint = self.devices.name_of(key).map(words::is_back);
        let port = card.port;
        let mut talks = self.arriving.talks.iter_mut();
        if let Some(talk) = talks.find(|talk| talk.met.port == port) {
            talk.is_told = true;
        }
        self.replaces_card();
        self.drop_card();
        self.hint = hint.map(|hint| (hint, false));
    }
}
