//! Several EvolOS work together as a unit. One of them is active for a part,
//! the others keep a copy of everything: docs/adr/0051-units.md

use alloc::{string::String, vec::Vec};
use evolos_device::PublicKey;
use evolos_protocol::{MAX_MANAGERS, unit_name};
use serde::{Deserialize, Serialize};

/// Who belongs to the unit, and who is active for one part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Flat", into = "Flat")]
pub struct Unit {
    pub members: Members,
    pub role: Role,
}

/// Who belongs to the unit. This says nothing about who is active.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Members {
    /// Tells the unit apart from another one with the same name.
    pub id: [u8; 16],
    pub name: String,
    /// Also the one that started it.
    pub all: Vec<Member>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub key: PublicKey,
    /// Empty for the one that started the unit.
    pub name: String,
}

/// Which member is active for one part. Each part has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub active: PublicKey,
    pub version: Version,
}

/// As it is on the stick and on its way to others. The order must stay.
#[derive(Serialize, Deserialize)]
struct Flat {
    id: [u8; 16],
    name: String,
    version: Version,
    active: PublicKey,
    managers: Vec<Member>,
}

impl From<Flat> for Unit {
    fn from(flat: Flat) -> Unit {
        Unit {
            members: Members {
                id: flat.id,
                name: flat.name,
                all: flat.managers,
            },
            role: Role {
                active: flat.active,
                version: flat.version,
            },
        }
    }
}

impl From<Unit> for Flat {
    fn from(unit: Unit) -> Flat {
        Flat {
            id: unit.members.id,
            name: unit.members.name,
            version: unit.role.version,
            active: unit.role.active,
            managers: unit.members.all,
        }
    }
}

/// Of the state of one part.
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
        let first = Member {
            key: active,
            name: String::new(),
        };
        let all = Vec::from([first]);
        Unit {
            members: Members { id, name, all },
            role: Role { active, version },
        }
    }

    /// The EvolOS with this key becomes the active one. `None` if it cannot be a
    /// name.
    pub fn start(name: &str, id: [u8; 16], me: PublicKey) -> Option<Unit> {
        let version = Version {
            number: 1,
            counter: 0,
            stamp: 0,
        };
        Some(Unit::new(id, unit_name(name)?, version, me))
    }

    /// Whoever writes to the stick can write anything there, and another
    /// EvolOS can send anything.
    pub fn is_valid(&self) -> bool {
        self.role.version.number > 0
            && self.members.is_valid()
            && self.members.knows(self.role.active)
    }

    /// The active one always stays.
    pub fn remove(&mut self, key: PublicKey) {
        if key != self.role.active {
            self.members.all.retain(|one| one.key != key);
        }
    }
}

impl Members {
    fn is_valid(&self) -> bool {
        let is_kept = |name: &String| unit_name(name).as_ref() == Some(name);
        let all = &self.all;
        is_kept(&self.name)
            && all.len() <= MAX_MANAGERS
            && all.iter().enumerate().all(|(at, one)| {
                let is_new = all[..at].iter().all(|other| other.key != one.key);
                is_new && (one.name.is_empty() || is_kept(&one.name))
            })
    }

    /// The old name stays if this one cannot be a name.
    pub fn rename(&mut self, name: &str) {
        if let Some(name) = unit_name(name) {
            self.name = name;
        }
    }

    pub fn knows(&self, key: PublicKey) -> bool {
        self.all.iter().any(|one| one.key == key)
    }

    /// `false` if there is no room. One that is there only gets the name.
    pub fn add(&mut self, key: PublicKey, name: String) -> bool {
        if let Some(member) = self.all.iter_mut().find(|one| one.key == key) {
            member.name = name;
            return true;
        }
        let has_room = self.all.len() < MAX_MANAGERS;
        if has_room {
            self.all.push(Member { key, name });
        }
        has_room
    }
}

impl Role {
    /// Of two states, the one with the higher rank counts. If two took over with
    /// the same number, the key decides, and it does so everywhere.
    pub fn rank(&self) -> (u32, [u8; 32]) {
        (self.version.number, self.active.0)
    }

    /// This one is active from now on. `stamp` is by chance, because another one
    /// can take over with the same number.
    pub fn lead(&mut self, active: PublicKey, number: u32, stamp: u32) {
        self.active = active;
        self.version = Version {
            number,
            counter: 0,
            stamp,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: PublicKey = PublicKey([1; 32]);
    const OTHER: PublicKey = PublicKey([2; 32]);

    fn unit() -> Unit {
        let mut unit = Unit::start("Home", [7; 16], ME).unwrap();
        assert!(unit.members.add(OTHER, "Attic".into()));
        unit
    }

    /// Sticks and other EvolOS have it like this.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let mut unit = unit();
        unit.role.lead(OTHER, 5, 9);
        unit.role.version.counter = 3;
        let expected = [
            &[7; 16][..],
            b"\x04Home",
            &[5, 3, 9],
            &[2; 32],
            &[2],
            &[1; 32],
            &[0],
            &[2; 32],
            b"\x05Attic",
        ];
        let expected = expected.concat();
        assert_eq!(postcard::to_allocvec(&unit).unwrap(), expected);
        assert_eq!(postcard::from_bytes::<Unit>(&expected).unwrap(), unit);
    }

    #[test]
    fn another_active_one_does_not_change_the_members() {
        let mut unit = unit();
        let members = unit.members.clone();
        unit.role.lead(OTHER, 2, 0);
        assert!(unit.is_valid());
        assert_eq!(unit.members, members);
    }

    #[test]
    fn the_active_one_has_to_be_a_member() {
        let mut unit = unit();
        unit.remove(ME);
        assert!(unit.members.knows(ME));
        unit.remove(OTHER);
        assert!(!unit.members.knows(OTHER));
        unit.role.lead(OTHER, 2, 0);
        assert!(!unit.is_valid());
    }
}
