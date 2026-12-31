//! How the Wi-Fi of the person gets to a device. The file of keys keeps all passwords,
//! and only the cell `keys` opens it. It hands one to the cell `devices` after a person
//! let devices have this network. Nothing here has a password for the chat, and nothing
//! prints a password or the name of a network.

use alloc::string::String;
use core::fmt;
use evolos_device::{Access, Password};
use serde::{Deserialize, Serialize};

use crate::WifiLogin;

/// A network with a password that a device can use, from the file of keys or typed since
/// the start. Each name comes once.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownWifi {
    pub name: String,
    /// This password was typed for devices. It can differ from the one of this PC, and
    /// devices get this one.
    pub is_own: bool,
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for KnownWifi {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("KnownWifi")
    }
}

/// From the cell `devices`. Its numbers count on one channel only: a new channel ends
/// everything before, and no answer to it comes any more.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceWifiRequest {
    /// Wants the password of this network for a device. Each one has another number.
    Give { number: u32, name: String },
    /// A device says that it joined with what came as [`DeviceWifiEvent::Given`] with
    /// this number. If a person typed exactly that for devices, it is saved now. It is
    /// only the word of a device, so it never changes what this PC joins with.
    Works { number: u32 },
    /// A device says that the Wi-Fi did not take the password with this number. If a
    /// person typed exactly that for devices, nobody gets it any more, because a password
    /// that is right can be behind it.
    Fails { number: u32 },
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for DeviceWifiRequest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            DeviceWifiRequest::Give { .. } => "Give",
            DeviceWifiRequest::Works { .. } => "Works",
            DeviceWifiRequest::Fails { .. } => "Fails",
        })
    }
}

/// From the cell `keys`. Each [`DeviceWifiRequest::Give`] gets one of these, unless the
/// channel ends before. While the file is being opened, that takes some seconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceWifiEvent {
    /// Its [`WifiLogin::for_device`] is never `None`.
    Given { number: u32, login: WifiLogin },
    /// Nobody let devices have it since this cell began, or its password is not known
    /// now, for example because the file is closed.
    NotGiven { number: u32 },
}

/// The Wi-Fi of a device that is at the cable.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairWifi {
    /// The one that it has.
    Keep,
    /// The cell `keys` has the password. A person let devices have this network before,
    /// see [`crate::KeysRequest::LetDevices`].
    Known(String),
    /// What a person typed for this device alone. It goes straight there, and nobody
    /// keeps it. For a network without a password, and for a port beside a keyboard.
    Typed(Access),
}

/// Says nothing about the network and its password, wherever this is printed.
impl fmt::Debug for PairWifi {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            PairWifi::Keep => "Keep",
            PairWifi::Known(_) => "Known",
            PairWifi::Typed(_) => "Typed",
        })
    }
}

impl WifiLogin {
    /// The same for a device, `None` if no device takes it. WPA2 wants a password of at
    /// least eight bytes, and a device has room for 63.
    pub fn for_device(&self) -> Option<Access> {
        if self.name.is_empty() || self.password.len() < 8 {
            return None;
        }
        Some(Access {
            name: self.name.as_str().try_into().ok()?,
            password: Password(self.password.as_str().try_into().ok()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeysEvent, KeysRequest, MAX_NETWORK_NAME, NETWORKS_PER_MESSAGE, link};
    use evolos_cell::api::MAX_MESSAGE;
    use std::{format, vec};

    fn login(name: &str, password: &str) -> WifiLogin {
        WifiLogin {
            name: name.into(),
            password: password.into(),
        }
    }

    #[test]
    fn neither_a_network_nor_its_password_is_ever_printed() {
        let login = login("Harbour", "horse battery");
        let access = login.for_device().unwrap();
        let name = || login.name.clone();
        let networks = vec![KnownWifi {
            name: name(),
            is_own: true,
        }];
        let printed = [
            format!(
                "{:?}",
                DeviceWifiRequest::Give {
                    number: 1,
                    name: name()
                }
            ),
            format!("{:?}", DeviceWifiRequest::Works { number: 1 }),
            format!("{:?}", DeviceWifiRequest::Fails { number: 1 }),
            format!(
                "{:?}",
                DeviceWifiEvent::Given {
                    number: 1,
                    login: login.clone()
                }
            ),
            format!("{:?}", DeviceWifiEvent::NotGiven { number: 1 }),
            format!("{:?}", PairWifi::Keep),
            format!("{:?}", PairWifi::Known(name())),
            format!("{:?}", PairWifi::Typed(access)),
            format!(
                "{:?}",
                KeysEvent::Networks {
                    first: true,
                    networks,
                    last: true
                }
            ),
            format!(
                "{:?}",
                KeysRequest::LetDevices {
                    id: 1,
                    name: name(),
                    password: Some(login.password.clone()),
                }
            ),
        ];
        for text in printed {
            assert!(
                !text.contains("Harbour") && !text.contains("horse"),
                "{text}"
            );
        }
    }

    #[test]
    fn the_longest_messages_fit() {
        let longest = "x".repeat(MAX_NETWORK_NAME);
        let known = KnownWifi {
            name: longest.clone(),
            is_own: true,
        };
        let networks = KeysEvent::Networks {
            first: true,
            networks: vec![known; NETWORKS_PER_MESSAGE],
            last: true,
        };
        assert!(link::encode(&networks).len() <= MAX_MESSAGE);
        let given = DeviceWifiEvent::Given {
            number: u32::MAX,
            login: login(&longest, &"x".repeat(63)),
        };
        assert!(link::encode(&given).len() <= MAX_MESSAGE);
        let let_devices = KeysRequest::LetDevices {
            id: u32::MAX,
            name: longest,
            password: Some("x".repeat(63)),
        };
        assert!(link::encode(&let_devices).len() <= MAX_MESSAGE);
    }

    #[test]
    fn a_device_gets_only_what_it_can_use() {
        let longest = "x".repeat(MAX_NETWORK_NAME);
        for (name, password, is_possible) in [
            ("Home", "12345678", true),
            (&longest, &"x".repeat(63), true),
            ("Home", "1234567", false),
            ("Home", "", false),
            ("Home", &"x".repeat(64), false),
            ("", "12345678", false),
            (&(longest.clone() + "x"), "12345678", false),
        ] {
            let access = login(name, password).for_device();
            assert_eq!(access.is_some(), is_possible, "{name} {}", password.len());
            if let Some(access) = access {
                assert_eq!((&*access.name, &*access.password.0), (name, password));
            }
        }
    }
}
