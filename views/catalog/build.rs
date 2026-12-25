//! Puts all of `views/*.json` into one file, in the form in which GitHub
//! offers newer ones.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("views");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();

    let mut all = String::from("{\"version\":1,\"views\":{");
    for (at, file) in files.iter().enumerate() {
        let id = file.file_stem().unwrap().to_str().unwrap();
        let text = fs::read_to_string(file).unwrap();
        let start = if at == 0 { "" } else { "," };
        write!(all, "{start}\n\"{id}\":{}", text.trim()).unwrap();
    }
    all.push_str("\n}}\n");
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("views.json");
    fs::write(target, all).unwrap();
}
