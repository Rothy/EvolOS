//! What everybody already knows about old devices, from their folders.

use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../upcycling");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", root.display());
    let mut folders = Vec::new();
    find(&root, &mut folders);
    folders.sort();

    let mut all = String::from("&[\n");
    for folder in folders {
        let read = |name: &str| {
            let text = fs::read_to_string(folder.join(name));
            text.map(|text| text.replace('\r', ""))
        };
        let facts = read("device.toml").unwrap();
        let name = facts.lines().find_map(|line| line.strip_prefix("name = "));
        let name = name.unwrap().trim_matches('"');
        let analysis = read("ANALYSIS.md").unwrap_or_default();
        let text = [read("README.md").unwrap(), facts.clone(), analysis].join("\n");
        writeln!(all, "({name:?}, {text:?}),").unwrap();
    }
    all.push(']');
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("known.rs");
    fs::write(target, all).unwrap();
}

fn find(folder: &Path, found: &mut Vec<PathBuf>) {
    if folder.join("device.toml").exists() {
        found.push(folder.into());
    }
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(&path, found);
        }
    }
}
