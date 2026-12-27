//! Who may use a device over the network.

use core::fmt;

use heapless::Vec;
use serde::{Deserialize, Serialize};

use crate::Name;

pub const MAX_OWNERS: usize = 4;

pub type Owners = Vec<Owner, MAX_OWNERS>;

/// It is no secret.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicKey(pub [u8; 32]);

/// In hexadecimal digits, as a person copies it.
impl fmt::Display for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "PublicKey({self})")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub key: PublicKey,
    /// Only for people. The key decides.
    pub name: Name,
    pub rights: Rights,
}

/// None includes another one. Every owner may ask what the device is and what
/// is connected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rights {
    pub observe: bool,
    pub control: bool,
    pub develop: bool,
}

impl Rights {
    pub const ALL: Self = Self {
        observe: true,
        control: true,
        develop: true,
    };

    /// Whether somebody with these rights has all of the others too.
    pub fn include(self, others: Self) -> bool {
        let all = [Right::Observe, Right::Control, Right::Develop];
        all.into_iter()
            .all(|right| self.has(right) || !others.has(right))
    }

    pub fn has(self, right: Right) -> bool {
        match right {
            Right::Observe => self.observe,
            Right::Control => self.control,
            Right::Develop => self.develop,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Right {
    /// Read states and the network.
    Observe,
    /// Switch outputs.
    Control,
    /// Change what the device is: its description, name, network and firmware.
    Develop,
}
