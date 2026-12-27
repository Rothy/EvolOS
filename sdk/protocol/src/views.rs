//! The views of the user, which stay when the PC is off.

use crate::Saving;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Only the program knows what a view consists of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewsRequest {
    /// Replaces what the place holds. Not before [`ViewsEvent::AllSent`]. In
    /// parts of at most [`crate::MAX_TEXT`] bytes.
    Save {
        place: u8,
        data: Vec<u8>,
        last: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewsEvent {
    /// Saved earlier. In parts of at most [`crate::MAX_TEXT`] bytes.
    Content {
        place: u8,
        data: Vec<u8>,
        last: bool,
    },
    /// Every saved view was sent. Never comes if they cannot be saved.
    AllSent,
    /// Comes after every change of it.
    Saving(Saving),
}
