//! The list as it is on the stick. A person or another PC can write to the
//! stick, so everything is checked again when it comes back.

use alloc::{string::String, vec::Vec};
use core::net::SocketAddr;
use evolos_device::{Function, PublicKey, Rights};
use evolos_protocol::{Said, Tag};
use serde::{Deserialize, Serialize};

/// Changes when an older EvolOS could not read the list any more.
const VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
pub struct SavedDevice {
    pub key: PublicKey,
    pub name: String,
    pub rights: Rights,
    pub tags: Vec<Tag>,
    pub addresses: Vec<SocketAddr>,
    pub functions: Vec<(Function, Said)>,
}

#[derive(Serialize, Deserialize)]
pub struct SavedList {
    /// Of this EvolOS. It lies here without encryption, see the open questions
    /// in docs/adr/0027-device-management.md
    pub private_key: Option<[u8; 32]>,
    pub folders: Vec<String>,
    pub devices: Vec<SavedDevice>,
}

/// The stick has a list that this EvolOS does not understand. It must stay as
/// it is, because a newer EvolOS may have written it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

impl SavedList {
    pub fn write(&self) -> Vec<u8> {
        let mut data = Vec::from([VERSION]);
        let list = postcard::to_allocvec(self);
        data.extend(list.expect("a list can always be written"));
        data
    }

    /// Nothing at all is a new list.
    pub fn read(data: &[u8]) -> Result<SavedList, Unreadable> {
        match data.split_first() {
            None => Ok(SavedList {
                private_key: None,
                folders: Vec::new(),
                devices: Vec::new(),
            }),
            Some((&VERSION, list)) => match postcard::take_from_bytes(list) {
                Ok((list, [])) => Ok(list),
                _ => Err(Unreadable),
            },
            Some(_) => Err(Unreadable),
        }
    }
}
