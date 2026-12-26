//! Models on the internet, and the keys that open them. Only the cell `keys`
//! ever sees a key. Everybody else names a provider and a model.

use alloc::{string::String, vec::Vec};
use core::fmt;
use serde::{Deserialize, Serialize};

use crate::{PostEvent, RemoteModel};

/// A company that answers for its models on the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Cloud {
    Mistral,
    /// Microsoft Foundry, formerly Azure AI Foundry.
    Foundry,
}

pub const MISTRAL_SERVER: &str = "api.mistral.ai";

/// Every resource in Foundry has a name of its own below one of these.
const FOUNDRY_SERVERS: [&str; 3] = [
    ".openai.azure.com",
    ".services.ai.azure.com",
    ".cognitiveservices.azure.com",
];
/// Longest part of a server name between two dots.
const LONGEST_LABEL: usize = 63;

impl Cloud {
    /// Whether this server belongs to the provider.
    pub fn has_server(self, server: &str) -> bool {
        match self {
            Cloud::Mistral => server == MISTRAL_SERVER,
            Cloud::Foundry => FOUNDRY_SERVERS
                .iter()
                .any(|end| server.strip_suffix(end).is_some_and(is_label)),
        }
    }
}

/// Whether models of a provider answer there. Such a server gets a key, so
/// nothing else may be asked of it.
pub fn is_cloud(server: &str) -> bool {
    [Cloud::Mistral, Cloud::Foundry]
        .iter()
        .any(|cloud| cloud.has_server(server))
}

fn is_label(label: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    (1..=LONGEST_LABEL).contains(&label.len())
        && label.bytes().all(is_letter)
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// Where a question to a model can be sent to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudPlace {
    Mistral,
    /// The server has to belong to [`Cloud::Foundry`].
    Foundry {
        server: String,
    },
}

/// Most models with a key at once.
pub const MAX_CLOUD_MODELS: usize = 8;

/// The program asks the cell `keys`. Only a person may cause this.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeysRequest {
    /// Opens the file with this passphrase. Takes some seconds.
    Open(String),
}

/// Says nothing about the passphrase, wherever this is printed.
impl fmt::Debug for KeysRequest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Open")
    }
}

/// Most bytes in a passphrase.
pub const MAX_PASSPHRASE: usize = 800;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeysEvent {
    /// Sent first, after every change and after every request.
    State(KeysState),
    /// Models that can answer now, as in the file.
    Models(Vec<RemoteModel>),
    /// The passphrase does not open the file.
    WrongPassphrase,
    /// The provider answered a question with this status of HTTP.
    Answered { cloud: Cloud, status: u16 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeysState {
    /// The storage has not found the stick yet.
    #[default]
    Unknown,
    /// There is no file with keys on the stick.
    NoFile,
    Unusable(KeyFileFault),
    Locked,
    Open,
}

/// Why no passphrase can open the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyFileFault {
    Damaged,
    /// Another version of KDBX, or something in it that EvolOS cannot read.
    Unsupported,
    /// See [`MAX_KEY_FILE`].
    TooLarge,
    /// Opening it takes too much memory or time.
    TooCostly,
}

/// In the folder EVOLOS of the stick.
pub const KEY_FILE: &str = "keys.kdbx";
/// Most bytes in the file with the keys.
pub const MAX_KEY_FILE: usize = 128 << 10;

/// The storage tells the cell `keys` about [`KEY_FILE`], whenever it finds the
/// stick.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyFileEvent {
    /// In parts of at most [`crate::MAX_TEXT`] bytes.
    Content {
        data: Vec<u8>,
        last: bool,
    },
    Missing,
    TooLarge,
}

/// The picker asks a model on the internet. There is one question at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudRequest {
    /// Ends the question before. `size` bytes of JSON follow as
    /// [`CloudRequest::Data`], at most [`crate::MAX_POST`].
    Ask {
        id: u32,
        model: RemoteModel,
        size: u32,
    },
    /// At most [`crate::MAX_TEXT`] bytes.
    Data {
        id: u32,
        data: Vec<u8>,
    },
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudEvent {
    /// Models that can be asked now. Sent first and after every change.
    Models(Vec<RemoteModel>),
    Answer(PostEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_has_only_its_own_servers() {
        for (server, cloud) in [
            ("api.mistral.ai", Cloud::Mistral),
            ("my-resource.openai.azure.com", Cloud::Foundry),
            ("a1.services.ai.azure.com", Cloud::Foundry),
            ("a1.cognitiveservices.azure.com", Cloud::Foundry),
        ] {
            assert!(cloud.has_server(server) && is_cloud(server), "{server}");
            let other = match cloud {
                Cloud::Mistral => Cloud::Foundry,
                Cloud::Foundry => Cloud::Mistral,
            };
            assert!(!other.has_server(server), "{server}");
        }
        for server in [
            "",
            "mistral.ai",
            "api.mistral.ai.",
            "evil.api.mistral.ai",
            "API.mistral.ai",
            "openai.azure.com",
            ".openai.azure.com",
            "a.b.openai.azure.com",
            "evilopenai.azure.com",
            "a.openai.azure.com.example.com",
            "a.openai.azure.com:443",
            "a/x.openai.azure.com",
            "a@b.openai.azure.com",
            "A.openai.azure.com",
            "-a.openai.azure.com",
            "a-.openai.azure.com",
            "a.azure.com",
            "a.azurewebsites.net",
        ] {
            assert!(!is_cloud(server), "{server}");
        }
        let long = "a".repeat(64) + ".openai.azure.com";
        assert!(is_cloud(&long[1..]) && !is_cloud(&long));
    }
}
