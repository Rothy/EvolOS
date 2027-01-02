//! Sorts devices into folders by their tags. No folder is saved: whoever
//! chooses other groups gets other folders, and no device has to move.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{ALSO, DevicesRequest, MAX_FOLDERS, TYPE, Tag};

use crate::{
    Show,
    state::{Device, Devices},
    words::{in_order, kind_name},
};

/// All words of tags that were seen so far. A place in it never changes, so an
/// action can name a tag.
#[derive(Default)]
pub(crate) struct Words(Vec<String>);

/// A word of [`Words`].
pub type Word = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Label {
    pub(crate) group: Option<Word>,
    pub(crate) value: Word,
}

impl Words {
    pub fn get(&self, word: Word) -> &str {
        self.0.get(word).map_or("", String::as_str)
    }

    fn find(&mut self, text: &str) -> Word {
        let lower = text.to_lowercase();
        let place = self.0.iter().position(|word| word.to_lowercase() == lower);
        place.unwrap_or_else(|| {
            self.0.push(text.into());
            self.0.len() - 1
        })
    }

    pub fn label(&mut self, tag: &Tag) -> Label {
        Label {
            group: tag.group.as_ref().map(|group| self.find(group)),
            value: self.find(&tag.value),
        }
    }

    /// The same for a tag whose words were seen before.
    pub fn label_of(&self, tag: &Tag) -> Option<Label> {
        let known = |text: &String| {
            let lower = text.to_lowercase();
            self.0.iter().position(|word| word.to_lowercase() == lower)
        };
        let group = tag.group.as_ref();
        Some(Label {
            group: match group {
                Some(group) => Some(known(group)?),
                None => None,
            },
            value: known(&tag.value)?,
        })
    }

    pub fn tag(&self, label: Label) -> Tag {
        Tag {
            group: label.group.map(|group| self.get(group).into()),
            value: self.get(label.value).into(),
        }
    }

    /// The labels of a device, first the one that EvolOS gives it.
    pub fn labels(&mut self, info: &evolos_protocol::DeviceInfo) -> Vec<Label> {
        let own = Label {
            group: Some(self.find(TYPE)),
            value: self.find(kind_name(info.kind)),
        };
        let tags = info.tags.iter().map(|tag| self.label(tag));
        core::iter::once(own).chain(tags).collect()
    }

    pub fn text(&self, label: Label) -> String {
        let value = self.get(label.value);
        match label.group {
            Some(group) => alloc::format!("{}: {value}", self.get(group)),
            None => value.into(),
        }
    }
}

pub(crate) struct Folder {
    pub value: Word,
    pub count: usize,
    /// Something in it needs a person.
    pub needs_you: bool,
}

impl Device {
    fn value_of(&self, group: Word) -> Option<Word> {
        let mut labels = self.labels.iter();
        labels
            .find(|label| label.group == Some(group))
            .map(|label| label.value)
    }
}

impl Devices {
    /// The tags of a device in one line of the list, without the ones that the
    /// open folder says already.
    pub(crate) fn short_tags(&self, device: &Device) -> String {
        let open = &self.levels[..self.path.len()];
        let given = device.labels.iter().skip(1);
        let new = given.filter(|label| label.group.is_none_or(|group| !open.contains(&group)));
        let values: Vec<&str> = new.map(|label| self.words.get(label.value)).collect();
        values.join(", ")
    }

    /// Whether the device is in the open folder.
    pub(crate) fn is_inside(&self, device: &Device) -> bool {
        let mut path = self.levels.iter().zip(&self.path);
        path.all(|(&group, &value)| device.value_of(group) == Some(value))
    }

    /// One tag of each wanted group is enough, because a device has only one.
    pub(crate) fn is_wanted(&self, device: &Device) -> bool {
        self.wanted.iter().all(|wanted| {
            let mut same = self.wanted.iter().filter(|other| match wanted.group {
                Some(_) => other.group == wanted.group,
                None => *other == wanted,
            });
            same.any(|label| device.labels.contains(label))
        })
    }

    /// The folders in the open one, and the devices that are in none of them.
    /// Whoever searches sees all devices at once.
    pub(crate) fn listed(&self) -> (Vec<Folder>, Vec<&Device>) {
        let found = self.found();
        let is_searching = !self.search.text().trim().is_empty()
            || self.shown() != Show::All
            || self.wifi.filter.is_some();
        let Some(&group) = self.levels.get(self.path.len()).filter(|_| !is_searching) else {
            return (Vec::new(), found);
        };
        let mut folders: Vec<Folder> = Vec::new();
        let mut devices = Vec::new();
        for device in found {
            let Some(value) = device.value_of(group) else {
                devices.push(device);
                continue;
            };
            let needs_you = device.changed.is_some();
            match folders.iter_mut().find(|folder| folder.value == value) {
                Some(folder) => {
                    folder.count += 1;
                    folder.needs_you |= needs_you;
                }
                None => folders.push(Folder {
                    value,
                    count: 1,
                    needs_you,
                }),
            }
        }
        folders.sort_by_cached_key(|folder| in_order(self.words.get(folder.value)));
        (folders, devices)
    }

    /// Every group that folders can be made of, and how many devices have it.
    pub(crate) fn groups(&self) -> Vec<(Word, usize)> {
        let labels = self.all.iter().flat_map(|device| &device.labels);
        let groups = labels.filter_map(|label| label.group);
        let mut groups = counted(groups.filter(|&group| !self.is_also(group)));
        groups.sort_by_cached_key(|&(group, _)| in_order(self.words.get(group)));
        groups
    }

    /// A second name belongs to one device, so it sorts nothing.
    fn is_also(&self, group: Word) -> bool {
        self.words.get(group).to_lowercase() == ALSO.to_lowercase()
    }

    /// Every tag of a person, and how many devices have it.
    pub(crate) fn tags(&self) -> Vec<(Label, usize)> {
        self.tags_of(|_| true)
    }

    /// The same for some of the devices.
    pub(crate) fn tags_of(&self, wanted: impl Fn(&Device) -> bool) -> Vec<(Label, usize)> {
        let given = |device: &'_ Device| device.labels.iter().skip(1).copied().collect::<Vec<_>>();
        let devices = self.all.iter().filter(|device| wanted(device));
        let sorts = |label: &Label| !label.group.is_some_and(|group| self.is_also(group));
        let mut tags = counted(devices.flat_map(given).filter(sorts));
        tags.sort_by_cached_key(|&(label, _)| {
            (label.group.is_none(), in_order(&self.words.text(label)))
        });
        tags
    }

    /// Makes folders of the groups with these names, as they were saved.
    pub fn show_folders(&mut self, groups: &[impl AsRef<str>]) {
        let before = core::mem::take(&mut self.levels);
        for group in groups.iter().take(MAX_FOLDERS) {
            let group = self.words.find(group.as_ref());
            self.levels.push(group);
        }
        // The answer to an own change must not close the open folder.
        if self.levels != before {
            self.path.clear();
        }
    }

    /// Opens a folder of the open one by its name.
    pub fn open_folder(&mut self, name: &str) {
        let value = self.words.find(name);
        self.act(crate::Action::Folder(value));
    }

    pub(crate) fn toggle_level(&mut self, group: Word) {
        if let Some(level) = self.levels.iter().position(|&other| other == group) {
            self.levels.remove(level);
        } else if self.levels.len() < MAX_FOLDERS {
            self.levels.push(group);
        }
        self.path.clear();
        let groups = self
            .levels
            .iter()
            .map(|&group| self.words.get(group).into());
        self.effects.push(DevicesRequest::Folders(groups.collect()));
    }

    pub(crate) fn toggle_tag(&mut self, label: Label) {
        match self.wanted.iter().position(|&other| other == label) {
            Some(place) => {
                self.wanted.remove(place);
            }
            None => self.wanted.push(label),
        }
    }
}

fn counted<T: Ord>(all: impl Iterator<Item = T>) -> Vec<(T, usize)> {
    let mut counts = alloc::collections::BTreeMap::new();
    for one in all {
        *counts.entry(one).or_insert(0) += 1;
    }
    counts.into_iter().collect()
}
