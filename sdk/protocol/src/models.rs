//! Models that do not run on this PC, and the connections to other computers.

use alloc::{string::String, vec::Vec};
use core::net::{SocketAddr, SocketAddrV4};
use serde::{Deserialize, Serialize};

use crate::Cloud;

/// Where servers for models usually listen: Ollama, LM Studio, llama.cpp and
/// vLLM.
pub const MODEL_PORTS: [u16; 4] = [11434, 1234, 8080, 8000];

/// Longer names of models are left out.
pub const MAX_MODEL_NAME: usize = 100;

/// Most models that can be chosen at once.
pub const MAX_CHOSEN: usize = 5;

/// Who runs a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Server {
    /// A computer in the own network.
    Computer(SocketAddrV4),
    Cloud(Cloud),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteModel {
    pub server: Server,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelsRequest {
    /// Asks this server which models it has.
    Ask(SocketAddrV4),
    /// The user agreed to these models, the best one first. Replaces the list
    /// before. The model on this PC always comes last.
    Use(Vec<RemoteModel>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelsEvent {
    Found(RemoteModel),
    /// Whether a server works. Comes after its models.
    Server {
        server: SocketAddrV4,
        answers: bool,
    },
    /// Everything the search found has been asked.
    Searched,
}

/// The program numbers its connections and uses no number twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionRequest {
    /// Works only for servers that the user or a search of the user named.
    Open {
        id: u32,
        to: SocketAddrV4,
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

/// Opens connections to devices with EvolOS. The bytes are encrypted already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceConnectionRequest {
    /// Works only for the port of EvolOS Embedded and never leaves the home
    /// network.
    Open {
        id: u32,
        to: SocketAddr,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionEvent {
    /// The search found an open port that is usual for models.
    Found(SocketAddrV4),
    Searched,
    Opened {
        id: u32,
    },
    Data {
        id: u32,
        data: Vec<u8>,
    },
    /// The connection is over or did not come about.
    Closed {
        id: u32,
    },
    /// Like [`ConnectionEvent::Closed`], because this PC has no address in a
    /// network. Not for the picker.
    Offline {
        id: u32,
    },
}
