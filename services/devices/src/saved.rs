//! The list as it is on the stick. A person or another PC can write to the
//! stick, so everything is checked again when it comes back.

use alloc::{string::String, vec::Vec};
use core::net::SocketAddr;
use evolos_device::{Function, PublicKey, Rights};
use evolos_protocol::{Said, Tag};
use evolos_secure::Identity;
use serde::{Deserialize, Serialize};

use crate::unit::{FirstUnit, Unit};

/// Changes when an older EvolOS could not read the list any more.
const VERSION: u8 = 1;
/// Has a unit with one manager behind the list. Only read.
const WITH_FIRST_UNIT: u8 = 2;
/// Has a unit behind the list. An older EvolOS must not change such a list,
/// because it would lose the unit, so it does not understand it.
const WITH_UNIT: u8 = 3;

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
    pub fn write(&self, unit: Option<&Unit>) -> Vec<u8> {
        const FINE: &str = "a list can always be written";
        let version = if unit.is_some() { WITH_UNIT } else { VERSION };
        let mut data = Vec::from([version]);
        data.extend(postcard::to_allocvec(self).expect(FINE));
        if let Some(unit) = unit {
            data.extend(postcard::to_allocvec(unit).expect(FINE));
        }
        data
    }

    /// Nothing at all is a new list.
    pub fn read(data: &[u8]) -> Result<(SavedList, Option<Unit>), Unreadable> {
        match data.split_first() {
            None => {
                let list = SavedList {
                    private_key: None,
                    folders: Vec::new(),
                    devices: Vec::new(),
                };
                Ok((list, None))
            }
            Some((&VERSION, list)) => match postcard::take_from_bytes(list) {
                Ok((list, [])) => Ok((list, None)),
                _ => Err(Unreadable),
            },
            Some((version @ (&WITH_UNIT | &WITH_FIRST_UNIT), data)) => {
                let (list, unit) = postcard::take_from_bytes(data).map_err(|_| Unreadable)?;
                let list: SavedList = list;
                let unit = if *version == WITH_UNIT {
                    whole::<Unit>(unit)?
                } else {
                    let me = Identity::from_private(list.private_key.ok_or(Unreadable)?);
                    whole::<FirstUnit>(unit)?.into_unit(PublicKey(*me.public()))
                };
                if !unit.is_valid() {
                    return Err(Unreadable);
                }
                Ok((list, Some(unit)))
            }
            Some(_) => Err(Unreadable),
        }
    }
}

fn whole<'a, T: Deserialize<'a>>(data: &'a [u8]) -> Result<T, Unreadable> {
    match postcard::take_from_bytes(data) {
        Ok((value, [])) => Ok(value),
        _ => Err(Unreadable),
    }
}
