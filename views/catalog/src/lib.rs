//! Views that somebody built and others checked. See [`README`](../README.md).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod entry;
#[cfg(test)]
#[path = "../examples/shared/files.rs"]
mod files;
#[cfg(test)]
mod results;
mod search;
#[cfg(test)]
mod tests;

use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use evolos_views::offers::{NONE, OPEN};
use serde::Deserialize;
use serde_json::value::RawValue;

pub use entry::{Found, InParts};
use search::Keys;

/// Raise it when older versions of EvolOS could not read the file any more.
pub const VERSION: u32 = 1;

/// Bytes of a newer catalog from the internet.
pub const LONGEST: usize = 1 << 20;

/// More would make the search slow.
const MOST: usize = 2000;

/// An entry with this instead of a view was withdrawn.
const WITHDRAWN: &str = "null";

const BUILT_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/views.json"));

#[derive(Deserialize)]
struct File {
    version: u32,
    views: BTreeMap<String, Box<RawValue>>,
    /// Views in parts. Versions of EvolOS that cannot show them do not look here.
    #[serde(default)]
    parts: BTreeMap<String, Box<RawValue>>,
}

struct Entry {
    id: String,
    /// It is a fraction of the size of what is read out of it.
    text: Box<str>,
    is_in_parts: bool,
    keys: Keys,
}

impl Entry {
    fn ready(&self) -> Option<Found> {
        Found::read(&self.id, &self.text, self.is_in_parts).ok()
    }
}

pub struct Catalog {
    all: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    Yes,
    /// It is a catalog for other versions of EvolOS.
    OtherVersion,
    /// It is no catalog.
    No,
}

impl Catalog {
    /// What comes with this version of EvolOS.
    pub fn built_in() -> Self {
        let mut catalog = Catalog { all: Vec::new() };
        catalog.add(BUILT_IN);
        catalog
    }

    /// Adds newer and changed views and removes withdrawn ones. Leaves out
    /// those that this version of EvolOS cannot show.
    pub fn add(&mut self, text: &str) -> Added {
        let Ok(file) = serde_json::from_str::<File>(text) else {
            return Added::No;
        };
        if file.version != VERSION {
            return Added::OtherVersion;
        }
        let in_one = file.views.into_iter().map(|(id, text)| (id, text, false));
        let in_parts = file.parts.into_iter().map(|(id, text)| (id, text, true));
        for (id, text, is_in_parts) in in_one.chain(in_parts) {
            let text = text.get();
            let old = self.all.iter().position(|old| old.id == id);
            if text == WITHDRAWN {
                old.map(|old| self.all.remove(old));
                continue;
            }
            if !is_id(&id) || (old.is_none() && self.all.len() == MOST) {
                continue;
            }
            let Ok(found) = Found::read(&id, text, is_in_parts) else {
                continue;
            };
            let new = Entry {
                id,
                text: text.into(),
                is_in_parts,
                keys: Keys::of(&found),
            };
            match old {
                Some(old) => self.all[old] = new,
                None => self.all.push(new),
            }
        }
        Added::Yes
    }

    pub fn get(&self, id: &str) -> Option<Found> {
        self.all.iter().find(|one| one.id == id)?.ready()
    }
}

fn is_id(id: &str) -> bool {
    let is_fine = |letter: char| letter.is_ascii_lowercase() || letter == '-';
    ![NONE, OPEN].contains(&id) && (1..=32).contains(&id.len()) && id.chars().all(is_fine)
}
