//! Leads from a device that has just been paired to what a person does with it next.

use alloc::string::String;
use core::time::Duration;
use evolos_automation_view::{First, Runs};
use evolos_device::PublicKey;
use evolos_devices_view::Action as Change;
use evolos_protocol::{DeskState, KeysState};
use evolos_setup::key_of;

use super::{Stage, Way, words};
use crate::app::{Action, App, View};

/// A sensor sends its first value within seconds after it is in the Wi-Fi.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long a device may take to answer over the network.
pub(super) const REACHED_WITHIN: Duration = Duration::from_secs(30);
/// All values of a device come at about the same time, and one of them can have a question.
const OTHER_VALUES: Duration = Duration::from_secs(3);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Waiting {
    pub device: PublicKey,
    since: Duration,
    /// It only got its Wi-Fi back, so nobody waits for a value.
    pub is_known: bool,
    /// Its first value comes to this computer, because Automation runs here.
    pub has_value: bool,
    /// The first value, and when it came.
    first: Option<Duration>,
    /// It says that it is in the Wi-Fi, but does not answer there.
    pub is_unreached: bool,
    pub is_late: bool,
    /// Somebody pulled the cable, and it was not reached since then.
    pub is_unplugged: bool,
}

impl Waiting {
    fn new(device: PublicKey, since: Duration, is_known: bool) -> Self {
        Waiting {
            device,
            since,
            is_known,
            has_value: !is_known,
            first: None,
            is_unreached: false,
            is_late: false,
            is_unplugged: false,
        }
    }

    /// A device of the list that has had its time to answer.
    pub fn unreached(device: PublicKey, now: Duration) -> Self {
        let since = now.saturating_sub(REACHED_WITHIN);
        Waiting {
            is_unreached: true,
            ..Waiting::new(device, since, true)
        }
    }

    pub fn key(&self) -> String {
        let news = (self.is_unreached, self.is_late, self.is_unplugged);
        let kind = (self.is_known, self.has_value);
        alloc::format!("{:x}", key_of(&(self.device, kind, news)))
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
        let (port, is_hidden, tag) = (card.port, card.is_hidden, card.tag.clone());
        self.devices.note_paired(port, device);
        if let Some(tag) = tag.filter(|_| !is_known) {
            self.devices.give_tag(device, tag);
        }
        if !self.arriving.done.contains(&port) {
            self.arriving.done.push(port);
        }
        self.hint = None;
        if has_page && !is_known {
            if !is_hidden {
                return self.show_page_of(device);
            }
            // It does nothing before a person has looked at its page.
            let hint = words::has_page(&self.called(device));
            self.drop_card();
            self.hint = Some((hint, false));
            return;
        }
        let waiting = Waiting::new(device, self.now, is_known);
        self.go(Stage::Waiting(waiting), String::new());
        self.follow_arrival();
    }

    /// The list paired what is at the port of its dialog, so no card asks about it again.
    pub(super) fn is_paired_in_the_list(&mut self, id: u32) {
        let Some(port) = self.devices.port_of_pairing(id) else {
            return;
        };
        self.arriving.talks.retain(|talk| talk.met.port != port);
        if !self.arriving.done.contains(&port) {
            self.arriving.done.push(port);
        }
    }

    /// The device of the card is at this port now, perhaps after it was at another one.
    pub(super) fn has_power_again(&mut self, port: u32, device: PublicKey) {
        if let Some(card) = &mut self.arriving.card
            && let Stage::Waiting(waiting) = &mut card.stage
            && waiting.device == device
        {
            waiting.is_unplugged = false;
            card.port = port;
            if !self.arriving.done.contains(&port) {
                self.arriving.done.push(port);
            }
        }
    }

    /// Whether the device of the card is at the cable, so that it can get another Wi-Fi.
    pub(super) fn is_at_the_cable(&self, device: PublicKey) -> bool {
        let card = self.arriving.card.as_ref();
        let met = card.and_then(|card| self.arriving.met(card.port));
        met.is_some_and(|met| met.known == Some(device))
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
            _ => self.close_if_reached(),
        }
    }

    fn follow_paired(&mut self, mut waiting: Waiting) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        let (is_hidden, old) = (card.is_hidden, waiting.clone());
        let is_connected = self.devices.is_connected(waiting.device);
        let waited = self.now.saturating_sub(waiting.since);
        // Without the list, nobody here can say whether it is reached.
        let can_tell = self.has_list() || old.is_unreached;
        let is_over = !can_tell && self.devices.desk() != DeskState::Asking;
        waiting.is_unreached = !is_connected && waited >= REACHED_WITHIN && can_tell;
        waiting.has_value = !waiting.is_known && !matches!(self.runs(), Runs::Elsewhere { .. });
        waiting.is_unplugged &= !is_connected;
        let Some(name) = self.devices.name_of(waiting.device).map(String::from) else {
            // The list says it in a moment.
            return;
        };
        if !waiting.has_value {
            if is_connected || is_over {
                let hint = match (waiting.is_known, self.is_password_unsaved()) {
                    (true, _) => words::is_back(&name),
                    (false, false) => words::is_ready(&name),
                    (false, true) => [&words::is_ready(&name), words::NOT_SAVED].join(" "),
                };
                self.hint = Some((hint, false));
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
                    self.act(Action::OpenThings);
                    self.automation.show_first(&thing);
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
        if is_hidden && (waiting.is_late || waiting.is_unreached && !waiting.has_value) {
            let hint = match (waiting.is_unplugged, waiting.is_late) {
                (true, _) => words::has_no_power(&name),
                (false, true) => words::is_late(&name),
                (false, false) => words::is_away(&name, self.devices.keeps_list()),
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
        let rest = match self.arriving.card.as_ref().map(|card| &card.stage) {
            Some(Stage::Letting { until, .. }) => Some(until.saturating_sub(self.now)),
            Some(Stage::Waiting(waiting)) => waiting.rest(self.now),
            Some(_) | None => None,
        };
        // Then a device of the list should have been reached.
        let waiting = self.arriving.talks.iter().filter(|talk| {
            let is_done = self.arriving.done.contains(&talk.met.port);
            talk.met.known.is_some() && !is_done && talk.until > self.now
        });
        let untils = waiting.map(|talk| talk.until - self.now);
        untils.chain(rest).min()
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
