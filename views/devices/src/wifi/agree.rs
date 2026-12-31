//! Whom a person agrees to move. What the dialog names and what the service is told come
//! from the same list, so nobody else gets a password.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use evolos_device::PublicKey;
use evolos_protocol::{MoveState, Tag, WifiRule, wifi_for};

use super::{Row, Stand, is_same, words};
use crate::{
    Devices,
    words::{in_order, plain},
};

/// So many names in a sentence, before it only counts the others.
const MOST: usize = 6;

/// Made when the dialog opens. It stays like that while the dialog is open.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// These move, with the names that the dialog shows.
    pub moves: Vec<(PublicKey, String)>,
    /// These would have to move, but only the computer that keeps the list can do it.
    pub waiting: Vec<String>,
    /// They are in it already.
    pub there: usize,
    /// The move that goes on has them already.
    pub moving: usize,
    /// They were in it when they said so last, and EvolOS does not reach them now.
    pub silent: usize,
    /// These stay, because of their firmware.
    pub old: Vec<String>,
    /// The same, and EvolOS does not reach them now.
    pub stranded: Vec<String>,
    /// These stay, because EvolOS may not see where they are.
    pub blind: Vec<String>,
    /// So many devices of the group follow another rule.
    pub others: usize,
    /// All devices of the group.
    pub all: usize,
}

impl Devices {
    /// The rules as they would be with this one.
    fn rules_with(&self, rule: &WifiRule) -> Vec<WifiRule> {
        let place = rule.place.as_ref();
        let mut rules: Vec<WifiRule> = self.wifi.rules().to_vec();
        rules.retain(|one| !is_same(one.place.as_ref(), place));
        rules.push(rule.clone());
        rules
    }

    /// What becomes of the devices for which the rule of this place counts, if it goes. The
    /// one that counts then can be the one of another group.
    pub(super) fn after_removal(&self, place: Option<&Tag>) -> Vec<String> {
        let rows = self.rows();
        let is_meant = |row: &&Row| is_same(row.rule.place.as_ref(), place);
        let mut devices = match rows.iter().find(is_meant) {
            Some(row) if !row.devices.is_empty() => row.devices.clone(),
            _ => return Vec::from([words::NO_ONE.into()]),
        };
        devices.sort_by_cached_key(|(device, _)| in_order(&device.info.name));
        let mut rules: Vec<WifiRule> = self.wifi.rules().to_vec();
        rules.retain(|rule| !is_same(rule.place.as_ref(), place));
        let folders = self.folder_names();
        let mut texts = Vec::new();
        for next in rules.iter().map(Some).chain([None]) {
            let counts = |tags: &[Tag]| match (wifi_for(&rules, &folders, tags), next) {
                (Some(counts), Some(next)) => core::ptr::eq(counts, next),
                (counts, next) => counts.is_none() && next.is_none(),
            };
            let of_next = devices.iter().map(|(device, _)| &device.info);
            let of_next = of_next.filter(|info| counts(&info.tags));
            let names: Vec<&str> = of_next.map(|info| info.name.as_str()).collect();
            let names = match names.len() {
                0 => continue,
                count if count == devices.len() => None,
                count => Some((count, words::names(names, MOST))),
            };
            let names = names
                .as_ref()
                .map(|(count, names)| (*count, names.as_str()));
            texts.push(match next {
                Some(next) => {
                    let place = next.place.as_ref().map(ToString::to_string);
                    words::belong_to(names, &next.network.0, place.as_deref())
                }
                None => words::stay(names),
            });
        }
        if !rules.is_empty() {
            texts.push(words::NOT_BY_THEMSELVES.into());
        }
        let told = devices.iter().map(|(device, _)| device);
        let told = told.filter(|device| *device.move_state() == MoveState::Tries);
        texts.extend(told.map(|device| words::still_goes(&device.info.name)));
        texts
    }

    /// What this rule means for the devices of its place, or only for some of them. Their
    /// tags are the ones that `tags_of` says, because the list can be older.
    pub(super) fn plan(
        &self,
        rule: &WifiRule,
        tags_of: impl Fn(PublicKey) -> Option<Vec<Tag>>,
        only: Option<&[PublicKey]>,
    ) -> Plan {
        let rules = self.rules_with(rule);
        let place = rule.place.as_ref();
        let folders = self.folder_names();
        let mut plan = Plan::default();
        let is_meant = |key: &PublicKey| only.is_none_or(|only| only.contains(key));
        let mut devices: Vec<_> = self
            .all
            .iter()
            .filter(|device| device.has_rule() && is_meant(&device.info.key))
            .collect();
        devices.sort_by_cached_key(|device| in_order(&device.info.name));
        let runs = self.wifi.runs();
        let joins = runs.is_some_and(|moving| moving.network == rule.network);
        for device in devices {
            let key = device.info.key;
            let new = tags_of(key);
            let tags = new.as_deref().unwrap_or(&device.info.tags);
            if place.is_some_and(|place| !tags.iter().any(|tag| tag.is_like(place))) {
                continue;
            }
            plan.all += 1;
            let counts = wifi_for(&rules, &folders, tags);
            if !counts.is_some_and(|counts| is_same(counts.place.as_ref(), place)) {
                plan.others += 1;
                continue;
            }
            let name = plain(&device.info.name);
            match device.stand(&rule.network) {
                Stand::There => plan.there += 1,
                Stand::Silent => plan.silent += 1,
                Stand::Old => plan.old.push(name),
                Stand::Stranded => plan.stranded.push(name),
                Stand::Blind => plan.blind.push(name),
                _ if joins && device.is_moving() => plan.moving += 1,
                // The password of another computer stays there.
                Stand::Elsewhere | Stand::Unheard if !self.keeps_list() => {
                    plan.waiting.push(name);
                }
                Stand::Elsewhere | Stand::Unheard => plan.moves.push((key, name)),
            }
        }
        plan
    }
}
