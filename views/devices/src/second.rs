//! Second names: who wrote "Also: outside" at the balcony can call it outside. The name that a
//! device shows always comes first. See docs/adr/0083-one-ai-in-several-steps.md

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{Naming, is_same_name, is_written_in};
use evolos_device::PublicKey;
use evolos_protocol::{DeviceInfo, MAX_TAG, MAX_TAGS, Tag, add_tag, tags_text};

use crate::{Action, Called, DeviceWish, Devices, state::Known, unit::manager_name, words::plain};

/// The second name that stands in the text.
pub(crate) fn second_name_in<'a>(tags: &'a [Tag], text: &str) -> Option<&'a str> {
    let mut names = tags.iter().filter_map(Tag::second_name);
    names.find(|name| is_written_in(name, text))
}

/// The one of these whose name is in the text, if it is only one.
pub(crate) fn named_among<'a>(
    all: impl Iterator<Item = &'a DeviceInfo> + Clone,
    text: &str,
) -> Option<PublicKey> {
    let only = |mut named: Vec<PublicKey>| (named.len() == 1).then(|| named.remove(0));
    let by_name = all.clone().filter(|info| is_written_in(&info.name, text));
    let by_name: Vec<PublicKey> = by_name.map(|info| info.key).collect();
    if !by_name.is_empty() {
        return only(by_name);
    }
    let by_second = all.filter(|info| second_name_in(&info.tags, text).is_some());
    only(by_second.map(|info| info.key).collect())
}

/// Leaves the ones whose device the text names, if it names one of these.
pub fn keep_named_devices(all: &mut Vec<Known>, text: &str) {
    if all.iter().any(|one| is_written_in(one.device_name, text)) {
        all.retain(|one| is_written_in(one.device_name, text));
    } else if all.iter().any(|one| one.second_name_in(text).is_some()) {
        all.retain(|one| one.second_name_in(text).is_some());
    }
}

impl<'a> Known<'a> {
    /// The second name of its device that stands in the text.
    pub fn second_name_in(&self, text: &str) -> Option<&'a str> {
        second_name_in(self.tags, text)
    }

    pub(crate) fn is_at(&self, text: &str) -> bool {
        is_written_in(self.device_name, text) || self.second_name_in(text).is_some()
    }
}

impl Devices {
    /// The devices that have exactly this second name.
    pub(crate) fn with_second_name(&self, name: &str) -> impl Iterator<Item = &DeviceInfo> {
        let has = move |info: &&DeviceInfo| {
            let mut names = info.tags.iter().filter_map(Tag::second_name);
            names.any(|one| is_same_name(one, name))
        };
        self.all.iter().map(|device| &device.info).filter(has)
    }

    /// Whether a device or another computer shows exactly this name.
    pub(crate) fn shows_name(&self, name: &str) -> bool {
        self.who_shows(name, None).is_some()
    }

    fn who_shows(&self, name: &str, but: Option<PublicKey>) -> Option<String> {
        let devices = self.all.iter().map(|device| &device.info);
        let devices = devices.filter(|info| Some(info.key) != but);
        let managers = self.unit().into_iter().flat_map(|unit| &unit.managers);
        let managers = managers.filter(|one| !one.is_me).map(manager_name);
        let mut all = devices.map(|info| info.name.clone()).chain(managers);
        all.find(|shown| is_same_name(shown, name))
    }

    /// Why the device cannot get these tags: a second name has to mean one thing.
    pub(crate) fn second_name_problem(&self, device: PublicKey, tags: &[Tag]) -> Option<String> {
        let old = self.device(device).map_or(&[][..], |one| &one.info.tags);
        let new = tags.iter().filter(|tag| !old.contains(tag));
        new.filter_map(Tag::second_name).find_map(|name| {
            let other = self.who_shows(name, Some(device)).or_else(|| {
                let mut others = self.with_second_name(name);
                let other = others.find(|info| info.key != device);
                other.map(|info| info.name.clone())
            })?;
            let other = plain(&other);
            Some(format!(
                "\"{name}\" already means {other}. Choose another name."
            ))
        })
    }

    /// What somebody said about a second name: the buttons that open the tags of the device, and
    /// the tags as they should be. `None` if the words do not name one device, because then they
    /// can mean anything.
    pub fn to_name(&self, naming: &Naming) -> Option<Result<(Vec<Action>, String), String>> {
        let Ok((Called::Device(key), shown)) = self.called(&naming.thing) else {
            return None;
        };
        Some(self.named_tags(key, &shown, naming))
    }

    fn named_tags(
        &self,
        key: PublicKey,
        shown: &str,
        naming: &Naming,
    ) -> Result<(Vec<Action>, String), String> {
        let steps = self.steps_to(Called::Device(key), DeviceWish::Tags)?;
        let also = &naming.also;
        let mut tags = self
            .device(key)
            .map_or(Vec::new(), |one| one.info.tags.clone());
        if naming.ends {
            let count = tags.len();
            tags.retain(|tag| {
                let second = tag.second_name();
                !second.is_some_and(|name| is_same_name(name, also))
            });
            if tags.len() == count {
                return Err(format!("{shown} does not have this second name."));
            }
            return Ok((steps, tags_text(&tags)));
        }
        let Some(tag) = Tag::also(also) else {
            return Err(format!(
                "A second name can have letters, numbers and spaces, and {MAX_TAG} bytes."
            ));
        };
        add_tag(&mut tags, tag);
        if tags.len() > MAX_TAGS {
            return Err(format!("{shown} would have more than {MAX_TAGS} tags."));
        }
        match self.second_name_problem(key, &tags) {
            Some(problem) => Err(problem),
            None => Ok((steps, tags_text(&tags))),
        }
    }

    /// Writes all tags into the open field. The person saves them.
    pub fn propose_tags(&mut self, text: &str) {
        if self.edits_tags {
            self.write_tags(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{KEY, OTHER, add, function};
    use evolos_actions::naming;
    use evolos_device::Rights;
    use evolos_protocol::{DevicesEvent, DevicesRequest, Harm, read_tags};

    /// "Device 1" and "Device 2" with these tags, each with a light.
    fn with_tags(one: &str, other: &str) -> Devices {
        let mut view = Devices::default();
        for (key, tags) in [(KEY, one), (OTHER, other)] {
            add(&mut view, key, Rights::ALL, &[]);
            let mut info = view.device(key).unwrap().info.clone();
            info.tags = read_tags(tags).unwrap();
            info.functions = 1;
            view.event(DevicesEvent::Device(info));
            let function = function("light", Harm::Harmless);
            view.event(DevicesEvent::Function {
                device: key,
                index: 0,
                function,
            });
        }
        view.take_effects();
        view
    }

    fn says(view: &mut Devices, text: &str) -> Result<(), String> {
        let (steps, tags) = view.to_name(&naming(text).unwrap()).unwrap()?;
        steps.into_iter().for_each(|step| view.act(step));
        view.propose_tags(&tags);
        Ok(())
    }

    #[test]
    fn a_device_is_found_by_its_second_name() {
        let view = with_tags("Also: outside, Also: draußen", "Room: Lab");
        let found = Ok((Called::Device(KEY), "Device 1".into()));
        for name in ["outside", "Draußen", "Device 1"] {
            assert_eq!(view.called(name), found, "{name}");
        }
        assert!(view.called("Lab").is_err(), "a room is no name");
        assert!(view.called("out").is_err(), "a part of it is not enough");
        assert_eq!(view.named_in("What is it like outside?"), Some(KEY));
        assert_eq!(view.named_in("device 2 outside"), Some(OTHER));
        let (device, name, _) = view.connection_called("the light outside").unwrap();
        assert_eq!((device, &*name), (KEY, "light"));
    }

    #[test]
    fn the_shown_name_comes_first() {
        let view = with_tags("Also: Device 2", "");
        let (found, _) = view.called("device 2").unwrap();
        assert_eq!(found, Called::Device(OTHER));
        assert_eq!(view.named_in("Open device 2"), Some(OTHER));
    }

    #[test]
    fn two_with_the_same_second_name_are_not_clear() {
        let view = with_tags("Also: outside", "Also: Outside");
        assert!(view.called("outside").unwrap_err().contains("Several"));
        assert_eq!(view.named_in("outside"), None);
    }

    #[test]
    fn a_person_saves_what_somebody_said() {
        let mut view = with_tags("Room: Lab", "");
        says(&mut view, "When I say outside, I mean device 1").unwrap();
        assert_eq!(view.tags.text(), "Room: Lab, Also: outside");
        assert!(view.take_effects().is_empty());
        view.act(Action::SaveTags);
        let tags = read_tags("Room: Lab, Also: outside").unwrap();
        let wish = DevicesRequest::Tag { device: KEY, tags };
        assert!(view.take_effects().contains(&wish));
    }

    #[test]
    fn a_second_name_can_end() {
        let mut view = with_tags("Also: outside, Room: Lab", "");
        says(&mut view, "Outside does not mean device 1 anymore").unwrap();
        assert_eq!(view.tags.text(), "Room: Lab");
        let no = says(&mut view, "Garage does not mean device 1 anymore");
        assert!(no.unwrap_err().contains("does not have"));
    }

    #[test]
    fn a_second_name_means_one_thing() {
        let mut view = with_tags("Also: outside", "");
        for taken in ["outside", "Device 1"] {
            let no = says(&mut view, &format!("When I say {taken}, I mean device 2"));
            assert!(
                no.unwrap_err().contains("already means Device 1"),
                "{taken}"
            );
        }
        // Written by hand, it is the same.
        view.act(Action::Open(OTHER));
        view.act(Action::EditTags);
        view.propose_tags("Also: outside");
        view.act(Action::SaveTags);
        assert!(view.tags_problem.contains("already means Device 1"));
        let is_saved = |one: &DevicesRequest| matches!(one, DevicesRequest::Tag { .. });
        assert!(!view.take_effects().iter().any(is_saved));
        // Something that no device is called can mean anything.
        let text = "When I say stop, I mean all of it";
        assert!(view.to_name(&naming(text).unwrap()).is_none());
    }

    #[test]
    fn second_names_make_no_folders() {
        let view = with_tags("Also: outside, Room: Lab", "");
        let groups = view.groups();
        let names: Vec<&str> = groups.iter().map(|one| view.words.get(one.0)).collect();
        assert_eq!(names, ["Room", "Type"]);
        assert_eq!(view.tags().len(), 1);
        let device = view.device(KEY).unwrap();
        assert!(view.short_tags(device).contains("outside"));
    }
}
