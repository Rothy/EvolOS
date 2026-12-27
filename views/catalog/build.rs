//! Puts all of `views` into one file, in the form in which GitHub offers newer
//! ones. A file is a view as one JSON object, a folder is a view in parts.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

const ABOUT: &str = "about.json";

fn sorted(folder: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder).unwrap();
    let mut files: Vec<_> = files.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

fn read(file: &Path) -> String {
    let text = fs::read_to_string(file).unwrap();
    text.replace("\r\n", "\n").trim().into()
}

fn name_of(file: &Path) -> &str {
    file.file_name().unwrap().to_str().unwrap()
}

/// Paths and texts of all files of a view in parts.
fn files_in(folder: &Path, before: &str, files: &mut Map<String, Value>) {
    for file in sorted(folder) {
        let path = format!("{before}{}", name_of(&file));
        if file.is_dir() {
            files_in(&file, &format!("{path}/"), files);
        } else if path != ABOUT {
            files.insert(path, read(&file).into());
        }
    }
}

/// `"id":text` for each entry, one below the other.
fn list(entries: BTreeMap<String, String>) -> String {
    let entries = entries
        .iter()
        .map(|(id, text)| format!("\n\"{id}\":{text}"));
    entries.collect::<Vec<_>>().join(",")
}

fn main() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("views");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", folder.display());

    let (mut views, mut parts) = (BTreeMap::new(), BTreeMap::new());
    for path in sorted(&folder) {
        if path.is_dir() {
            let about = read(&path.join(ABOUT));
            let mut entry: Map<String, Value> = serde_json::from_str(&about)
                .unwrap_or_else(|problem| panic!("{}: {problem}", path.display()));
            let mut files = Map::new();
            files_in(&path, "", &mut files);
            entry.insert("files".into(), files.into());
            parts.insert(name_of(&path).into(), json!(entry).to_string());
        } else {
            let id = path.file_stem().unwrap().to_str().unwrap();
            views.insert(id.to_owned(), read(&path));
        }
    }
    if let Some(id) = parts.keys().find(|id| views.contains_key(*id)) {
        panic!("{id} is there as a file and as a folder");
    }

    let (views, parts) = (list(views), list(parts));
    let all = format!("{{\"version\":1,\"views\":{{{views}\n}},\"parts\":{{{parts}\n}}}}\n");
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("views.json");
    fs::write(target, all).unwrap();
}
