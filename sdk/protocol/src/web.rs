//! Files of web pages. They come through a cell of their own, because their
//! servers are chosen by a person and not by EvolOS.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

use crate::FetchProblem;

/// Most letters of a kind of file.
pub const MAX_KIND: usize = 60;

/// The program numbers its files and uses no number twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebRequest {
    /// An address that begins with `https://`, at most [`crate::MAX_TEXT`]
    /// bytes. Ends the file before, because there is one at a time.
    Get {
        id: u32,
        address: String,
    },
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebEvent {
    /// The server proved who it is and has the file.
    Found {
        id: u32,
        /// What the server says it is, like `text/html`, in small letters.
        kind: String,
    },
    Data {
        id: u32,
        data: Vec<u8>,
    },
    Done {
        id: u32,
    },
    /// The file is at another address. Whether that one may be used is not for
    /// this cell to decide.
    Moved {
        id: u32,
        address: String,
    },
    Failed {
        id: u32,
        problem: FetchProblem,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_TEXT, link::encode};
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn the_longest_messages_fit() {
        let text = "x".repeat(MAX_TEXT);
        let get = WebRequest::Get {
            id: u32::MAX,
            address: text.clone(),
        };
        assert!(encode(&get).len() <= MAX_MESSAGE);
        let events = [
            WebEvent::Data {
                id: u32::MAX,
                data: vec![0xFF; MAX_TEXT],
            },
            WebEvent::Moved {
                id: u32::MAX,
                address: text,
            },
        ];
        assert!(
            events
                .iter()
                .all(|event| encode(event).len() <= MAX_MESSAGE)
        );
    }
}
