//! Files from the internet, and the connections they come through.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// Asks the fetcher for files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FetchRequest {
    /// An address that begins with `https://`, at most [`crate::MAX_TEXT`]
    /// bytes. Ends the file before, because there is one at a time.
    Get {
        id: u32,
        address: String,
    },
    Stop,
    /// Like [`FetchRequest::Get`], but without the first bytes of the file.
    GetRest {
        id: u32,
        address: String,
        start: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FetchEvent {
    /// The server proved who it is and has the file. So many bytes follow.
    Found {
        id: u32,
        size: u64,
    },
    Data {
        id: u32,
        data: Vec<u8>,
    },
    /// The file is complete.
    Done {
        id: u32,
    },
    Failed {
        id: u32,
        problem: FetchProblem,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FetchProblem {
    /// Nothing EvolOS can or may use.
    Address,
    Unreachable,
    /// The processor offers no numbers that nobody can guess.
    Random,
    /// By the clock of this PC, the certificate of the server is not valid.
    Date,
    /// The server could not prove who it is.
    Identity,
    /// The server proved who it is, but gives no file. Says why as in HTTP.
    Refused(u16),
    /// The connection ended too early, or the answer makes no sense.
    Broken,
    /// This PC has no address in a network.
    Offline,
}

/// The program numbers its connections and uses no number twice. The network
/// answers with [`crate::ConnectionEvent`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InternetRequest {
    /// Works only for the few servers that EvolOS uses, and only for
    /// encrypted connections.
    Open {
        id: u32,
        server: String,
    },
    /// At most [`crate::MAX_TEXT`] bytes.
    Send {
        id: u32,
        data: Vec<u8>,
    },
    Close {
        id: u32,
    },
}
