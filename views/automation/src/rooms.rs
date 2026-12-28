//! Sorts the things by room. Each room is a part of the list, and what has none
//! comes last.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::Thing;

use crate::{
    state::Automation,
    words::{in_order, kind_name},
};

pub(crate) struct Room {
    /// `None` for the things that nobody gave a room.
    pub name: Option<String>,
    /// Their numbers, sorted by name.
    pub things: Vec<u32>,
}

pub(crate) fn searchable(name: &str, thing: &Thing) -> String {
    let room = thing.room.as_deref().unwrap_or_default();
    let (about, from, kind) = (&thing.about, &thing.from, kind_name(thing.kind));
    format!("{name}\n{about}\n{from}\n{room}\n{kind}").to_lowercase()
}

impl Automation {
    /// The things that fit the search.
    pub(crate) fn sorted(&self) -> Vec<Room> {
        let text = self.search.text().to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let fits = |text: &str| words.iter().all(|word| text.contains(word));
        let mut found: Vec<_> = self
            .things
            .iter()
            .filter(|(_, one)| fits(&one.words))
            .map(|(&number, one)| {
                let room = one.thing.room.as_deref().filter(|room| !room.is_empty());
                // "Kitchen" and "kitchen" are the same.
                let key = room.map(|room| (in_order(room), room.to_lowercase()));
                let place = (in_order(&one.name), in_order(&one.thing.from), number);
                (key.is_none(), key, place, room)
            })
            .collect();
        found.sort_unstable();
        let mut rooms: Vec<Room> = Vec::new();
        let mut last = None;
        for (_, key, (_, _, number), room) in found {
            if last.as_ref() != Some(&key) {
                rooms.push(Room {
                    name: room.map(String::from),
                    things: Vec::new(),
                });
                last = Some(key);
            }
            if let Some(last) = rooms.last_mut() {
                last.things.push(number);
                // Whichever arrived first, it has one name.
                if let (Some(name), Some(room)) = (&mut last.name, room)
                    && room < name.as_str()
                {
                    *name = room.into();
                }
            }
        }
        rooms
    }
}
