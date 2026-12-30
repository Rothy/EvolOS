//! The cells `display`, `remote` and `afar` themselves: each `src/main.rs` in a thread of
//! its own, on a small kernel in memory. The other ends of all channels are here. The
//! manager of the cells connects them in its real order.
#![cfg(test)]

extern crate alloc;

// Each `src/main.rs` finds these in place of the real ones.
extern crate evolos_cell as real_cell;
extern crate evolos_protocol as real_protocol;
extern crate self as evolos_cell;
extern crate self as evolos_protocol;
extern crate self as evolos_random;

mod kernel;
mod tests;

pub use kernel::{Handle, Registers, fill, log_line, now, sleep, use_seed, wait};
pub use link::{Link, ROUND};
pub use real_cell::api;
pub use real_protocol::*;

#[allow(unused_attributes)]
#[path = "../../../views/afar/src/main.rs"]
mod afar;
#[allow(unused_attributes)]
#[path = "../../../services/display/src/main.rs"]
mod display;
/// The real one, on the channels of the small kernel.
#[allow(dead_code)]
#[path = "../../../sdk/protocol/src/link.rs"]
mod link;
#[allow(unused_attributes)]
#[path = "../../../services/remote/src/main.rs"]
mod remote;

#[macro_export]
macro_rules! main {
    ($main:path, heap: $bytes:expr) => {
        pub fn start() {
            $main()
        }
    };
}

#[macro_export]
macro_rules! log {
    ($($part:tt)*) => { $crate::log_line(format!($($part)*)) };
}
