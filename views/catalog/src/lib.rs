//! Views that somebody built and others checked. See [`README`](../README.md).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod search;

use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use evolos_views::{Ready, offers::NONE};
use serde::Deserialize;
use serde_json::value::RawValue;

/// Raise it when older versions of EvolOS could not read the file any more.
pub const VERSION: u32 = 1;

/// Bytes of a newer catalog from the internet.
pub const LONGEST: usize = 2 << 20;

const BUILT_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/views.json"));

#[derive(Deserialize)]
struct File {
    version: u32,
    views: BTreeMap<String, Box<RawValue>>,
}

pub struct Catalog {
    all: Vec<Ready>,
}

impl Catalog {
    /// What comes with this version of EvolOS.
    pub fn built_in() -> Self {
        let mut catalog = Catalog { all: Vec::new() };
        catalog.add(BUILT_IN);
        catalog
    }

    /// Adds newer and changed views. Leaves out those that this version of
    /// EvolOS cannot show. Returns false if this is no catalog.
    pub fn add(&mut self, text: &str) -> bool {
        let Ok(file) = serde_json::from_str::<File>(text) else {
            return false;
        };
        if file.version != VERSION {
            return false;
        }
        for (id, text) in file.views {
            if !is_id(&id) {
                continue;
            }
            let Ok(new) = Ready::read(&id, text.get()) else {
                continue;
            };
            match self.all.iter_mut().find(|old| old.id == id) {
                Some(old) => *old = new,
                None => self.all.push(new),
            }
        }
        true
    }

    pub fn get(&self, id: &str) -> Option<&Ready> {
        self.all.iter().find(|one| one.id == id)
    }
}

fn is_id(id: &str) -> bool {
    let is_fine = |letter: char| letter.is_ascii_lowercase() || letter == '-';
    id != NONE && (1..=32).contains(&id.len()) && id.chars().all(is_fine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_is_valid_and_can_be_found() {
        let catalog = Catalog::built_in();
        let file: File = serde_json::from_str(BUILT_IN).unwrap();
        for (id, text) in file.views {
            assert!(is_id(&id), "{id}");
            let ready = Ready::read(&id, text.get())
                .unwrap_or_else(|problem| panic!("views/catalog/views/{id}.json: {problem}"));
            for wish in [ready.words.join(" "), ready.about] {
                let found = catalog.find(&wish);
                assert_eq!(found[0].id, id, "{wish}");
            }
        }
    }
}
