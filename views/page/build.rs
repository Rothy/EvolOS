//! Tells the program which commit of Blitz is really in it.

const HEAD: &str = "../../target/page/blitz/.git/HEAD";

fn main() {
    println!("cargo::rerun-if-changed={HEAD}");
    let commit = std::fs::read_to_string(HEAD).expect("tools/blitz.py fetches Blitz");
    let commit = commit.trim();
    assert!(
        commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{HEAD} names no commit"
    );
    println!("cargo::rustc-env=BLITZ={commit}");
}
