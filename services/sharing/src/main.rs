//! Passes on what a person wants to share. It holds no rights: the fetcher
//! reaches the internet for it, and only the places it may use.
#![no_std]
#![no_main]

evolos_cell::main!(main, heap: 8 << 20);

fn main() {}
