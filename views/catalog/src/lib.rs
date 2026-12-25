//! Views that somebody built and others checked. See [`README`](../README.md).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod search;

use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use evolos_views::{
    Ready,
    offers::{NONE, OPEN},
};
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
        ];
        assert!(catalog.add(&file(VERSION, &views)));
        assert_eq!(catalog.all.len(), before + 1);
        assert_eq!(catalog.get("sheep").unwrap().about, "Counts sheep");
        assert_eq!(catalog.get("tip").unwrap().about, "Counts people");
        assert!(catalog.add(&file(VERSION, &[("tip", "7")])));
        assert_eq!(catalog.get("tip").unwrap().about, "Counts people");
    }

    #[test]
    fn what_is_no_catalog_changes_nothing() {
        let mut catalog = Catalog::built_in();
        let before = catalog.all.len();
        let new = entry("Counts sheep", "sheep", "1");
        let newer = file(VERSION + 1, &[("sheep", &new)]);
        for text in [
            "",
            "404: Not Found",
            "[]",
            r#"{"version":1}"#,
            &newer,
            &newer[..60],
        ] {
            assert!(!catalog.add(text), "{text}");
        }
        assert_eq!(catalog.all.len(), before);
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
            let ready = Ready::read(&id, text.get())
                .unwrap_or_else(|problem| panic!("views/catalog/views/{id}.json: {problem}"));
            for wish in [ready.words.join(" "), ready.about] {
                let found = catalog.find(&wish);
                assert_eq!(found[0].id, id, "{wish}");
            }
        }
    }
}
