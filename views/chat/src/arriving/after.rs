//! Leads from a device that has just been paired to what a person does with it next.

use alloc::string::String;
use core::time::Duration;
use evolos_automation_view::First;
use evolos_device::PublicKey;
use evolos_devices_view::Action as Change;
use evolos_protocol::KeysState;
use evolos_setup::key_of;

use super::{Stage, Way, words};
use crate::app::{App, View};

/// A sensor sends its first value within seconds after it is in the Wi-Fi.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long a device may take to answer over the network.
const REACHED_WITHIN: Duration = Duration::from_secs(30);
/// All values of a device come at about the same time, and one of them can have a question.
const OTHER_VALUES: Duration = Duration::from_secs(3);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Waiting {
    pub device: PublicKey,
    since: Duration,
    /// It only got its Wi-Fi back, so nobody waits for a value.
    pub is_known: bool,
    /// The first value, and when it came.
    first: Option<Duration>,
    /// It says that it is in the Wi-Fi, but does not answer there.
    pub is_unreached: bool,
    pub is_late: bool,
}

impl Waiting {
    pub fn key(&self) -> String {
        let flags = (self.device, self.is_known, self.is_unreached, self.is_late);
        alloc::format!("{:x}", key_of(&flags))
    }

    /// When it says something else, if nothing happens until then.
    fn rest(&self, now: Duration) -> Option<Duration> {
        let ends = [
            Some(self.since + REACHED_WITHIN),
            Some(self.since + PATIENCE),
            self.first.map(|first| first + OTHER_VALUES),
        ];
        let ends = ends.into_iter().flatten().filter(|&end| end > now);
        ends.min().map(|end| end - now)
    }
}

impl App {
    /// The device says that it is in the list now.
    pub(super) fn is_paired(&mut self, device: PublicKey) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        let met = self.arriving.met(card.port);
        let is_known = met.is_some_and(|met| met.known.is_some());
        // Its page asks about outputs, and is the place to say what is connected.
        let has_page = met.is_none_or(|met| met.steers || met.measures.is_empty());
        let (port, is_hidden) = (card.port, card.is_hidden);
        self.devices.note_paired(port, device);
        if !self.arriving.done.contains(&port) {
            self.arriving.done.push(port);
        }
        self.hint = None;
        if has_page && !is_known && !is_hidden {
            return self.show_page_of(device);
        }
        let waiting = Waiting {
            device,
            since: self.now,
            is_known,
            first: None,
            is_unreached: false,
            is_late: false,
        };
        self.go(Stage::Waiting(waiting), String::new());
        self.follow_arrival();
    }

    pub(super) fn forget_removed(&mut self, device: PublicKey) {
        let card = self.arriving.card.as_ref();
        let is_it = card.is_some_and(|card| match &card.stage {
            Stage::Waiting(waiting) => waiting.device == device,
            Stage::Works { device: one, .. } => *one == device,
            _ => false,
        });
        if is_it {
            self.drop_card();
        }
    }

    /// Looks whether the card has something new to say.
    pub(crate) fn follow_arrival(&mut self) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        match card.stage.clone() {
            Stage::Letting { until, .. } if self.now >= until => {
                self.go(Stage::Failed, words::KEYS_ARE_SILENT.into());
            }
            Stage::Waiting(waiting) => self.follow_paired(waiting),
            _ => {}
        }
    }

    fn follow_paired(&mut self, mut waiting: Waiting) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        let (is_hidden, old) = (card.is_hidden, waiting.clone());
        let is_connected = self.devices.is_connected(waiting.device);
        let waited = self.now.saturating_sub(waiting.since);
        waiting.is_unreached = !is_connected && waited >= REACHED_WITHIN;
        let Some(name) = self.devices.name_of(waiting.device).map(String::from) else {
            // The list says it in a moment.
            return;
        };
        if waiting.is_known {
            if is_connected {
                self.hint = Some((words::is_back(&name), false));
                return self.drop_card();
            }
        } else {
            match self.automation.first_of(&name) {
                Some(_) if is_hidden => {
                    self.hint = Some((words::is_ready(&name), false));
                    return self.drop_card();
                }
                Some(First::Asked(thing)) => {
                    let hint = self.is_password_unsaved();
                    self.drop_card();
                    self.automation.show_first(&thing);
                    self.show(View::Automation);
                    self.hint = hint.then(|| (words::NOT_SAVED.into(), false));
                    return;
                }
                Some(First::Measured(value)) => {
                    let first = *waiting.first.get_or_insert(self.now);
                    if self.now.saturating_sub(first) >= OTHER_VALUES {
                        let device = waiting.device;
                        return self.go(Stage::Works { device, value }, String::new());
                    }
                }
                None => waiting.first = None,
            }
            waiting.is_late = waited >= PATIENCE;
        }
        if is_hidden && (waiting.is_late || waiting.is_unreached && waiting.is_known) {
            let hint = if waiting.is_late {
                words::is_late(&name)
            } else {
                words::is_away(&name)
            };
            self.hint = Some((hint, true));
            return self.drop_card();
        }
        let says_same = old.key() == waiting.key();
        if says_same {
            if let Some(card) = &mut self.arriving.card {
                card.stage = Stage::Waiting(waiting);
            }
        } else {
            self.go(Stage::Waiting(waiting), String::new());
        }
    }

    pub(crate) fn rest_of_arrival(&self) -> Option<Duration> {
        match &self.arriving.card.as_ref()?.stage {
            Stage::Letting { until, .. } => Some(until.saturating_sub(self.now)),
            Stage::Waiting(waiting) => waiting.rest(self.now),
            _ => None,
        }
    }

    /// Whether the keys have a password that is gone when the PC is off.
    pub(super) fn is_password_unsaved(&self) -> bool {
        let card = self.arriving.card.as_ref();
        let is_from_keys = card.is_some_and(|card| matches!(card.way, Some(Way::Known(_))));
        is_from_keys && self.setup.keys.state == KeysState::NoFile
    }

    pub(super) fn show_arrived(&mut self) {
        let device = match self.arriving.card.as_ref().map(|card| &card.stage) {
            Some(Stage::Waiting(waiting)) => waiting.device,
            Some(Stage::Works { device, .. }) => *device,
            _ => return,
        };
        self.show_page_of(device);
    }

    fn show_page_of(&mut self, device: PublicKey) {
        self.drop_card();
        self.show(View::Devices);
        self.devices.act(Change::Back);
        self.devices.act(Change::Open(device));
    }
}
