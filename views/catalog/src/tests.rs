use std::{fs, path::Path};

use evolos_elements::font::{is_visible, missing};
use evolos_made::Live;
use evolos_view_parts::Parts;
use evolos_views::Choice;
use serde_json::{Value, json};

use super::*;
use files::parts_in;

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
    assert_eq!(catalog.get("sheep").unwrap().about(), "Counts sheep");
    assert_eq!(catalog.get("tip").unwrap().about(), "Counts people");
    let broken = file(VERSION, &[("tip", "7")]);
    assert_eq!(catalog.add(&broken), Added::Yes);
    assert_eq!(catalog.get("tip").unwrap().about(), "Counts people");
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
    assert_eq!(catalog.get("tip").unwrap().about(), "Counts people");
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

/// A view in parts that calls an element and a process.
fn in_parts(about: &str, code: &str) -> String {
    let view = r#"{"title":"T","values":{"count":1},"content":[
        {"text":"= double(count)"},
        {"board":[100,100],"content":[{"element":"flag","with":{"wide":"count"},"at":[1,1]}]}]}"#;
    let flag =
        r#"{"takes":["wide"],"size":[20,20],"content":[{"rect":[0,0,"wide",9],"fill":"red"}]}"#;
    let files = json!({"view.json": view, "elements/flag.json": flag, "processes.js": code});
    json!({"about": about, "words": ["yak"], "files": files}).to_string()
}

fn file_with_parts(views: &[(&str, &str)], parts: &[(&str, &str)]) -> String {
    let parts = parts.iter().map(|(id, view)| format!(r#""{id}":{view}"#));
    let parts = parts.collect::<Vec<_>>().join(",");
    let views = file(VERSION, views);
    format!(
        r#"{},"parts":{{{parts}}}}}"#,
        views.strip_suffix('}').unwrap()
    )
}

const DOUBLE: &str = "// Twice as many.\nfunction double(n) { return n * 2; }";

#[test]
fn a_view_in_parts_is_an_entry_like_others() {
    let mut catalog = Catalog::built_in();
    let before = catalog.all.len();
    let good = in_parts("Counts yaks", DOUBLE);
    let broken = in_parts("Counts yaks", "function double(n) {");
    let old = entry("Counts yaks", "yak", "1");
    let strange = good.replace("processes.js", "../processes.js");
    let parts = [
        ("yak", &*good),
        ("broken", &*broken),
        ("strange", &*strange),
        (
            "later",
            r#"{"about":"Needs more","words":["x"],"files":{},"sound":1}"#,
        ),
        ("Not An Id", &*good),
        ("vat", &*good),
    ];
    let text = file_with_parts(&[], &parts);
    assert_eq!(catalog.add(&text), Added::Yes);
    assert_eq!(catalog.all.len(), before + 1, "vat only changed");
    assert!(matches!(catalog.get("vat"), Some(Found::InParts(_))));

    let found = catalog.find("a yak");
    let offer = found[0].offer();
    assert_eq!((found[0].about(), offer.fields.len()), ("Counts yaks", 0));
    let choice = Choice::read(r#"{"view":"yak"}"#).unwrap();
    let filled = found[0].filled(&choice);
    let parts = Parts::read(&filled.description).unwrap();
    assert_eq!(parts.elements[0].0, "flag");
    assert!(parts.processes.contains("// Twice as many."));

    assert_eq!(
        catalog.add(&file(VERSION, &[("vat", &old), ("yak", WITHDRAWN)])),
        Added::Yes
    );
    assert!(matches!(catalog.get("vat"), Some(Found::InOne(_))));
    assert!(catalog.get("yak").is_none());
}

/// Elements and processes that somebody shared without a view.
#[test]
fn parts_without_a_view_are_valid() {
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR"));
    for kind in ["elements", "processes"] {
        // There may be none yet.
        for folder in fs::read_dir(catalog.join(kind)).into_iter().flatten() {
            let folder = folder.unwrap().path();
            let (parts, has_view) = parts_in(&folder).unwrap();
            assert!(!has_view, "{} belongs into views", folder.display());
            evolos_view_parts::check(&parts)
                .unwrap_or_else(|problems| panic!("{}: {problems:?}", folder.display()));
        }
    }
}

/// What EvolOS had before there were views in parts.
#[test]
fn older_versions_can_read_the_catalog() {
    #[derive(Deserialize)]
    struct Older {
        version: u32,
        views: BTreeMap<String, Box<RawValue>>,
    }
    let text = file_with_parts(&[("tip", "null")], &[("yak", &in_parts("Yaks", DOUBLE))]);
    for text in [&text, BUILT_IN] {
        let older: Older = serde_json::from_str(text).unwrap();
        assert_eq!(older.version, 1);
        assert!(older.views.contains_key("tip") && !older.views.contains_key("yak"));
        assert!(text.len() <= LONGEST, "they do not load more");
    }
}

fn icon(entry: &str) -> String {
    let mut entry: Value = serde_json::from_str(entry).unwrap();
    let view = match entry["files"]["view.json"].as_str() {
        Some(view) => serde_json::from_str(view).unwrap(),
        None => entry["view"].take(),
    };
    view["icon"].as_str().unwrap_or_default().into()
}

#[test]
fn every_view_is_valid_and_can_be_found() {
    let catalog = Catalog::built_in();
    let file: File = serde_json::from_str(BUILT_IN).unwrap();
    let in_one = file.views.iter().map(|(id, text)| (id, text, false));
    let in_parts = file.parts.iter().map(|(id, text)| (id, text, true));
    for (id, text, is_in_parts) in in_one.chain(in_parts) {
        assert!(is_id(id), "{id}");
        if text.get() == WITHDRAWN {
            continue;
        }
        let entry = Found::read(id, text.get(), is_in_parts)
            .unwrap_or_else(|problem| panic!("views/catalog/views/{id}: {problem}"));
        if let Found::InParts(view) = &entry {
            let checked = evolos_view_parts::check(view.parts()).unwrap();
            Live::trial(&checked).unwrap_or_else(|problems| panic!("{id}: {problems:?}"));
        }
        let icon = icon(text.get());
        let is_drawn = is_visible(&icon) && missing(&icon).is_empty() && icon.chars().count() < 3;
        assert!(
            icon.is_empty() || is_drawn,
            "{id} has an icon that EvolOS cannot draw: {icon:?}"
        );
        for wish in [entry.words().join(" "), entry.about().into()] {
            let found = catalog.find(&wish);
            assert_eq!(found[0].id(), id, "{wish}");
        }
    }
}

/// A letter outside of English is a hint at a text that nobody translated.
/// Only the search words may be in other languages.
#[test]
fn texts_are_in_english() {
    let mut open = vec![Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/views")).to_path_buf()];
    let mut files = 0;
    // Its cards teach the words of another language.
    let lesson = "flashcards.json";
    while let Some(path) = open.pop() {
        if path.ends_with(lesson) {
            continue;
        }
        if path.is_dir() {
            open.extend(
                fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
            continue;
        }
        let mut text = fs::read_to_string(&path).unwrap();
        if path.extension().is_some_and(|ending| ending == "json") {
            let mut entry: Value = serde_json::from_str(&text).unwrap();
            if let Some(entry) = entry.as_object_mut() {
                entry.remove("words");
            }
            text = entry.to_string();
        }
        let strange = text
            .split_whitespace()
            .find(|word| word.chars().any(|c| c.is_alphabetic() && !c.is_ascii()));
        assert_eq!(strange, None, "in {}", path.display());
        files += 1;
    }
    assert!(files > 50, "only {files} files");
}
