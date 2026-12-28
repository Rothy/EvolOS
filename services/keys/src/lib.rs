//! Keeps the keys for models on the internet. They come from a file on the
//! stick that a passphrase opens, and leave only towards their provider.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod entries;
pub mod kdbx;
mod keys;
mod list;

pub use keys::{Input, Keys, Output};
