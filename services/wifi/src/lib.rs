//! Joins Wi-Fi networks. It reads what strangers send, so it reaches nothing
//! but its driver.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod crypto;
mod frames;
mod handshake;
mod join;
mod nearby;
mod sae;
mod safety;
mod wifi;

use alloc::{rc::Rc, string::String};
use zeroize::Zeroizing;

pub use handshake::Random;
pub use wifi::{Input, Output, Wifi};

/// The password of a network.
type Secret = Rc<Zeroizing<String>>;
