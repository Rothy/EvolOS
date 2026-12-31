//! What the chat was told that exists, so that what is gone can be taken back.

use alloc::vec::Vec;
use evolos_device::{MAX_TARGETS, PublicKey};
use evolos_protocol::{DevicesEvent, Introduction, MAX_DEVICES, Tag, WifiName};

use crate::device::{MAX_DOTS, are_possible, are_tags, is_name};

/// Each with whether whoever speaks now has named it.
#[derive(Default)]
pub(super) struct Known {
    devices: Vec<(PublicKey, bool)>,
    introductions: Vec<(Introduction, bool)>,
}

impl Known {
    /// The chat hears this now.
    pub(super) fn told(&mut self, event: &DevicesEvent) {
        match event {
            DevicesEvent::Device(info) => name(&mut self.devices, &info.key),
            DevicesEvent::Removed(key) => self.devices.retain(|(one, _)| one != key),
            DevicesEvent::Introduced(info) => name(&mut self.introductions, &info.introduction),
            DevicesEvent::IntroductionEnded(ended) => {
                self.introductions.retain(|(one, _)| one != ended);
            }
            _ => {}
        }
    }

    /// Somebody else speaks from now on, or the same one from the beginning.
    pub(super) fn begin(&mut self) {
        self.devices
            .iter_mut()
            .for_each(|(_, is_named)| *is_named = false);
        self.introductions
            .iter_mut()
            .for_each(|(_, is_named)| *is_named = false);
    }

    /// Takes back what nobody has named since then.
    pub(super) fn gone(&self) -> Vec<DevicesEvent> {
        let devices = self.devices.iter().filter(|(_, is_named)| !is_named);
        let devices = devices.map(|(key, _)| DevicesEvent::Removed(*key));
        let ended = self.introductions.iter().filter(|(_, is_named)| !is_named);
        let ended = ended.map(|(one, _)| DevicesEvent::IntroductionEnded(one.clone()));
        devices.chain(ended).collect()
    }

    /// No list has more than that.
    pub(super) fn has_room(&self, event: &DevicesEvent) -> bool {
        match event {
            DevicesEvent::Device(info) => fits(&self.devices, &info.key, MAX_DEVICES),
            DevicesEvent::Introduced(info) => {
                let most = MAX_DEVICES * MAX_TARGETS;
                fits(&self.introductions, &info.introduction, most)
            }
            _ => true,
        }
    }
}

fn name<T: Clone + PartialEq>(all: &mut Vec<(T, bool)>, one: &T) {
    match all.iter_mut().find(|(other, _)| other == one) {
        Some((_, is_named)) => *is_named = true,
        None => all.push((one.clone(), true)),
    }
}

fn fits<T: PartialEq>(all: &[(T, bool)], one: &T, most: usize) -> bool {
    let named = || all.iter().filter(|(_, is_named)| *is_named);
    named().any(|(other, _)| other == one) || named().count() < most
}

/// What a list may not have, another computer cannot say either: names reach the model, and
/// a picture takes memory.
pub(super) fn is_possible(event: &DevicesEvent) -> bool {
    match event {
        DevicesEvent::Folders(groups) => {
            let group = |value: &_| Tag {
                group: None,
                value: Clone::clone(value),
            };
            are_tags(&groups.iter().map(group).collect::<Vec<_>>())
        }
        DevicesEvent::Device(info) => is_name(&info.name) && are_tags(&info.tags),
        DevicesEvent::Function { function, .. } => is_name(&function.function.name),
        DevicesEvent::Changed { functions, .. } => are_possible(functions),
        DevicesEvent::KeepsWifi(name) => is_name(name),
        DevicesEvent::Introduced(info) => {
            is_name(&info.introduction.name) && is_name(&info.introduction.function)
        }
        DevicesEvent::WifiRules { rules, .. } => rules.iter().all(|rule| {
            rule.place.as_ref().is_none_or(Tag::is_valid) && WifiName::is_possible(&rule.network)
        }),
        DevicesEvent::Picture {
            width,
            height,
            start,
            dots,
            ..
        } => {
            // Without a screen, there are none.
            let size = usize::from(*width).div_ceil(8) * usize::from(*height);
            size <= MAX_DOTS && usize::from(*start) + dots.len() <= size
        }
        _ => true,
    }
}
