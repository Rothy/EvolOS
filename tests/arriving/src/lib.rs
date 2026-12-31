//! From plugging in a new device to its first value, and from one Wi-Fi to another: the
//! chat, and the main programs of the cells `devices`, `keys`, `wifi` and `automate`, on a
//! small kernel in memory. The list of the manager of the cells says who talks to whom.
//! Played here are only the drivers, the stick, the network and the person. The device
//! runs the code of a real one.
#![cfg(test)]

extern crate alloc;

// Each `src/main.rs` finds these in place of the real ones.
extern crate evolos_cell as real_cell;
extern crate evolos_protocol as real_protocol;
extern crate self as evolos_cell;
extern crate self as evolos_protocol;
extern crate self as evolos_random;

mod home;
/// The same as for the tests of `devices`.
#[path = "../../devices/src/kernel.rs"]
mod kernel;
mod numbers;
mod pc;
mod sensor;
mod tests;

pub use kernel::{Handle, log_line, now, wait};
pub use link::{Link, ROUND};
pub use numbers::{fill, use_seed};
pub use real_cell::api;
pub use real_protocol::*;

#[allow(unused_attributes)]
#[path = "../../../services/automate/src/main.rs"]
mod automate;
#[allow(unused_attributes)]
#[path = "../../../services/devices/src/main.rs"]
mod devices;
#[allow(unused_attributes)]
#[path = "../../../services/keys/src/main.rs"]
mod keys_cell;
/// The real one, on the channels of the small kernel.
#[allow(dead_code)]
#[path = "../../../sdk/protocol/src/link.rs"]
mod link;
#[allow(unused_attributes)]
#[path = "../../../services/wifi/src/main.rs"]
mod wifi_cell;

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
