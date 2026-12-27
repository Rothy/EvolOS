//! Versions of EvolOS: the signed list that describes one, where it lies on the
//! stick, and which one starts. See `docs/adr/0049-updates.md`.
//!
//! The list and its signature know nothing about EvolOS itself, so that lists
//! of drivers can use them too.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod choice;
mod list;
mod place;
#[cfg(feature = "signatures")]
mod signature;

pub use choice::{
    CHOICE, Choice, Place, Trial, base, options, read_choice, read_options, write_choice,
};
pub use list::{File, Growing, LIST_FILE, List, MAX_FILE_BYTES, MAX_FILES, MAX_LIST, Sum, sum};
pub use place::{FOLDER, KERNEL, MANAGER, PLACE_BYTES, PLACE_FILES, Shape, head, read_head};
#[cfg(feature = "signatures")]
pub use signature::{NAMESPACE, PublicKey, Refusal, open};
