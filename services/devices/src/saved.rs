//! The list as it is on the stick. A person or another PC can write to the
//! stick, so everything is checked again when it comes back.

use alloc::{string::String, vec::Vec};
use core::net::SocketAddr;
use evolos_device::{Function, PublicKey, Rights};
use evolos_protocol::{Said, Tag, Updates};
use evolos_secure::Identity;
use evolos_unit::{FirstUnit, Unit, Unreadable};
use serde::{Deserialize, Serialize};

use crate::wifi_rules::SavedRule;

/// Changes when an older EvolOS could not read the list any more.
const VERSION: u8 = 1;
/// Has a unit with one manager behind the list. Only read.
const WITH_FIRST_UNIT: u8 = 2;
/// Has a unit behind the list. An older EvolOS must not change such a list,
/// because it would lose the unit, so it does not understand it.
const WITH_UNIT: u8 = 3;
/// Has a unit or none, and then what a person decided about updates.
const WITH_UPDATES: u8 = 4;
/// The same, and then the key that signs firmware for the devices of a unit.
const WITH_PUBLISHER: u8 = 5;
/// The same, but with that key or without one, and then the introductions.
const WITH_INTRODUCTIONS: u8 = 6;
/// The same, and then which Wi-Fi the devices should use. Only after a person said it.
const WITH_WIFI_RULES: u8 = 7;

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
    /// Behind the unit, and only if there is something in it.
    #[serde(skip)]
    pub updates: SavedUpdates,
    /// Private, and only in a unit: all of its managers sign with this one,
    /// because the devices learn a new one only over the cable.
    #[serde(skip)]
    pub publisher: Option<[u8; 32]>,
    /// Behind all of it, and only if there are any.
    #[serde(skip)]
    pub introductions: Vec<SavedIntroduction>,
    /// The last thing, and only if there are any. Names of networks and no passwords.
    #[serde(skip)]
    pub wifi_rules: Vec<SavedRule>,
}

/// About new firmware for the devices.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedUpdates {
    /// Only what is not usual.
    pub chosen: Vec<(PublicKey, Updates)>,
    /// Versions that did not work, with their chip.
    pub bad: Vec<(String, String)>,
    /// The device that starts with this version now.
    pub trying: Option<(PublicKey, String)>,
}

/// One device may use one output of another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedIntroduction {
    pub asks: PublicKey,
    pub name: String,
    pub acts: PublicKey,
    pub function: String,
    pub state: SavedState,
}

/// Not the one of the messages, because the order counts on every stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedState {
    Beginning,
    Known,
    Lost,
    Ending { asks: bool, acts: bool },
}

impl SavedList {
    pub fn write(&self, unit: Option<&Unit>) -> Vec<u8> {
        const FINE: &str = "a list can always be written";
        let has_updates = self.updates != SavedUpdates::default();
        let version = match unit {
            _ if !self.wifi_rules.is_empty() => WITH_WIFI_RULES,
            _ if !self.introductions.is_empty() => WITH_INTRODUCTIONS,
            _ if self.publisher.is_some() => WITH_PUBLISHER,
            _ if has_updates => WITH_UPDATES,
            Some(_) => WITH_UNIT,
            None => VERSION,
        };
        let mut data = Vec::from([version]);
        data.extend(postcard::to_allocvec(self).expect(FINE));
        if !self.wifi_rules.is_empty() {
            let more = (
                unit,
                &self.updates,
                &self.publisher,
                &self.introductions,
                &self.wifi_rules,
            );
            data.extend(postcard::to_allocvec(&more).expect(FINE));
        } else if !self.introductions.is_empty() {
            let more = (unit, &self.updates, &self.publisher, &self.introductions);
            data.extend(postcard::to_allocvec(&more).expect(FINE));
        } else if let Some(publisher) = &self.publisher {
            let more = (unit, &self.updates, publisher);
            data.extend(postcard::to_allocvec(&more).expect(FINE));
        } else if has_updates {
            let more = (unit, &self.updates);
            data.extend(postcard::to_allocvec(&more).expect(FINE));
        } else if let Some(unit) = unit {
            data.extend(postcard::to_allocvec(unit).expect(FINE));
        }
        data
    }

    /// Nothing at all is a new list. One that this EvolOS does not understand must
    /// stay as it is, because a newer EvolOS may have written it.
    pub fn read(data: &[u8]) -> Result<(SavedList, Option<Unit>), Unreadable> {
        match data.split_first() {
            None => {
                let list = SavedList {
                    private_key: None,
                    folders: Vec::new(),
                    devices: Vec::new(),
                    updates: SavedUpdates::default(),
                    publisher: None,
                    introductions: Vec::new(),
                    wifi_rules: Vec::new(),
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
            Some((
                version
                @ (&WITH_UPDATES | &WITH_PUBLISHER | &WITH_INTRODUCTIONS | &WITH_WIFI_RULES),
                data,
            )) => {
                let (list, more) = postcard::take_from_bytes(data).map_err(|_| Unreadable)?;
                let mut list: SavedList = list;
                let unit: Option<Unit>;
                match *version {
                    WITH_UPDATES => (unit, list.updates) = whole(more)?,
                    WITH_PUBLISHER => {
                        let publisher;
                        (unit, list.updates, publisher) = whole(more)?;
                        list.publisher = Some(publisher);
                    }
                    WITH_INTRODUCTIONS => {
                        (unit, list.updates, list.publisher, list.introductions) = whole(more)?;
                    }
                    _ => {
                        (
                            unit,
                            list.updates,
                            list.publisher,
                            list.introductions,
                            list.wifi_rules,
                        ) = whole(more)?;
                    }
                }
                if unit.as_ref().is_some_and(|unit| !unit.is_valid()) {
                    return Err(Unreadable);
                }
                Ok((list, unit))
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
