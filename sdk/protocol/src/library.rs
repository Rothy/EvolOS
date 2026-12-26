//! Language models that can run on this PC.

use alloc::string::String;
use serde::{Deserialize, Serialize};

/// Most models in the list.
pub const MAX_OFFERS: usize = 24;

/// Longest id of a model: small letters, digits, points and hyphens.
pub const MAX_OFFER_ID: usize = 32;

/// Longest name, license and source of a model.
pub const MAX_OFFER_TEXT: usize = 80;

/// Longest description of a model.
pub const MAX_OFFER_ABOUT: usize = 200;

pub fn is_offer_id(id: &str) -> bool {
    let is_allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-');
    (1..=MAX_OFFER_ID).contains(&id.len()) && id.bytes().all(is_allowed)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryRequest {
    /// Asks the repository for a newer list.
    Refresh,
    /// Loads a model onto the stick. Only after the user agreed to its size
    /// and source. One at a time.
    Get { id: String },
    /// Ends the loading and forgets what is there.
    Stop,
    /// Runs this model now and after every start.
    Use { id: String },
    /// Makes room on the stick. Not for the model that runs, nor for the one
    /// that came with EvolOS.
    Remove { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryEvent {
    /// A list begins and replaces the one before. So many models follow.
    List {
        count: u8,
        /// It came from the repository just now, not with EvolOS.
        is_new: bool,
    },
    Offer(ModelOffer),
    /// Replaces what the offer said.
    State {
        id: String,
        state: ModelState,
    },
    /// Free room on the stick for more models, in bytes.
    Room(u64),
}

/// A model from the list, the smallest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOffer {
    pub id: String,
    pub name: String,
    /// One sentence for people who know no models.
    pub about: String,
    pub license: String,
    /// The server that has the file.
    pub source: String,
    pub bytes: u64,
    /// The PC needs that much memory altogether.
    pub memory_mib: u32,
    pub state: ModelState,
    /// It came with EvolOS and stays.
    pub is_included: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelState {
    /// Can be loaded.
    Offered,
    /// So many bytes are on the stick.
    Loading {
        done: u64,
    },
    /// All bytes are there and are being compared with the list.
    Checking,
    OnStick,
    /// Was chosen and takes over in a moment.
    Next,
    Running,
    Failed(LibraryProblem),
    /// Its file on the stick has another size than the one in the list. It
    /// can be used, and loading it again replaces it.
    Outdated {
        /// Size of the old file.
        bytes: u64,
    },
    /// The network or the server is away. So many bytes are on the stick, and
    /// the loading goes on by itself.
    Waiting {
        done: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryProblem {
    /// The network or the server.
    Unreachable,
    /// Not the file that the list names.
    WrongFile,
    NoRoom,
    /// The stick cannot be read or written.
    Stick,
    /// It was chosen, but this PC has too little memory for it.
    Memory,
    /// It was chosen, but its file is missing or cannot be read.
    Damaged,
    /// By the clock of this PC, the server cannot prove who it is.
    Clock,
    /// The server no longer has the file.
    Gone,
}
