//! The page "Wi-Fi" of the devices: which Wi-Fi all of them use, which one a group uses
//! instead, and how far a move is. A rule moves nothing and holds no password.
//! See docs/adr/0077-another-wi-fi-for-a-group.md

mod agree;
#[cfg(test)]
mod agree_tests;
mod dialogs;
mod flow;
#[cfg(test)]
mod flow_tests;
mod jobs;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod truth_tests;
mod view;
mod words;

use alloc::{string::String, vec::Vec};
use core::{mem::take, time::Duration};
use evolos_device::{PublicKey, Right};
use evolos_protocol::{
    DeskState, DeviceKind, DevicesEvent, DevicesRequest, MAX_TAGS, MAX_WIFI_RULES, MoveEnd,
    MoveState, MoveStep, Moving, Tag, WifiName, WifiRule, add_tag, can_change_wifi, wifi_for,
};
use evolos_setup::key_of;

use crate::{
    Action, Devices, Show,
    folders::Label,
    state::{Device, Question},
};
pub(crate) use flow::Step;
use flow::Wanted;
pub use flow::{KeysWish, Networks};

/// What a person can do on the page and in its dialogs. A rule is named by its group, and
/// the one for all devices has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Opens the page.
    Open,
    /// Opens the choice of a group that gets a Wi-Fi of its own.
    AskGroup,
    /// Chooses this group.
    Group(Label),
    /// Asks for another Wi-Fi.
    Change(Option<Label>),
    /// Asks whether this rule should go.
    Remove(Option<Label>),
    /// Asks whether the devices that are not in their Wi-Fi should move there.
    Move(Option<Label>),
    /// The same, with a password that the person types again.
    Retype(Option<Label>),
    /// Moves no other device.
    Stop,
    /// Shows in the list which devices are in the Wi-Fi of the rule, or which are not.
    Filter(Option<Label>, bool),
    /// Shows all devices in the list again.
    EndFilter,
    /// Chooses one of the networks that the keys have.
    Choose(usize),
    /// Asks for a network that the keys do not have.
    Type,
    /// Asks for the passphrase of the keys.
    Unlock,
}

/// How a device stands to the Wi-Fi of its rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stand {
    There,
    /// It was there when it said so last, and EvolOS does not reach it now.
    Silent,
    /// It is in another one, and can move.
    Elsewhere,
    /// Nobody knows yet where it is.
    Unheard,
    /// Its firmware is too old to change the Wi-Fi over the network.
    Old,
    /// The same, and EvolOS does not reach it now. So nobody can install newer firmware, and
    /// the cable helps.
    Stranded,
    /// EvolOS may not see where it is.
    Blind,
}

/// A rule with the devices for which it counts.
pub(crate) struct Row<'a> {
    pub rule: &'a WifiRule,
    pub label: Option<Label>,
    pub devices: Vec<(&'a Device, Stand)>,
    /// How the last move to this network ended, and how many devices it had. `None` if
    /// each device had its turn.
    pub ended: Option<(MoveEnd, u16)>,
}

impl<'a> Row<'a> {
    pub fn count(&self, wanted: Stand) -> usize {
        let stands = self.devices.iter();
        stands.filter(|(_, stand)| *stand == wanted).count()
    }

    /// Those that a move would name. As long as nobody is known to be elsewhere and no move
    /// ended early, there is nothing to do: right after the start, nobody has heard from
    /// anyone.
    pub fn missing(&self) -> Vec<&'a Device> {
        let is_missing = |(device, stand): &&(&Device, Stand)| {
            matches!(stand, Stand::Elsewhere | Stand::Unheard) && !device.is_moving()
        };
        let has_elsewhere =
            |(device, stand): &(&Device, Stand)| *stand == Stand::Elsewhere && !device.is_moving();
        if self.ended.is_none() && !self.devices.iter().any(has_elsewhere) {
            return Vec::new();
        }
        let missing = self.devices.iter().filter(is_missing);
        missing.map(|(device, _)| *device).collect()
    }
}

/// Which devices the list shows.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Filter {
    place: Option<Tag>,
    network: WifiName,
    is_there: bool,
}

/// How fast a move is.
struct Pace {
    since: Duration,
    first: u16,
    /// When another device was there, and how many are there since then.
    last: (Duration, u16),
}

#[derive(Default)]
pub(crate) struct Wifi {
    /// `None` until the service has said them.
    pub rules: Option<Vec<WifiRule>>,
    /// The parts that arrived, until all are there.
    coming: Vec<WifiRule>,
    pub moving: Option<Moving>,
    /// It still ran when the computer that said so was lost.
    is_move_old: bool,
    pace: Option<Pace>,
    pub is_open: bool,
    pub filter: Option<Filter>,
    /// What the open dialog is about.
    wanted: Option<Wanted>,
    pub networks: Networks,
    /// What only the program around this view can do.
    wish: Option<KeysWish>,
    /// Says that a manager was removed and has the passwords. Empty if there is nothing
    /// to say.
    pub still_known: String,
}

impl Wifi {
    /// The service is gone, and the next one says everything again.
    pub fn lost(&mut self) {
        self.rules = None;
        self.coming.clear();
        (self.moving, self.pace, self.filter) = (None, None, None);
    }

    pub fn rules(&self) -> &[WifiRule] {
        self.rules.as_deref().unwrap_or_default()
    }

    /// Nobody says any more how far a move is, or where the devices are.
    pub fn forget_moves(&mut self) {
        (self.moving, self.pace, self.filter) = (None, None, None);
    }

    /// Whoever has the devices next says how far a move is, but not that there is none.
    pub fn check_move(&mut self, state: DeskState) {
        match state {
            DeskState::Asking => self.is_move_old = self.runs().is_some(),
            _ if self.is_move_old || (state == DeskState::Here && self.runs().is_some()) => {
                (self.moving, self.pace, self.is_move_old) = (None, None, false);
            }
            _ => {}
        }
    }

    /// The move that goes on now.
    pub fn runs(&self) -> Option<&Moving> {
        let moving = self.moving.as_ref();
        moving.filter(|moving| !matches!(moving.step, MoveStep::Over(_)))
    }
}

/// The group of a rule is written in many ways, but it is one.
fn is_same(one: Option<&Tag>, other: Option<&Tag>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => one.is_like(other),
        (None, None) => true,
        _ => false,
    }
}

impl Device {
    pub fn network(&self) -> Option<&WifiName> {
        self.wifi.as_ref()?.has.as_ref()
    }

    pub fn move_state(&self) -> &MoveState {
        const STILL: &MoveState = &MoveState::Still;
        self.wifi.as_ref().map_or(STILL, |wifi| &wifi.state)
    }

    /// Whether a move that goes on has it already.
    fn is_moving(&self) -> bool {
        matches!(self.move_state(), MoveState::Waits | MoveState::Tries)
    }

    /// Computers do not get their Wi-Fi from here.
    pub(crate) fn has_rule(&self) -> bool {
        self.info.kind == DeviceKind::Embedded
    }

    fn stand(&self, network: &WifiName) -> Stand {
        let firmware = &self.info.firmware;
        match self.network() {
            Some(has) if has == network && self.info.is_connected => Stand::There,
            Some(has) if has == network => Stand::Silent,
            _ if !firmware.is_empty() && !can_change_wifi(firmware) => {
                match self.info.is_connected {
                    true => Stand::Old,
                    false => Stand::Stranded,
                }
            }
            _ if !self.info.rights.has(Right::Observe) => Stand::Blind,
            Some(_) => Stand::Elsewhere,
            None => Stand::Unheard,
        }
    }
}

/// What the service says.
impl Devices {
    pub(crate) fn wifi_event(&mut self, event: DevicesEvent) {
        match event {
            DevicesEvent::WifiRules { first, rules, last } => {
                let coming = &mut self.wifi.coming;
                if first {
                    coming.clear();
                }
                coming.extend(rules);
                coming.truncate(MAX_WIFI_RULES);
                if last {
                    let rules = take(coming);
                    for place in rules.iter().filter_map(|rule| rule.place.as_ref()) {
                        self.words.label(place);
                    }
                    self.wifi.rules = Some(rules);
                    self.check_filter();
                }
            }
            DevicesEvent::DeviceWifi(wifi) => {
                if let Some(device) = self.find(wifi.device) {
                    device.wifi = Some(wifi);
                }
            }
            DevicesEvent::Moving(moving) => {
                self.note_pace(&moving);
                self.wifi.moving = Some(moving);
                self.wifi.is_move_old = false;
            }
            _ => {}
        }
    }

    fn note_pace(&mut self, moving: &Moving) {
        let (now, done) = (self.now, moving.done);
        let old = self.wifi.moving.as_ref();
        let is_same = old.is_some_and(|old| old.network == moving.network);
        self.wifi.pace = match self.wifi.pace.take() {
            _ if matches!(moving.step, MoveStep::Over(_)) => None,
            Some(pace) if is_same && done > pace.last.1 => Some(Pace {
                last: (now, done),
                ..pace
            }),
            Some(pace) if is_same && done == pace.last.1 => Some(pace),
            _ => Some(Pace {
                since: now,
                first: done,
                last: (now, done),
            }),
        };
    }

    /// How long the move still takes for the devices that EvolOS reaches now, and whether
    /// these are all of them. At least one has to be moved while this view looked. Nobody
    /// knows once the present one takes longer than the others.
    fn time_left(&self) -> Option<(Duration, bool)> {
        let MoveStep::At(present) = self.wifi.runs()?.step else {
            return None;
        };
        let pace = self.wifi.pace.as_ref()?;
        let (at, done) = pace.last;
        let moved = u32::from(done.checked_sub(pace.first)?);
        let each = at.saturating_sub(pace.since).checked_div(moved)?;
        let is_reached = |device: &&Device| {
            // The present one has no line while it changes its Wi-Fi.
            device.info.is_connected || device.info.key == present
        };
        let waiting = self.all.iter().filter(|device| device.is_moving());
        let reached = waiting.clone().filter(is_reached).count();
        let left = each.saturating_mul(reached as u32);
        let passed = self.now.saturating_sub(at);
        let is_all = reached == waiting.count();
        (reached > 0 && passed <= each).then(|| (left.saturating_sub(passed), is_all))
    }

    /// A rule that is gone or names another network shows no devices any more.
    fn check_filter(&mut self) {
        if let Some(filter) = &self.wifi.filter {
            let rule = self.rule_of(filter.place.as_ref());
            if rule.is_none_or(|rule| rule.network != filter.network) {
                self.wifi.filter = None;
            }
        }
    }
}

/// Which rule counts for whom.
impl Devices {
    pub(crate) fn rule_of(&self, place: Option<&Tag>) -> Option<&WifiRule> {
        let mut rules = self.wifi.rules().iter();
        rules.find(|rule| is_same(rule.place.as_ref(), place))
    }

    fn folder_names(&self) -> Vec<String> {
        let levels = self.levels.iter();
        levels.map(|&group| self.words.get(group).into()).collect()
    }

    /// The Wi-Fi that a device of the list should have, or a new one without any tag.
    pub fn wanted_wifi(&self, device: Option<PublicKey>) -> Option<&str> {
        let device = device.and_then(|key| self.device(key));
        let tags = device.map_or(&[][..], |device| &device.info.tags);
        let rule = wifi_for(self.wifi.rules(), &self.folder_names(), tags)?;
        Some(&rule.network.0)
    }

    /// The Wi-Fi that counts for each device without a group of its own.
    pub fn wifi_of_all(&self) -> Option<&str> {
        self.rule_of(None).map(|rule| rule.network.0.as_str())
    }

    /// The groups that have a Wi-Fi of their own, for whoever gives a new device its first
    /// tag.
    pub fn wifi_of_groups(&self) -> impl Iterator<Item = (&Tag, &str)> {
        let rules = self.wifi.rules().iter();
        rules.filter_map(|rule| Some((rule.place.as_ref()?, rule.network.0.as_str())))
    }

    /// Gives a device of the list one more tag.
    pub fn give_tag(&mut self, device: PublicKey, tag: Tag) {
        let known = self.device(device);
        let mut tags = known.map_or_else(Vec::new, |known| known.info.tags.clone());
        add_tag(&mut tags, tag);
        if tags.len() <= MAX_TAGS && known.is_none_or(|known| known.info.tags != tags) {
            self.effects.push(DevicesRequest::Tag { device, tags });
        }
    }

    /// All rules, first the one for all devices, then the groups by their names.
    pub(crate) fn rows(&self) -> Vec<Row<'_>> {
        let rules = self.wifi.rules();
        let folders = self.folder_names();
        let row = |rule: &'_ WifiRule| {
            let label = rule.place.as_ref();
            label.and_then(|place| self.words.label_of(place))
        };
        let ended = |rule: &WifiRule| match self.wifi.moving.as_ref()? {
            moving if moving.network != rule.network => None,
            moving => match moving.step {
                MoveStep::Over(MoveEnd::Done) => None,
                MoveStep::Over(end) => Some((end, moving.all)),
                _ => None,
            },
        };
        let mut rows: Vec<Row> = rules
            .iter()
            .map(|rule| Row {
                rule,
                label: row(rule),
                devices: Vec::new(),
                ended: ended(rule),
            })
            .collect();
        for device in self.all.iter().filter(|device| device.has_rule()) {
            let Some(rule) = wifi_for(rules, &folders, &device.info.tags) else {
                continue;
            };
            let row = rows.iter_mut().find(|row| core::ptr::eq(row.rule, rule));
            if let Some(row) = row {
                row.devices.push((device, device.stand(&rule.network)));
            }
        }
        rows.sort_by_cached_key(|row| row.label.map(|label| self.words.text(label).to_lowercase()));
        rows
    }

    pub(crate) fn row_of(&self, place: Option<Label>) -> Option<Row<'_>> {
        self.rows().into_iter().find(|row| row.label == place)
    }

    pub(crate) fn fits_wifi(&self, device: &Device, folders: &[String]) -> bool {
        let Some(filter) = &self.wifi.filter else {
            return true;
        };
        // The cheap question comes first, because the list asks it for each device.
        let is_there = device.network() == Some(&filter.network);
        is_there == filter.is_there
            && device.has_rule()
            && wifi_for(self.wifi.rules(), folders, &device.info.tags)
                .is_some_and(|rule| is_same(rule.place.as_ref(), filter.place.as_ref()))
    }

    /// For [`Devices::fits_wifi`].
    pub(crate) fn folders_of_filter(&self) -> Vec<String> {
        match self.wifi.filter {
            Some(_) => self.folder_names(),
            None => Vec::new(),
        }
    }
}

/// What a person does.
impl Devices {
    /// Whether the names of networks are on the page or in a dialog.
    pub fn shows_networks(&self) -> bool {
        let is_open = self.wifi.is_open && self.selected.is_none();
        is_open || matches!(self.question, Some(Question::Wifi(_)))
    }

    /// For [`evolos_setup::Marked::about`]: with what an act would do something.
    pub(crate) fn about_wifi(&self, act: Act) -> u64 {
        let text = |label: Label| self.words.text(label);
        match act {
            Act::Choose(place) => key_of(&self.wifi_choices().get(place)),
            Act::Group(label) => key_of(&text(label)),
            Act::Change(label) | Act::Move(label) | Act::Retype(label) => {
                let row = self.row_of(label);
                let network = row.as_ref().map(|row| &row.rule.network.0);
                let missing = row.as_ref().map(Row::missing).unwrap_or_default();
                let missing: Vec<PublicKey> = missing.iter().map(|one| one.info.key).collect();
                key_of(&(label.map(text), network, missing))
            }
            Act::Remove(label) => key_of(&label.map(text)),
            Act::Filter(label, _) => key_of(&label.map(text)),
            Act::Stop => key_of(&self.wifi.runs().map(|moving| &moving.network.0)),
            Act::Open | Act::AskGroup | Act::EndFilter | Act::Type | Act::Unlock => 0,
        }
    }

    pub(crate) fn act_on_wifi(&mut self, act: Act) {
        match act {
            Act::Open => {
                self.close_dialog();
                self.selected = None;
                self.wifi.is_open = true;
                self.focus = None;
                self.scroll = Default::default();
            }
            Act::Stop => self.effects.push(DevicesRequest::StopMoving),
            Act::Filter(label, is_there) => self.show_in_list(label, is_there),
            Act::EndFilter => {
                self.wifi.filter = None;
                self.list = Default::default();
            }
            _ if self.wifi.rules.is_none() => {}
            Act::AskGroup => self.ask_group(),
            Act::Group(label) | Act::Change(Some(label)) => self.ask_network_for(Some(label)),
            Act::Change(None) => self.ask_network_for(None),
            Act::Remove(label) => self.ask_remove_rule(label),
            Act::Move(label) => self.ask_missing(label, false),
            Act::Retype(label) => self.ask_missing(label, true),
            Act::Choose(place) => self.choose_network(place),
            Act::Type => self.type_network(),
            Act::Unlock => self.unlock_for_wifi(),
        }
    }

    /// From the page to the list. It shows all that the rule is about, whatever was
    /// searched there before.
    fn show_in_list(&mut self, label: Option<Label>, is_there: bool) {
        let place = label.map(|label| self.words.tag(label));
        let Some(rule) = self.rule_of(place.as_ref()) else {
            return;
        };
        let filter = Filter {
            place: rule.place.clone(),
            network: rule.network.clone(),
            is_there,
        };
        self.wifi.filter = Some(filter);
        self.wifi.is_open = false;
        self.search.clear();
        (self.shows, self.kind) = (Show::All, None);
        self.wanted.clear();
        self.path.clear();
        self.list = Default::default();
        self.focus = None;
    }

    /// Back to the list. Returns whether the page was open.
    pub(crate) fn close_wifi(&mut self) -> bool {
        let was_open = take(&mut self.wifi.is_open);
        if was_open {
            self.focus = Some(Action::Wifi(Act::Open));
        }
        was_open
    }
}
