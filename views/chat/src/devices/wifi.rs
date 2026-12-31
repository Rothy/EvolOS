//! What the page "Wi-Fi" of the devices needs from this program: the names of the networks,
//! the way to the keys, and time to read before a click counts.
//! See docs/adr/0077-another-wi-fi-for-a-group.md

use evolos_devices_view::{Action as Change, KeysWish};
use evolos_protocol::{Key, KeysRequest, keys};
use evolos_setup::Effect as Request;

use crate::{
    app::{App, Effect, View},
    card::Seen,
};

#[derive(Default)]
pub(crate) struct WifiOfDevices {
    /// The number of the last wish to let devices have a network.
    letting: Option<u32>,
    /// The dialog that was drawn last, and since when a person can have seen it.
    dialog: Option<u64>,
    seen: Seen,
}

/// The keys.
impl App {
    /// The page knows the same networks as the card for a new device.
    pub(crate) fn tell_page_of_networks(&mut self) {
        let writes = self.devices.writes_secret();
        let before = self.devices.wifi_question();
        self.devices.set_networks(self.networks_for_devices());
        if writes && self.devices.wifi_question() != before {
            // The keys were opened somewhere else, while somebody still writes here.
            self.notice_later();
        }
    }

    /// Carries out what a person decided on the page.
    pub(crate) fn ask_keys_for_page(&mut self) {
        match self.devices.take_keys_wish() {
            Some(KeysWish::Open(passphrase)) if self.setup.keys.can_try() => {
                self.setup.try_passphrase(passphrase);
            }
            Some(KeysWish::Let { network, password }) => {
                let id = self.next_order();
                let request = KeysRequest::LetDevices {
                    id,
                    name: network.0,
                    password,
                };
                self.effects.push(Effect::Setup(Request::Keys(request)));
                self.wifi_of_devices.letting = Some(id);
            }
            Some(KeysWish::Open(_)) | None => {}
        }
    }

    /// Returns whether the answer was for the page.
    pub(crate) fn is_let_for_page(&mut self, id: u32, is_let: bool) -> bool {
        let letting = &mut self.wifi_of_devices.letting;
        let is_mine = letting.take_if(|one| *one == id).is_some();
        if is_mine {
            self.devices.network_is_let(is_let);
        }
        is_mine
    }

    pub(crate) fn page_lost_keys(&mut self) {
        self.wifi_of_devices.letting = None;
        self.devices.keys_lost();
        self.tell_page_of_networks();
    }

    /// The service is gone, and with it the dialog in which somebody may still write.
    pub(crate) fn page_may_close(&mut self) {
        if self.view == View::Devices && self.devices.writes_secret() {
            self.notice_later();
        }
    }
}

/// Only what a person has read can be agreed to, as with the cards that open by themselves.
impl App {
    pub(crate) fn wifi_dialog_is_drawn(&mut self) {
        if self.only_looks() {
            return;
        }
        let dialog = self.devices.wifi_question();
        let state = &mut self.wifi_of_devices;
        if state.dialog != dialog {
            (state.dialog, state.seen) = (dialog, Seen::No);
        }
        if let Seen::No = state.seen {
            state.seen = Seen::Drawn;
        }
    }

    pub(crate) fn wifi_dialog_is_shown(&mut self) {
        if let Seen::Drawn = self.wifi_of_devices.seen {
            self.wifi_of_devices.seen = Seen::Since(self.now);
        }
    }

    pub(crate) fn wifi_dialog_is_hidden(&mut self) {
        self.wifi_of_devices.seen = Seen::No;
    }

    /// Whether a click or a key now cannot have been meant for the open dialog.
    pub(crate) fn is_wifi_dialog_new(&self) -> bool {
        let dialog = self.devices.wifi_question();
        if self.view != View::Devices || dialog.is_none() || self.is_from_afar() {
            return false;
        }
        let state = &self.wifi_of_devices;
        state.dialog != dialog || !self.was_read(state.seen)
    }

    pub(crate) fn is_too_early_for(&self, change: Change) -> bool {
        !matches!(change, Change::Write(_)) && self.is_wifi_dialog_new()
    }

    /// Else a key for what was there before leads to the button that agrees.
    pub(crate) fn moves_too_early(&self, key: Key) -> bool {
        const MOVES: [u8; 5] = [keys::TAB, keys::LEFT, keys::RIGHT, keys::UP, keys::DOWN];
        MOVES.contains(&key.usage) && self.is_wifi_dialog_new()
    }
}

#[cfg(test)]
mod steps_tests;
#[cfg(test)]
mod tests;
