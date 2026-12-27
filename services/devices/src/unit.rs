//! Several EvolOS can manage the same devices as a unit. One of them is active,
//! the others keep a copy of everything: docs/adr/0051-units.md

use alloc::{string::String, vec::Vec};
use evolos_device::PublicKey;
use evolos_protocol::{MAX_MANAGERS, unit_name};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    /// Tells it apart from another one with the same name.
    pub id: [u8; 16],
    pub name: String,
    pub version: Version,
    pub active: PublicKey,
    /// Also the active one.
    pub managers: Vec<Manager>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manager {
    pub key: PublicKey,
    /// Empty for the one that started the unit.
    pub name: String,
}

/// Of everything that the managers share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// Grows with every change of the active manager. Devices will obey only the
    /// manager with the highest one.
    pub number: u32,
    /// Grows with every change that the active manager makes.
    pub counter: u32,
    /// By chance. After a power cut, the active manager can have lost its last
    /// changes, and then it counts the same numbers once more.
    pub stamp: u32,
}

/// As the first EvolOS with units saved it, with only one manager.
#[derive(Deserialize)]
pub struct FirstUnit {
    id: [u8; 16],
    name: String,
    number: u32,
}

impl FirstUnit {
    pub fn into_unit(self, active: PublicKey) -> Unit {
        let version = Version {
            number: self.number,
            counter: 0,
            stamp: 0,
        };
        Unit::new(self.id, self.name, version, active)
    }
}

impl Unit {
    fn new(id: [u8; 16], name: String, version: Version, active: PublicKey) -> Unit {
        let first = Manager {
            key: active,
            name: String::new(),
        };
        Unit {
            id,
            name,
            version,
            active,
            managers: Vec::from([first]),
        }
    }

    /// The EvolOS with this key becomes the active manager. `None` if it cannot
    /// be a name.
    pub fn start(name: &str, id: [u8; 16], me: PublicKey) -> Option<Unit> {
        let version = Version {
            number: 1,
            counter: 0,
            stamp: 0,
        };
        Some(Unit::new(id, unit_name(name)?, version, me))
    }

    /// The old name stays if this one cannot be a name.
    pub fn rename(&mut self, name: &str) {
        if let Some(name) = unit_name(name) {
            self.name = name;
        }
    }

    /// Whoever writes to the stick can write anything there, and another
    /// manager can send anything.
    pub fn is_valid(&self) -> bool {
        let is_kept = |name: &String| unit_name(name).as_ref() == Some(name);
        let managers = &self.managers;
        self.version.number > 0
            && is_kept(&self.name)
            && managers.len() <= MAX_MANAGERS
            && self.knows(self.active)
            && managers.iter().enumerate().all(|(at, one)| {
                let is_new = managers[..at].iter().all(|other| other.key != one.key);
                is_new && (one.name.is_empty() || is_kept(&one.name))
            })
    }

    /// Of two lists, the one with the higher rank counts. If two managers took
    /// over with the same number, the key decides, and it does so everywhere.
    pub fn rank(&self) -> (u32, [u8; 32]) {
        (self.version.number, self.active.0)
    }

    /// This one is the active manager from now on. `stamp` is by chance, because
    /// another manager can take over with the same number.
    pub fn lead(&mut self, active: PublicKey, number: u32, stamp: u32) {
        self.active = active;
        self.version = Version {
            number,
            counter: 0,
            stamp,
        };
    }

    pub fn knows(&self, key: PublicKey) -> bool {
        self.managers.iter().any(|one| one.key == key)
    }

    /// `false` if there is no room. One that is there only gets the name.
    pub fn add(&mut self, key: PublicKey, name: String) -> bool {
        if let Some(manager) = self.managers.iter_mut().find(|one| one.key == key) {
            manager.name = name;
            return true;
        }
        let has_room = self.managers.len() < MAX_MANAGERS;
        if has_room {
            self.managers.push(Manager { key, name });
        }
        has_room
    }

    /// The active one always stays.
    pub fn remove(&mut self, key: PublicKey) {
        let active = self.active;
        self.managers
            .retain(|one| one.key != key || one.key == active);
    }
}
