//! Puts the program where the bootloader of the device loads it.

fn main() {
    println!("cargo:rerun-if-changed=memory.ld");
    let folder = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none") {
        println!("cargo:rustc-link-arg-bins=-T{folder}/memory.ld");
        // Otherwise the file begins with a page that would lie before the program.
        println!("cargo:rustc-link-arg-bins=--nmagic");
    }
}
