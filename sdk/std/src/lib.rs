//! Lets a cell use the standard library of Rust. Cells are written without it,
//! and only use this for packages that need it, such as the engine for web pages
//! and the decoders of the player.
//!
//! `std` has a part for systems with one thread and no other help, named `zkvm`.
//! It asks for six functions, which are here. `cell-target.json` describes the
//! target, and `tools/std_cell.py` builds for it.
#![cfg(target_os = "zkvm")]

mod system;

pub use system::{memory, start};

/// Defines the entry of the program. The first stack of a cell has only 256 KiB,
/// so the program gets another one.
#[macro_export]
macro_rules! main {
    ($main:path, stack: $bytes:expr) => {
        #[unsafe(no_mangle)]
        extern "C" fn _start() -> ! {
            $crate::start($main, $bytes)
        }
    };
}
