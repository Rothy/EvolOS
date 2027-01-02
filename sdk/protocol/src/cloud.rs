//! Models on the internet, and the keys that open them. Only the cell `keys`
//! ever sees a key. Everybody else names a provider and a model.

use alloc::{string::String, vec::Vec};
use core::fmt;
use serde::{Deserialize, Serialize};

use crate::{KnownWifi, MAX_MODEL_NAME, PostEvent, RemoteModel, WifiLogin};

/// A company that answers for its models on the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Cloud {
    Mistral,
    /// Microsoft Foundry, formerly Azure AI Foundry.
    Foundry,
    /// Claude in Microsoft Foundry. Anthropic runs it, with terms of its own.
    Claude,
}

pub const MISTRAL_SERVER: &str = "api.mistral.ai";

/// Every resource in Foundry has a name of its own below one of these.
const FOUNDRY_SERVERS: [&str; 3] = [
    ".openai.azure.com",
    ".services.ai.azure.com",
    ".cognitiveservices.azure.com",
];
/// Only there are Claude and the lists of what a project has.
const FOUNDRY_PROJECTS: &str = FOUNDRY_SERVERS[1];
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
            Cloud::Claude => server.strip_suffix(FOUNDRY_PROJECTS).is_some_and(is_label),
        }
    }
}

/// Whether projects in Foundry can have this name. It goes into an address.
pub fn is_project(name: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    (1..=MAX_MODEL_NAME).contains(&name.len())
        && name.bytes().all(is_letter)
        && !name.starts_with('.')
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
    /// The server has to belong to [`Cloud::Claude`].
    Claude {
        server: String,
    },
    /// The list of the models in a project, which wants no question. The
    /// server has to belong to [`Cloud::Claude`], the name to [`is_project`].
    Models {
        server: String,
        project: String,
    },
}

/// Most models with a key at once, see also [`has_room`].
pub const MAX_CLOUD_MODELS: usize = 32;

/// Whether a list of models with one more of this name fits into a message.
pub fn has_room(models: &[RemoteModel], name: &str) -> bool {
    const MOST: usize = 960;
    /// Its length and its server.
    const REST: usize = 4;
    let size = |name: &str| name.len() + REST;
    let all: usize = models.iter().map(|model| size(&model.name)).sum();
    models.len() < MAX_CLOUD_MODELS && all + size(name) <= MOST
}

/// The program asks the cell `keys`. Only a person may cause this.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeysRequest {
    /// Opens the file with this passphrase. Takes some seconds. If it is open already, this
    /// only says whether the passphrase is right.
    Open(String),
    /// Asks the projects again which models they have.
    Look,
    /// Makes a file for the keys, if there is none. Its passphrase has at least
    /// [`MIN_PASSPHRASE`] letters. Takes some seconds.
    Create(String),
    /// Devices may have the password of this network from now on, until this cell or
    /// EvolOS ends. The answer is a [`KeysEvent::Let`] with this number.
    LetDevices {
        id: u32,
        name: String,
        /// What the person typed for devices. It counts more than the file, but it gets
        /// there only once a device joined with it. Without it, the password is one of
        /// those in [`KeysEvent::Networks`].
        password: Option<String>,
    },
}

/// Says nothing about a passphrase, a network or its password, wherever this is
/// printed.
impl fmt::Debug for KeysRequest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            KeysRequest::Open(_) => "Open",
            KeysRequest::Look => "Look",
            KeysRequest::Create(_) => "Create",
            KeysRequest::LetDevices { .. } => "LetDevices",
        })
    }
}

/// Most bytes in a passphrase.
pub const MAX_PASSPHRASE: usize = 800;
/// Fewest letters in the passphrase of a new file.
pub const MIN_PASSPHRASE: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeysEvent {
    /// Sent first, after every change and after every request.
    State(KeysState),
    /// Models that can answer now, as in the file.
    Models(Vec<RemoteModel>),
    /// The passphrase does not open the file.
    WrongPassphrase,
    /// The passphrase of the last [`KeysRequest::Open`] is right.
    Proven,
    /// The provider answered a question with this status of HTTP.
    Answered { cloud: Cloud, status: u16 },
    /// Sent with every state.
    List(ModelList),
    /// Sent with every state.
    Keeping(Keeping),
    /// The networks that a device can use: those in the file while it is open, and what
    /// was typed since the start. Sent first and after every change, before the state
    /// that belongs to it. At most [`crate::MAX_NETWORKS`], in parts of at most
    /// [`crate::NETWORKS_PER_MESSAGE`].
    Networks {
        /// Forgets all networks before.
        first: bool,
        networks: Vec<KnownWifi>,
        last: bool,
    },
    /// The answer to the [`KeysRequest::LetDevices`] with this number. False: the
    /// password is not known now, or no device takes it, see [`WifiLogin::for_device`].
    /// Without an answer, this cell has ended and nothing was let.
    Let { id: u32, is_let: bool },
}

/// How far passwords of Wi-Fi networks are on their way into the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keeping {
    #[default]
    Nothing,
    /// The person has to open the file first, or to make one.
    Waiting,
    Saving,
    Saved,
    /// The file is as before.
    Failed(KeepProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeepProblem {
    /// Something in the file is unusual, and a change could damage it.
    NotUnderstood,
    /// See [`MAX_KEY_FILE`].
    TooLarge,
    /// The storage did not write it.
    Disk,
    /// This PC offers no secure random numbers.
    Random,
    /// There is not enough of it to make a file.
    Memory,
}

/// How far the lists are that projects give of their models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelList {
    /// No key belongs to a project.
    #[default]
    None,
    Looking,
    Ready,
    Failed(ListProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListProblem {
    /// The key is not accepted.
    Refused,
    /// There is no such project.
    Missing,
    /// There was no answer, or none that EvolOS understands.
    Unreachable,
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
/// The file as it was before EvolOS changed it last.
pub const OLD_KEY_FILE: &str = "keys-old.kdbx";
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
    /// Whether the disk has the file of the last [`KeyFileRequest`] now. If
    /// not, the one before is still there.
    Saved(bool),
    /// This start follows a restart from far away. The password is gone from the disk,
    /// or goes as soon as a new version works. Every new cell `keys` gets it until the
    /// PC is off.
    AfterRestart(WifiLogin),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyFileRequest {
    /// Replaces [`KEY_FILE`], which stays as [`OLD_KEY_FILE`].
    Save {
        /// The CRC-32 of the file that this one was made from. Another file on
        /// the disk is left alone. Without a file, it is that of no bytes.
        base: u32,
        /// In parts of at most [`crate::MAX_TEXT`] bytes.
        data: Vec<u8>,
        last: bool,
    },
    /// From the cell `wifi`: the next start needs it, and only that one. The storage
    /// answers the manager with [`crate::ToManager::WifiKept`].
    ForRestart(Option<WifiLogin>),
}

/// Says nothing about the content, wherever this is printed.
impl fmt::Debug for KeyFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            KeyFileRequest::Save { .. } => "Save",
            KeyFileRequest::ForRestart(_) => "ForRestart",
        })
    }
}

/// The picker asks a model on the internet. There is one question at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudRequest {
    /// Ends the question before. `size` bytes of JSON follow as
    /// [`CloudRequest::Data`], at most [`crate::MAX_POST_WITH_PHOTO`].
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
                Cloud::Foundry | Cloud::Claude => Cloud::Mistral,
            };
            assert!(!other.has_server(server), "{server}");
            let has_claude = server.ends_with(".services.ai.azure.com");
            assert_eq!(Cloud::Claude.has_server(server), has_claude, "{server}");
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

    #[test]
    fn the_name_of_a_project_stays_in_its_place() {
        let long = "a".repeat(MAX_MODEL_NAME);
        for name in ["a", "My-project_1.2", &long] {
            assert!(is_project(name), "{name}");
        }
        let too_long = long.clone() + "a";
        for name in [
            "", ".", "..", "a/b", "a b", "a?b", "a#b", "a%2f", "ä", "a\r\n", &too_long,
        ] {
            assert!(!is_project(name), "{name}");
        }
    }

    #[test]
    fn a_passphrase_is_never_printed() {
        let open = KeysRequest::Open("secret".into());
        assert_eq!(alloc::format!("{open:?}"), "Open");
    }
}
