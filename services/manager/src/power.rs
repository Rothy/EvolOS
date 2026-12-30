//! The PC restarts or switches off. Some devices need a moment before that, and so does
//! the password of the Wi-Fi if the restart was ordered from far away.

use evolos_cell::{api::PowerAction, log, now};
use evolos_manager::{manifest::CELLS, restart::Step};
use evolos_protocol::FromManager;

use crate::{LONGEST_REST, Manager};

impl Manager {
    /// Nothing new may begin any more.
    pub fn is_ending(&self) -> bool {
        self.switching_off.is_some() || self.from_afar.is_waiting()
    }

    /// A manager of the unit wants it. The devices hear of it only afterwards, because
    /// the password goes to one of them.
    pub fn restart_from_afar(&mut self) {
        if self.is_ending() {
            return;
        }
        if self.from_afar.order(now()) == Step::Restart {
            return self.switch_off(PowerAction::Reboot);
        }
        let wifi = CELLS.iter().position(|cell| cell.name == "wifi");
        if wifi.is_none_or(|index| self.tell(index, FromManager::KeepWifi).is_err()) {
            self.wifi_kept();
        }
    }

    /// Or it cannot be kept, which changes nothing about the restart.
    pub fn wifi_kept(&mut self) {
        if self.from_afar.go_on() {
            self.switch_off(PowerAction::Reboot);
        }
    }

    /// The first order counts.
    pub fn switch_off(&mut self, action: PowerAction) {
        if self.is_ending() {
            return;
        }
        self.switching_off = Some((action, now() + LONGEST_REST));
        for index in 0..CELLS.len() {
            if self.cells[index].needs_notice {
                let _ = self.tell(index, FromManager::SwitchOff);
            }
        }
    }

    pub fn switch_off_if_ready(&mut self) {
        if self.from_afar.is_late(now()) {
            log!("restarts without waiting for the Wi-Fi");
            self.switch_off(PowerAction::Reboot);
        }
        let mut cells = self.cells.iter();
        let is_busy = cells.any(|cell| cell.needs_notice && cell.handle.is_some());
        let is_ready = |end| !is_busy || now() >= end;
        let Some((action, _)) = self.switching_off.take_if(|(_, end)| is_ready(*end)) else {
            return;
        };
        if let Err(error) = self.power.power(action) {
            log!("cannot switch off: {error:?}");
        }
    }
}
