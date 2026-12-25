fn main() {
    // The memory layout of the chip comes from esp-hal.
    println!("cargo::rustc-link-arg-bins=-Tlinkall.x");
    println!("cargo::rerun-if-changed=build.rs");
}
