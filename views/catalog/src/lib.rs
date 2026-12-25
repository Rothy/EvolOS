//! Views that somebody built and others checked. See [`README`](../README.md).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(test)]
mod results;
mod search;

use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use evolos_views::{
    Ready,
    offers::{NONE, OPEN},
};
use serde::Deserialize;
use serde_json::value::RawValue;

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
}

struct Entry {
    id: String,
    /// It is a fraction of the size of what is read out of it.
    text: Box<str>,
    keys: Keys,
}

impl Entry {
    fn ready(&self) -> Option<Ready> {
        Ready::read(&self.id, &self.text).ok()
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
        for (id, text) in file.views {
            let text = text.get();
            let old = self.all.iter().position(|old| old.id == id);
            if text == WITHDRAWN {
                old.map(|old| self.all.remove(old));
                continue;
            }
            if !is_id(&id) || (old.is_none() && self.all.len() == MOST) {
                continue;
            }
            let Ok(ready) = Ready::read(&id, text) else {
                continue;
            };
            let (text, keys) = (text.into(), Keys::of(&ready));
            let new = Entry { id, text, keys };
            match old {
                Some(old) => self.all[old] = new,
                None => self.all.push(new),
            }
        }
        Added::Yes
    }

    pub fn get(&self, id: &str) -> Option<Ready> {
        self.all.iter().find(|one| one.id == id)?.ready()
    }
}

fn is_id(id: &str) -> bool {
    let is_fine = |letter: char| letter.is_ascii_lowercase() || letter == '-';
    ![NONE, OPEN].contains(&id) && (1..=32).contains(&id.len()) && id.chars().all(is_fine)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(about: &str, words: &str, count: &str) -> String {
        format!(
            r#"{{"about":"{about}","words":["{words}"],"fill in":{{"count":"how many"}},
            "view":{{"title":"T","values":{{"count":{count}}},"content":[{{"counter":"count"}}]}}}}"#
        )
    }

    fn file(version: u32, views: &[(&str, &str)]) -> String {
        let views = views.iter().map(|(id, view)| format!(r#""{id}":{view}"#));
        let views = views.collect::<Vec<_>>().join(",");
        format!(r#"{{"version":{version},"views":{{{views}}}}}"#)
    }

    #[test]
    fn newer_views_are_added_and_replace_older_ones() {
        let mut catalog = Catalog::built_in();
        let before = catalog.all.len();
        let new = entry("Counts sheep", "sheep", "1");
        let changed = entry("Counts people", "tip", "2");
        let views = [
            ("sheep", &*new),
            ("tip", &*changed),
            ("later", r#"{"about":"Needs more","sound":1}"#),
            ("broken", "[1]"),
            ("none", &*new),
            ("open", &*new),
            ("Not An Id", &*new),
            ("vat", WITHDRAWN),
            ("never-there", WITHDRAWN),
        ];
        assert_eq!(catalog.add(&file(VERSION, &views)), Added::Yes);
        assert_eq!(catalog.all.len(), before);
        assert!(catalog.get("vat").is_none());
        assert_eq!(catalog.get("sheep").unwrap().about, "Counts sheep");
        assert_eq!(catalog.get("tip").unwrap().about, "Counts people");
        let broken = file(VERSION, &[("tip", "7")]);
        assert_eq!(catalog.add(&broken), Added::Yes);
        assert_eq!(catalog.get("tip").unwrap().about, "Counts people");
    }

    #[test]
    fn what_is_no_catalog_changes_nothing() {
        let mut catalog = Catalog::built_in();
        let before = catalog.all.len();
        let new = entry("Counts sheep", "sheep", "1");
        let newer = file(VERSION + 1, &[("sheep", &new)]);
        for text in ["", "404: Not Found", "[]", r#"{"version":1}"#, &newer[..60]] {
            assert_eq!(catalog.add(text), Added::No, "{text}");
        }
        assert_eq!(catalog.add(&newer), Added::OtherVersion);
        assert_eq!(catalog.all.len(), before);
    }

    #[test]
    fn a_huge_catalog_is_cut_and_stays_fast() {
        let new = entry("Counts sheep", "sheep", "1");
        let ids: Vec<String> = (0..MOST as u32 + 500)
            .map(|number| {
                let digits = format!("{number:04}");
                let letters = digits.bytes().map(|digit| char::from(digit - b'0' + b'a'));
                letters.collect()
            })
            .collect();
        let views: Vec<(&str, &str)> = ids.iter().map(|id| (&**id, &*new)).collect();
        let mut catalog = Catalog::built_in();
        assert_eq!(catalog.add(&file(VERSION, &views)), Added::Yes);
        assert_eq!(catalog.all.len(), MOST);
        let long = "sheep and much more of it ".repeat(80);
        assert!(catalog.find(&long).len() < 10);
        let changed = entry("Counts people", "tip", "2");
        catalog.add(&file(VERSION, &[("tip", &changed)]));
        assert_eq!(catalog.get("tip").unwrap().about, "Counts people");
    }

    #[test]
    fn names_are_short_and_plain() {
        for id in ["a", "cups-to-grams", &"a".repeat(32)] {
            assert!(is_id(id), "{id}");
        }
        for id in [
            "",
            "A",
            "a b",
            "ä",
            "a/b",
            "a\"",
            "none",
            "open",
            &"a".repeat(33),
        ] {
            assert!(!is_id(id), "{id}");
        }
    }

    #[test]
    fn every_view_is_valid_and_can_be_found() {
        let catalog = Catalog::built_in();
        let file: File = serde_json::from_str(BUILT_IN).unwrap();
        for (id, text) in file.views {
            assert!(is_id(&id), "{id}");
            if text.get() == WITHDRAWN {
                continue;
            }
            let ready = Ready::read(&id, text.get())
                .unwrap_or_else(|problem| panic!("views/catalog/views/{id}.json: {problem}"));
            for wish in [ready.words.join(" "), ready.about] {
                let found = catalog.find(&wish);
                assert_eq!(found[0].id, id, "{wish}");
            }
        }
    }
}
