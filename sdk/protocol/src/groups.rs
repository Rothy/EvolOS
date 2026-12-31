//! Things that a person uses as one, such as all windows downstairs, see
//! docs/adr/0056-automation-beside-devices.md#groups

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{MAX_TEXT, ThingId, Watched};

pub const MAX_GROUPS: usize = 50;
/// In all groups together. A device counts once, however much is connected to it.
pub const MAX_MEMBERS: usize = 300;
/// Bytes of the longest group. Whoever receives more drops it.
const MOST_BYTES: usize = 32 << 10;
/// Bytes in the name of a group.
pub const MAX_GROUP_NAME: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Member {
    /// An output, a contact or a measured value.
    Thing(ThingId),
    /// All that the device with this [`ThingId::owner`] has, also what comes later.
    Device([u8; 16]),
}

/// When a person wants to hear that one of the contacts is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tells {
    Never,
    /// One of them was open for 15 minutes.
    AfterAWhile,
    AtOnce,
}

/// What a person says about a group. Everything else follows from its members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    /// In their order, and none twice.
    pub members: Vec<Member>,
    /// `None` until the person has answered. Only for a group with contacts.
    pub tells: Option<Tells>,
    /// Usually, a contact that is on is a window that is closed. For these it is the
    /// other way round.
    pub turned: Vec<ThingId>,
}

impl Group {
    pub fn has(&self, thing: &ThingId) -> bool {
        self.members.iter().any(|member| match member {
            Member::Thing(one) => one == thing,
            Member::Device(owner) => *owner == thing.owner,
        })
    }

    /// Whether this contact is open, if it measured `on`.
    pub fn is_open(&self, contact: &ThingId, on: bool) -> bool {
        on == self.turned.contains(contact)
    }
}

/// A group as Automation knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownGroup {
    /// Given by Automation. It stays over a restart, and no other group gets it.
    pub number: u32,
    pub group: Group,
    /// Only if the person wants to hear of it, otherwise always [`Watched::Well`].
    /// `Beyond`: one is open, but not for long enough. `Alert`: long enough. `since` is
    /// that of the one that is open for longest. `Silent`: at least one contact is not
    /// reached for long. `Gone`: one of its members does not exist any more.
    pub watched: Watched,
}

/// A group is too long for one message. So it goes in parts, each with whether it is the
/// last one, and nothing else about groups comes in between.
pub fn in_parts(whole: &impl Serialize) -> Vec<(Vec<u8>, bool)> {
    let data = postcard::to_allocvec(whole).expect("it can always be written");
    let count = data.chunks(MAX_TEXT).count();
    let parts = data.chunks(MAX_TEXT).enumerate();
    parts
        .map(|(at, part)| (part.to_vec(), at + 1 == count))
        .collect()
}

/// Puts the parts together again. The other side can be a cell that somebody has taken
/// over.
#[derive(Default)]
pub struct Parts {
    data: Vec<u8>,
    is_too_long: bool,
}

impl Parts {
    /// The whole once the last part is there, or an error if it makes no sense.
    pub fn add<T: DeserializeOwned>(&mut self, part: &[u8], last: bool) -> Option<Result<T, ()>> {
        self.is_too_long |= self.data.len() + part.len() > MOST_BYTES;
        if self.is_too_long {
            self.data.clear();
        } else {
            self.data.extend(part);
        }
        if !last {
            return None;
        }
        let Parts { data, is_too_long } = core::mem::take(self);
        let whole = postcard::from_bytes(&data).map_err(drop);
        Some(if is_too_long { Err(()) } else { whole })
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    fn thing(number: usize) -> ThingId {
        ThingId {
            owner: [number as u8; 16],
            name: format!("{number:0>24}"),
        }
    }

    #[test]
    fn the_longest_group_arrives_in_parts() {
        let group = Group {
            name: "x".repeat(MAX_GROUP_NAME),
            members: (0..MAX_MEMBERS).map(thing).map(Member::Thing).collect(),
            tells: Some(Tells::AfterAWhile),
            turned: (0..MAX_MEMBERS).map(thing).collect(),
        };
        let mut parts = Parts::default();
        let mut arrived = None;
        for (part, last) in in_parts(&group) {
            assert!(arrived.is_none() && part.len() <= MAX_TEXT);
            arrived = parts.add::<Group>(&part, last);
        }
        assert_eq!(arrived, Some(Ok(group)));
    }

    #[test]
    fn what_makes_no_sense_ends_with_its_last_part() {
        let mut parts = Parts::default();
        for _ in 0..100 {
            assert_eq!(parts.add::<Group>(&[0; MAX_TEXT], false), None);
        }
        assert_eq!(parts.add::<Group>(&[0], true), Some(Err(())));
        let good = in_parts(&7u32);
        assert_eq!(
            parts.add(&good[0].0, true),
            Some(Ok(7u32)),
            "it begins anew"
        );
    }

    #[test]
    fn a_device_brings_all_that_it_has() {
        let group = Group {
            name: "Downstairs".into(),
            members: [Member::Device([1; 16]), Member::Thing(thing(2))].into(),
            tells: None,
            turned: [thing(2)].into(),
        };
        assert!(group.has(&thing(1)) && group.has(&thing(2)) && !group.has(&thing(3)));
        assert!(!group.is_open(&thing(1), true) && group.is_open(&thing(1), false));
        assert!(group.is_open(&thing(2), true) && !group.is_open(&thing(2), false));
    }
}
