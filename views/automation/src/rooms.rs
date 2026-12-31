//! What the list shows: the things that fit the search, room by room. It makes no
//! text for a thing, because there can be thousands.

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use evolos_elements::names::{has_letters, small};

use crate::{state::Automation, things::Kept, words::kind_name};

#[derive(Default)]
pub(crate) struct Shown {
    pub numbers: Vec<u32>,
    pub rooms: Vec<Room>,
}

pub(crate) struct Room {
    /// The thing that has the name of the room as it is written here.
    pub named_by: u32,
    /// Where its things are in the numbers.
    pub places: Range<usize>,
}

impl Automation {
    pub(crate) fn sorted(&self) -> Shown {
        let search: String = small(&self.search.text()).collect();
        let words: Vec<&str> = search.split_whitespace().collect();
        let mut shown = Shown::default();
        let mut last: Option<&Kept> = None;
        // How the last room is written.
        let mut written = None;
        for (number, one) in self.things.sorted() {
            if !fits(one, &words) {
                continue;
            }
            let place = shown.numbers.len();
            shown.numbers.push(number);
            let is_new = last.is_none_or(|last| !last.is_in_room_of(one));
            last = Some(one);
            match shown.rooms.last_mut() {
                Some(room) if !is_new => {
                    room.places.end = place + 1;
                    // Whichever arrived first, it has one name.
                    if one.room() < written {
                        (room.named_by, written) = (number, one.room());
                    }
                }
                _ => {
                    written = one.room();
                    shown.rooms.push(Room {
                        named_by: number,
                        places: place..place + 1,
                    });
                }
            }
        }
        shown
    }
}

pub(crate) fn fits(one: &Kept, words: &[&str]) -> bool {
    let kind = kind_name(one.kind);
    words.iter().all(|word| {
        let is_in = |text: &str| has_letters(text, word);
        is_in(kind) || one.texts().into_iter().any(is_in)
    })
}

impl Room {
    /// `None` for the things that nobody gave a room.
    pub fn name<'a>(&self, all: &'a Automation) -> Option<&'a str> {
        all.things.get(self.named_by)?.room()
    }
}
