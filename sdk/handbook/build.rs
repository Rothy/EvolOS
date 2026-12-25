//! Every file in `topics` is a topic.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("topics");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();

    let mut all = String::from("&[\n");
    for file in files {
        let text = fs::read_to_string(&file).unwrap().replace('\r', "");
        let name = file.file_stem().unwrap().to_str().unwrap();
        writeln!(all, "({name:?}, {text:?}),").unwrap();
    }
    all.push(']');
    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("topics.rs");
    fs::write(target, all).unwrap();
}
