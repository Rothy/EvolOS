//! The file of the list as a whole, for tools on a PC. EvolOS itself leaves it
//! to the storage.

use alloc::{string::String, vec::Vec};
use core::net::SocketAddr;
use evolos_device::PublicKey;
use evolos_saved::{DEVICES, Record};
use evolos_secure::Identity;

use crate::{Devices, NotAdded};

pub struct ListFile {
    /// Which half of the file has the newest list.
    half: usize,
    record: Record,
    devices: Devices,
}

/// What to write, and where in the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub start: usize,
    pub data: Vec<u8>,
}

impl ListFile {
    /// `None` if this is no list, or one of another version.
    pub fn read(data: &[u8]) -> Option<ListFile> {
        if data.len() != DEVICES.bytes() {
            return None;
        }
        let halves = data.chunks(DEVICES.half).enumerate();
        let (half, record) = halves
            .filter_map(|(half, data)| Some((half, Record::read(data, DEVICES.most)?)))
            .max_by_key(|(_, record)| record.counter)?;
        let mut devices = Devices::default();
        devices.load(&record.content).ok()?;
        Some(ListFile {
            half,
            record,
            devices,
        })
    }

    /// The public key of this EvolOS. It has one after its first start.
    pub fn own_key(&self) -> Option<PublicKey> {
        let private = self.devices.private_key()?;
        Some(PublicKey(*Identity::from_private(private).public()))
    }

    /// The key with which this EvolOS signs firmware for its devices.
    pub fn publisher(&self) -> Option<PublicKey> {
        let publisher = self.devices.publisher()?;
        Some(PublicKey(publisher.public()))
    }

    /// Adds a device. The older half is written, so that a stick that is pulled
    /// out too early keeps the other one.
    pub fn add(
        mut self,
        key: PublicKey,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Change, NotAdded> {
        self.devices.add(key, name, addresses)?;
        let record = Record {
            id: self.record.id,
            counter: self.record.counter + 1,
            content: self.devices.save(),
        };
        Ok(Change {
            start: (1 - self.half) * DEVICES.half,
            data: record.write(DEVICES.most).ok_or(NotAdded::Full)?,
        })
    }

    /// What each device is called.
    pub fn names(&self) -> Vec<(PublicKey, String)> {
        self.devices.names()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{vec, vec::Vec};

    #[test]
    fn a_device_is_added_and_the_old_list_stays() {
        let mut devices = Devices::default();
        devices.set_private_key([7; 32]);
        let record = Record {
            id: [3; 16],
            counter: 5,
            content: devices.save(),
        };
        let mut file = record.write(DEVICES.most).unwrap();
        assert!(ListFile::read(&file).is_none(), "too short");
        file.resize(DEVICES.bytes(), 0);
        let own = ListFile::read(&file).unwrap().own_key().unwrap();
        assert_ne!(own, PublicKey([7; 32]), "never the private one");

        let place: Vec<SocketAddr> = vec!["192.168.1.40:48630".parse().unwrap()];
        let lamp = PublicKey([9; 32]);
        let list = ListFile::read(&file).unwrap();
        let change = list.add(lamp, "Lamp", &place).unwrap();
        assert_eq!(change.start, DEVICES.half);
        file[change.start..][..change.data.len()].copy_from_slice(&change.data);

        let again = || ListFile::read(&file).unwrap();
        assert_eq!(again().names(), [(lamp, "Lamp".into())]);
        assert_eq!(again().own_key(), Some(own));
        assert_eq!((again().record.counter, again().record.id), (6, [3; 16]));
        assert_eq!(Record::read(&file, DEVICES.most), Some(record));
        assert_eq!(again().add(lamp, "Other", &place), Err(NotAdded::Known));
        let other = PublicKey([8; 32]);
        assert_eq!(again().add(other, "Lamp", &place), Err(NotAdded::Name));
        assert_eq!(again().add(other, "Fan", &place).unwrap().start, 0);
    }

    #[test]
    fn without_a_first_start_there_is_no_key() {
        let record = Record {
            id: [3; 16],
            counter: 1,
            content: Vec::new(),
        };
        let mut file = record.write(DEVICES.most).unwrap();
        file.resize(DEVICES.bytes(), 0);
        assert_eq!(ListFile::read(&file).unwrap().own_key(), None);
    }
}
