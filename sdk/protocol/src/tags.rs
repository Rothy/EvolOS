//! Words that a person gives to devices to find them again: a free one such as
//! "important", or one with a group such as "Place: Berlin".
//!
//! A tag only sorts. It never gives a right, so a wrong one does no harm.

use alloc::{
    borrow::ToOwned,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt;
use serde::{Deserialize, Serialize};

/// Tags of one device.
pub const MAX_TAGS: usize = 8;
/// Bytes in a group and in a value.
pub const MAX_TAG: usize = 32;
/// EvolOS fills this group itself.
pub const TYPE: &str = "Type";
/// A second name of the device, such as "Also: outside". It can have several. See
/// docs/adr/0083-one-ai-in-several-steps.md
pub const ALSO: &str = "Also";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub group: Option<String>,
    pub value: String,
}

impl Tag {
    /// Reads what a person wrote. `None` if it cannot be a tag.
    pub fn read(text: &str) -> Option<Tag> {
        let (group, value) = match text.split_once(':') {
            Some((group, value)) => (Some(group.trim().to_owned()), value),
            None => (None, text),
        };
        let value = value.trim().to_owned();
        Some(Tag { group, value }).filter(Tag::is_valid)
    }

    pub fn is_valid(&self) -> bool {
        let group = self.group.as_deref();
        is_part(&self.value) && group.is_none_or(|group| is_part(group) && !is_same(group, TYPE))
    }

    /// Whether a person means the same with both. Large and small letters are no difference.
    pub fn is_like(&self, other: &Tag) -> bool {
        self.replaces(other) && is_same(&self.value, &other.value)
    }

    pub fn is_in(&self, group: &str) -> bool {
        self.group.as_deref().is_some_and(|own| is_same(own, group))
    }

    /// The tag for a second name. `None` if it cannot be one.
    pub fn also(name: &str) -> Option<Tag> {
        let (group, value) = (Some(ALSO.into()), name.trim().into());
        Some(Tag { group, value }).filter(Tag::is_valid)
    }

    /// The second name, if this tag is one.
    pub fn second_name(&self) -> Option<&str> {
        self.is_in(ALSO).then_some(&self.value)
    }

    /// A device has one value of each group, so it is in one folder only.
    fn replaces(&self, other: &Tag) -> bool {
        match (&self.group, &other.group) {
            (Some(one), Some(_)) if is_same(one, ALSO) => {
                other.is_in(ALSO) && is_same(&self.value, &other.value)
            }
            (Some(one), Some(other)) => is_same(one, other),
            (None, None) => is_same(&self.value, &other.value),
            _ => false,
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(group) = &self.group {
            write!(f, "{group}: ")?;
        }
        f.write_str(&self.value)
    }
}

/// Adds a tag. It takes the place of one from the same group.
pub fn add_tag(tags: &mut Vec<Tag>, tag: Tag) {
    match tags.iter_mut().find(|other| tag.replaces(other)) {
        Some(old) => *old = tag,
        None => tags.push(tag),
    }
}

/// "Berlin" and "berlin" are the same.
fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// Tags can reach the model, so they must not look like anything else.
fn is_part(text: &str) -> bool {
    let is_fine = |char: char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_' | '.');
    !text.is_empty() && text.len() <= MAX_TAG && text.trim() == text && text.chars().all(is_fine)
}

/// As a person writes several of them.
pub fn tags_text(tags: &[Tag]) -> String {
    let all: Vec<String> = tags.iter().map(ToString::to_string).collect();
    all.join(", ")
}

/// Reads several tags with commas between them. Fails with the part that is
/// not a tag.
pub fn read_tags(text: &str) -> Result<Vec<Tag>, &str> {
    let mut tags = Vec::new();
    let parts = text.split(',').map(str::trim);
    for part in parts.filter(|part| !part.is_empty()) {
        add_tag(&mut tags, Tag::read(part).ok_or(part)?);
    }
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_as_they_are_shown() {
        let tags = read_tags(" place :  Berlin, important,, Floor: 2. ").unwrap();
        assert_eq!(tags_text(&tags), "place: Berlin, important, Floor: 2.");
        assert_eq!(read_tags(&tags_text(&tags)), Ok(tags));
        assert_eq!(read_tags(" , "), Ok(Vec::new()));
    }

    #[test]
    fn each_group_has_one_value() {
        let tags = read_tags("Place: Berlin, lab, PLACE: Köln, Lab, Room: lab").unwrap();
        assert_eq!(tags_text(&tags), "PLACE: Köln, Lab, Room: lab");
    }

    #[test]
    fn a_device_can_have_several_second_names() {
        let tags = read_tags("Also: outside, Room: Lab, also: draußen, ALSO: Outside").unwrap();
        assert_eq!(tags_text(&tags), "ALSO: Outside, Room: Lab, also: draußen");
        let names: Vec<&str> = tags.iter().filter_map(Tag::second_name).collect();
        assert_eq!(names, ["Outside", "draußen"]);
        assert_eq!(Tag::also(" outside ").unwrap().to_string(), "Also: outside");
        assert_eq!(Tag::also("out: side"), None);
        assert_eq!(Tag::also(" "), None);
    }

    #[test]
    fn what_is_no_tag_is_refused() {
        let long = "x".repeat(MAX_TAG + 1);
        for text in ["a:", ":b", "a:b:c", "a\nb", "<b>", "type: PC", &long] {
            assert_eq!(read_tags(text), Err(text));
        }
    }
}
