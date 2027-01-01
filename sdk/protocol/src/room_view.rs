//! A view of the rooms that a person keeps: what it shows of how it is now, and how large.
//! See docs/adr/0052-automation.md#the-view-builds-itself
//!
//! It is saved, so everything here keeps its form, and new variants stand at the end.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

use crate::{MAX_TAG, ThingId};

pub const MAX_ROOM_VIEWS: usize = 32;
/// Bytes in the name of a view.
pub const MAX_ROOM_VIEW_NAME: usize = 64;
/// What one view names, in both of its lists together.
pub const MAX_ROOM_PARTS: usize = 20;
/// How many steps a view can be larger or smaller than it would be by itself.
pub const MOST_LARGER: i8 = 3;

/// What a view shows or leaves out. It is no list of things, so what comes into a room later
/// belongs to it as well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomPart {
    Lamps,
    Windows,
    Doors,
    /// Everything that can be switched and is no lamp.
    Others,
    /// Everything that is measured.
    Values,
    Temperatures,
    /// Large and small letters are no difference.
    Room(String),
    /// The members of the group with this number.
    Group(u32),
    /// An output, a contact or a sensor.
    Thing(ThingId),
}

impl RoomPart {
    /// Whether it says where something is, and not what it is.
    pub fn is_room(&self) -> bool {
        matches!(self, RoomPart::Room(_))
    }

    fn is_good(&self) -> bool {
        match self {
            RoomPart::Room(name) => is_text(name, MAX_TAG),
            RoomPart::Thing(id) => (1..=evolos_device::MAX_NAME).contains(&id.name.len()),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomView {
    /// Empty until a person gives it one. Then it is called by what it shows.
    pub name: String,
    /// The number of its net. The view goes with it.
    pub net: u32,
    /// Only these. If there are rooms and something else, then that in these rooms. An empty
    /// list leaves everything.
    pub only: Vec<RoomPart>,
    /// But none of these.
    pub without: Vec<RoomPart>,
    /// So many steps larger than it would be by itself, or smaller if it is negative.
    pub larger: i8,
}

impl RoomView {
    pub fn is_good(&self) -> bool {
        let mut parts = self.only.iter().chain(&self.without);
        (self.name.is_empty() || is_text(&self.name, MAX_ROOM_VIEW_NAME))
            && self.only.len() + self.without.len() <= MAX_ROOM_PARTS
            && self.larger.unsigned_abs() <= MOST_LARGER.unsigned_abs()
            && parts.all(RoomPart::is_good)
    }
}

fn is_text(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len()) && text.trim() == text && !text.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AutomationEvent, AutomationRequest, link};
    use evolos_cell::api::MAX_MESSAGE;

    fn thing(length: usize) -> RoomPart {
        RoomPart::Thing(ThingId {
            owner: [0xFF; 16],
            name: "x".repeat(length),
        })
    }

    /// It never goes in parts.
    #[test]
    fn the_longest_view_fits_into_a_message() {
        let view = RoomView {
            name: "x".repeat(MAX_ROOM_VIEW_NAME),
            net: u32::MAX,
            only: alloc::vec![thing(evolos_device::MAX_NAME); MAX_ROOM_PARTS],
            without: Vec::new(),
            larger: -MOST_LARGER,
        };
        assert!(view.is_good());
        let request = AutomationRequest::SaveView {
            id: u32::MAX,
            number: Some(u32::MAX),
            view: view.clone(),
        };
        assert!(link::encode(&request).len() <= MAX_MESSAGE);
        let number = u32::MAX;
        let event = AutomationEvent::View { number, view };
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
    }

    #[test]
    fn a_strange_view_is_not_good() {
        let good = RoomView::default();
        assert!(good.is_good(), "the name is optional");
        let named = |name: &str| RoomView {
            name: name.into(),
            ..good.clone()
        };
        let only = |only: Vec<RoomPart>| RoomView {
            only,
            ..good.clone()
        };
        let larger = |larger| RoomView {
            larger,
            ..good.clone()
        };
        let room = |name: &str| only([RoomPart::Room(name.into())].into());
        for bad in [
            named(" Hall"),
            named("a\nb"),
            named(&"x".repeat(MAX_ROOM_VIEW_NAME + 1)),
            room(""),
            room(&"x".repeat(MAX_TAG + 1)),
            only([thing(0)].into()),
            only([thing(evolos_device::MAX_NAME + 1)].into()),
            only(alloc::vec![RoomPart::Lamps; MAX_ROOM_PARTS + 1]),
            larger(MOST_LARGER + 1),
            larger(i8::MIN),
        ] {
            assert!(!bad.is_good(), "{bad:?}");
        }
    }
}
