//! Several EvolOS can manage the same devices as a unit. So far, a unit has one
//! manager, which is this EvolOS: docs/adr/0051-units.md

use alloc::string::String;
use evolos_protocol::{UnitInfo, unit_name};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    /// Tells it apart from another one with the same name.
    id: [u8; 16],
    name: String,
    /// Grows with every change of the active manager. Devices will obey only the
    /// manager with the highest one.
    number: u32,
}

impl Unit {
    /// This EvolOS becomes the active manager. `None` if it cannot be a name.
    pub fn start(name: &str, id: [u8; 16]) -> Option<Unit> {
        Some(Unit {
            id,
            name: unit_name(name)?,
            number: 1,
        })
    }

    /// The old name stays if this one cannot be a name.
    pub fn rename(&mut self, name: &str) {
        if let Some(name) = unit_name(name) {
            self.name = name;
        }
    }

    /// Whoever writes to the stick can write anything there.
    pub fn is_valid(&self) -> bool {
        self.number > 0 && unit_name(&self.name).as_ref() == Some(&self.name)
    }

    pub fn info(&self) -> UnitInfo {
        UnitInfo {
            name: self.name.clone(),
        }
    }
}
