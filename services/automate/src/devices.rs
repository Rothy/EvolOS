//! The devices that can be in nets, also those without anything connected to them.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::{String, ToString},
    vec::Vec,
};
use evolos_device::MAX_NAME;
use evolos_protocol::{AutomationEvent, MAX_DEVICES, MAX_TAGS, NetDevice, Tag};

use crate::kept::short;

/// The group of tags that device management also tells with each thing.
const ROOM: &str = "Room";

struct One {
    name: String,
    tags: Vec<Tag>,
    /// Device management named it on this channel.
    is_named: bool,
    /// The chat knows it.
    is_told: bool,
}

#[derive(Default)]
pub struct Devices {
    all: BTreeMap<[u8; 16], One>,
    /// Device management said on this channel which ones there are. An older one never does,
    /// and then they follow from what is connected to them.
    is_told: bool,
    /// Every device was named.
    is_complete: bool,
    /// What is connected can be something else now.
    pub is_unchecked: bool,
    changed: BTreeSet<[u8; 16]>,
    /// Not there any more, but the chat still knows them.
    gone: BTreeSet<[u8; 16]>,
}

impl Devices {
    pub fn tags(&self, owner: &[u8; 16]) -> &[Tag] {
        self.all.get(owner).map_or(&[], |one| &one.tags)
    }

    /// Everything comes again. Until then, those that were there stay.
    pub fn lose_all(&mut self) {
        (self.is_told, self.is_complete) = (false, false);
        self.all.values_mut().for_each(|one| one.is_named = false);
    }

    /// What was not named does not exist any more.
    pub fn complete(&mut self) {
        (self.is_complete, self.is_unchecked) = (true, true);
        if self.is_told {
            self.forget_unnamed();
        }
    }

    pub fn told(&mut self, device: NetDevice) {
        if !core::mem::replace(&mut self.is_told, true) && self.is_complete {
            // Those until now were only guessed.
            self.all.values_mut().for_each(|one| one.is_named = false);
            self.learn(device);
            self.forget_unnamed();
        } else {
            self.learn(device);
        }
    }

    pub fn gone(&mut self, owner: [u8; 16]) {
        self.is_told = true;
        self.forget(owner);
    }

    /// Whether [`Devices::guess`] is needed.
    pub fn is_guessed(&self) -> bool {
        self.is_unchecked && self.is_complete && !self.is_told
    }

    /// The devices with something connected, each with its name and its room. One can come
    /// several times.
    pub fn guess<'a>(&mut self, found: impl Iterator<Item = ([u8; 16], &'a str, Option<&'a str>)>) {
        self.is_unchecked = false;
        self.all.values_mut().for_each(|one| one.is_named = false);
        let mut seen = BTreeSet::new();
        for (owner, name, room) in found {
            if !seen.insert(owner) {
                continue;
            }
            let room = room.map(|room| Tag {
                group: Some(ROOM.to_string()),
                value: room.into(),
            });
            self.learn(NetDevice {
                owner,
                name: name.into(),
                tags: room.into_iter().collect(),
            });
        }
        self.forget_unnamed();
    }

    fn learn(&mut self, device: NetDevice) {
        let owner = device.owner;
        if !self.all.contains_key(&owner) && !self.has_room() {
            return;
        }
        let old = self.all.get(&owner);
        let name = short(device.name, MAX_NAME);
        let tags = device.tags.into_iter().filter(Tag::is_valid);
        let tags: Vec<Tag> = tags.take(MAX_TAGS).collect();
        if old.is_none_or(|old| (&old.name, &old.tags) != (&name, &tags)) {
            self.changed.insert(owner);
        }
        // The chat still knows one that was gone for a moment.
        let is_told = old.is_some_and(|old| old.is_told) | self.gone.remove(&owner);
        let one = One {
            name,
            tags,
            is_named: true,
            is_told,
        };
        self.all.insert(owner, one);
    }

    /// One that was not named on this channel gives its place away. If it is named later,
    /// it finds one in the same way.
    fn has_room(&mut self) -> bool {
        if self.all.len() >= MAX_DEVICES {
            let mut all = self.all.iter();
            let unnamed = all.find(|(_, one)| !one.is_named);
            let Some(unnamed) = unnamed.map(|(owner, _)| *owner) else {
                return false;
            };
            self.forget(unnamed);
        }
        true
    }

    fn forget_unnamed(&mut self) {
        let unnamed = self.all.iter().filter(|(_, one)| !one.is_named);
        let unnamed: Vec<[u8; 16]> = unnamed.map(|(owner, _)| *owner).collect();
        unnamed.into_iter().for_each(|owner| self.forget(owner));
    }

    fn forget(&mut self, owner: [u8; 16]) {
        self.changed.remove(&owner);
        if self.all.remove(&owner).is_some_and(|one| one.is_told) {
            self.gone.insert(owner);
        }
    }

    pub fn chat_connected(&mut self) {
        self.gone.clear();
        self.all.values_mut().for_each(|one| one.is_told = false);
        self.changed = self.all.keys().copied().collect();
    }

    pub fn next_for_chat(&mut self) -> Option<AutomationEvent> {
        if let Some(owner) = self.gone.pop_first() {
            return Some(AutomationEvent::NetDeviceGone(owner));
        }
        let owner = self.changed.pop_first()?;
        let one = self.all.get_mut(&owner)?;
        one.is_told = true;
        Some(AutomationEvent::NetDevice(NetDevice {
            owner,
            name: one.name.clone(),
            tags: one.tags.clone(),
        }))
    }
}
