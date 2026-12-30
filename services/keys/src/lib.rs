//! Keeps the keys for models on the internet. They come from a file on the
//! stick that a passphrase opens, and leave only towards their provider. Passwords
//! of Wi-Fi networks also go into it.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod entries;
mod handing;
pub mod kdbx;
mod keys;
mod list;
mod saving;

pub use keys::{Input, Keys, Output};
