//! Driver for the newer Wi-Fi cards of Intel, see the library.
#![no_std]
#![no_main]

extern crate alloc;

use evolos_iwx::{Card, settings};

evolos_cell::main!(main, heap: 4 << 20);

fn main() {
    evolos_intel_wifi::run(|device| settings(device).is_some(), Card::start);
}
