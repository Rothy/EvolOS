//! Whom a person agrees to move. What the dialog names and what the service is told come
//! from the same list, so nobody else gets a password.

use alloc::{string::String, vec::Vec};
use evolos_device::PublicKey;
use evolos_protocol::{Tag, WifiRule, wifi_for};

use super::{Stand, is_same};
use crate::{
    Devices,
    words::{in_order, plain},
};

/// Made when the dialog opens. It stays like that while the dialog is open.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// These move, with the names that the dialog shows.
    pub moves: Vec<(PublicKey, String)>,
    /// They are in it already, or on their way.
    pub there: usize,
    /// They were in it when they said so last, and EvolOS does not reach them now.
    pub silent: usize,
    /// These stay, because of their firmware.
    pub old: Vec<String>,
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
            if place.is_some_and(|place| !tags.iter().any(|tag| tag.is(place))) {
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
                Stand::Blind => plan.blind.push(name),
                // The move that goes on has it already.
                _ if joins && device.is_moving() => plan.there += 1,
                Stand::Elsewhere | Stand::Unheard => plan.moves.push((key, name)),
            }
        }
        plan
    }
}
