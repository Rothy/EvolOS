//! Files of web pages. They come through a cell of their own, because their
//! servers are chosen by a person and not by EvolOS.

use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

use crate::{FetchProblem, is_cloud};

/// Most letters of a kind of file.
pub const MAX_KIND: usize = 60;
/// Most letters of a kind of content that a page sends.
pub const MAX_CONTENT_KIND: usize = 100;
/// Most bytes that a page sends. The network and the messages on the way to it
/// hold about twice as much.
pub const MAX_CONTENT: usize = 64 << 10;
/// Most bytes of the cookies for one request.
pub const MAX_COOKIES: usize = 8 << 10;
/// Most letters of the name of a server.
const MAX_SITE: usize = 253;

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
    /// Prepares a request with more than an address. It goes out with
    /// [`WebRequest::Send`].
    Begin {
        id: u32,
        address: String,
        /// What the content is, at most [`MAX_CONTENT_KIND`] letters. Empty if
        /// there is none.
        kind: String,
    },
    /// The site whose page sends the content, like `https://example.com`.
    Origin(String),
    /// Part of the cookies, all together at most [`MAX_COOKIES`] bytes.
    Cookies(String),
    /// Part of the content, all together at most [`MAX_CONTENT`] bytes.
    Content(Vec<u8>),
    Send,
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
    /// The server wants this cookie to be kept. Comes before what else it says.
    Cookie {
        id: u32,
        text: String,
        /// The next message goes on with it.
        has_more: bool,
    },
    /// Like [`WebEvent::Moved`], but the content has to be sent there again.
    Again {
        id: u32,
        address: String,
    },
}

/// Whether a person can agree to load pages from this server and from what is
/// below it. That is never a number and never a server that takes keys.
pub fn is_site(name: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    let is_label = |label: &str| (1..=63).contains(&label.len()) && label.bytes().all(is_letter);
    let last = name.rsplit('.').next().unwrap_or("");
    name.len() <= MAX_SITE
        && name.contains('.')
        && name.split('.').all(is_label)
        && !last.bytes().all(|byte| byte.is_ascii_digit())
        && !is_cloud(name)
}

pub fn is_in_site(server: &str, site: &str) -> bool {
    let below = server.strip_suffix(site);
    is_site(server) && below.is_some_and(|below| below.is_empty() || below.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_TEXT, link::encode};
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn a_site_is_a_name_and_what_is_below_it() {
        for name in [
            "example.com",
            "a.b-c.example",
            "xn--bcher-kva.example",
            "1.fm",
        ] {
            assert!(is_site(name) && is_in_site(name, name), "{name}");
        }
        for name in [
            "",
            "router",
            "Example.com",
            "example.com.",
            ".example.com",
            "a..b",
            "192.168.1.1",
            "example.com:80",
            "api.mistral.ai",
            "a.openai.azure.com",
            "a.services.ai.azure.com",
            &format!("{}.com", "x".repeat(64)),
            &"x.".repeat(200),
        ] {
            assert!(!is_site(name) && !is_in_site(name, name), "{name}");
        }
        assert!(is_in_site("img.example.com", "example.com"));
        assert!(!is_in_site("badexample.com", "example.com"));
        assert!(!is_in_site("example.com", "www.example.com"));
        assert!(!is_in_site("example.com.evil.test", "example.com"));
    }

    #[test]
    fn the_longest_messages_fit() {
        let text = "x".repeat(MAX_TEXT);
        let get = WebRequest::Get {
            id: u32::MAX,
            address: text.clone(),
        };
        assert!(encode(&get).len() <= MAX_MESSAGE);
        let begin = WebRequest::Begin {
            id: u32::MAX,
            address: text.clone(),
            kind: "x".repeat(MAX_CONTENT_KIND),
        };
        assert!(encode(&begin).len() <= MAX_MESSAGE);
        let events = [
            WebEvent::Data {
                id: u32::MAX,
                data: vec![0xFF; MAX_TEXT],
            },
            WebEvent::Moved {
                id: u32::MAX,
                address: text.clone(),
            },
            WebEvent::Cookie {
                id: u32::MAX,
                text,
                has_more: true,
            },
        ];
        assert!(
            events
                .iter()
                .all(|event| encode(event).len() <= MAX_MESSAGE)
        );
    }
}
