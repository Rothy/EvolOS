//! What a person sees and wants of Wi-Fi.

use crate::MAX_NETWORK_NAME;
use alloc::{string::String, vec::Vec};
use core::fmt;
use serde::{Deserialize, Serialize};

/// Most networks in one message, and in the whole list.
pub const NETWORKS_PER_MESSAGE: usize = 16;
pub const MAX_NETWORKS: usize = 64;
/// Most bytes in the password of a network.
pub const MAX_WIFI_PASSWORD: usize = 128;

/// How a network protects what is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Safety {
    Wpa3,
    Wpa2,
    /// Everybody nearby can listen.
    Open,
    /// WEP or the old WPA. Both are broken, so EvolOS does not join.
    Broken,
    /// It asks for the name of a user, which EvolOS cannot answer yet.
    Company,
    /// It asks for something that EvolOS does not know.
    Unknown,
}

impl Safety {
    pub fn can_join(self) -> bool {
        matches!(self, Safety::Wpa3 | Safety::Wpa2 | Safety::Open)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub name: String,
    /// In dBm. -50 is close, -80 is far.
    pub signal: i8,
    pub safety: Safety,
    /// EvolOS has its password.
    pub known: bool,
}

/// How to enter a network.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiKey {
    /// With the password that EvolOS has.
    Known,
    Password(String),
    /// The person agreed to a network where everybody nearby can listen.
    Nothing,
}

/// Says nothing about the password, wherever this is printed.
impl fmt::Debug for WifiKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            WifiKey::Known => "Known",
            WifiKey::Password(_) => "Password",
            WifiKey::Nothing => "Nothing",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiRequest {
    /// Looks for networks.
    Look,
    Join {
        name: String,
        key: WifiKey,
    },
    /// Leaves the network and joins none until the person chooses one.
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiProblem {
    NotFound,
    WrongPassword,
    /// The access point says no, with this number from the standard.
    Refused(u16),
    NoAnswer,
    /// The network is less safe than what the person agreed to.
    Unsafe,
}

/// Whether devices can join the network in which this PC is. They know only 2.4 GHz and
/// WPA2, or no password at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForDevices {
    Fits,
    /// The access point of this PC wants WPA3, so a device that joins this name would
    /// join somebody else.
    OnlyWpa3,
    /// EvolOS did not hear it where devices can. They may not find it.
    #[default]
    Unheard,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiState {
    /// This PC has no Wi-Fi card, or none with a driver.
    #[default]
    NoCard,
    /// The card does not work. The text comes from its driver.
    Broken(String),
    Idle,
    Joining(String),
    Joined {
        name: String,
        signal: i8,
        safety: Safety,
        for_devices: ForDevices,
    },
    Failed {
        name: String,
        problem: WifiProblem,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiEvent {
    State {
        state: WifiState,
        /// It looks for networks right now.
        looking: bool,
    },
    /// The networks nearby, the strongest first. The list is complete with the
    /// part that has `last`.
    Networks {
        networks: Vec<WifiNetwork>,
        last: bool,
    },
}

/// The networks in the file with the keys of the person.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiKeysEvent {
    /// Forgets all networks before.
    Clear,
    Network {
        name: String,
        password: String,
    },
}

/// Says nothing about the password, wherever this is printed.
impl fmt::Debug for WifiKeysEvent {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            WifiKeysEvent::Clear => "Clear",
            WifiKeysEvent::Network { .. } => "Network",
        })
    }
}

/// The cell with the keys keeps what works.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiKeysRequest {
    /// A person typed this password, and it opened the network.
    Keep { name: String, password: String },
    /// The answer to [`crate::FromManager::KeepWifi`]: what the next start needs.
    /// `None` if no network with a password is in use.
    ForRestart(Option<WifiLogin>),
}

/// Says nothing about the password, wherever this is printed.
impl fmt::Debug for WifiKeysRequest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            WifiKeysRequest::Keep { .. } => "Keep",
            WifiKeysRequest::ForRestart(_) => "ForRestart",
        })
    }
}

/// Opens one network. It lets a PC come back after a restart that was ordered from far
/// away: docs/adr/0073-operate-another-evolos.md
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiLogin {
    pub name: String,
    pub password: String,
}

impl WifiLogin {
    /// Whether both have a length that a network can have.
    pub fn is_possible(&self) -> bool {
        (1..=MAX_NETWORK_NAME).contains(&self.name.len())
            && (1..=MAX_WIFI_PASSWORD).contains(&self.password.len())
    }
}

/// Says nothing about the network and its password, wherever this is printed.
impl fmt::Debug for WifiLogin {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("WifiLogin")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link;
    use evolos_cell::api::MAX_MESSAGE;

    #[test]
    fn a_password_is_never_printed() {
        let join = WifiRequest::Join {
            name: "Home".into(),
            key: WifiKey::Password("secret".into()),
        };
        assert!(!std::format!("{join:?}").contains("secret"));
        let known = WifiKeysEvent::Network {
            name: "Home".into(),
            password: "secret".into(),
        };
        assert_eq!(std::format!("{known:?}"), "Network");
        let keep = WifiKeysRequest::Keep {
            name: "Home".into(),
            password: "secret".into(),
        };
        assert_eq!(std::format!("{keep:?}"), "Keep");
        let login = WifiLogin {
            name: "Home".into(),
            password: "secret".into(),
        };
        assert_eq!(std::format!("{login:?}"), "WifiLogin");
        let restart = WifiKeysRequest::ForRestart(Some(login.clone()));
        assert_eq!(std::format!("{restart:?}"), "ForRestart");
        let save = crate::KeyFileRequest::ForRestart(Some(login));
        assert_eq!(std::format!("{save:?}"), "ForRestart");
    }

    #[test]
    fn a_full_part_of_the_list_fits_into_a_message() {
        let network = WifiNetwork {
            name: "x".repeat(MAX_NETWORK_NAME),
            signal: -100,
            safety: Safety::Unknown,
            known: true,
        };
        let part = WifiEvent::Networks {
            networks: std::vec![network; NETWORKS_PER_MESSAGE],
            last: true,
        };
        assert!(link::encode(&part).len() <= MAX_MESSAGE);
    }
}
