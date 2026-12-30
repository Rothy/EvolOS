//! Proposes the Wi-Fi for a device that was just plugged in, so that a person only has to
//! agree.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::fmt;
use evolos_device::{Link, NetworkStatus};
use evolos_protocol::{ForDevices, KeysState, KnownWifi, Safety, WifiState};

/// A network that a device can use without typing anything.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Usable {
    pub name: String,
    /// It has no password, so the keys do not know it.
    pub is_open: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Guess {
    /// The device is in it already.
    Stay(String),
    Use(Usable),
    /// Several could be meant.
    Choose,
    /// The file of keys is closed.
    Unlock,
    /// Nobody knows the password. The name is empty if that is not known either.
    Type(String),
    /// The keys have not said yet what they know.
    Wait,
}

/// Why the network of this PC is not simply the best one.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Doubt {
    OnlyWpa3(String),
    Unheard(String),
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for Usable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.is_open { "Open" } else { "Known" })
    }
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for Guess {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Guess::Stay(_) => "Stay",
            Guess::Use(_) => "Use",
            Guess::Choose => "Choose",
            Guess::Unlock => "Unlock",
            Guess::Type(_) => "Type",
            Guess::Wait => "Wait",
        })
    }
}

/// Says nothing about the network, wherever this is printed.
impl fmt::Debug for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Doubt::OnlyWpa3(_) => "OnlyWpa3",
            Doubt::Unheard(_) => "Unheard",
        })
    }
}

/// What EvolOS knows about the networks around it.
#[derive(Clone, Copy)]
pub(super) struct Around<'a> {
    pub wifi: &'a WifiState,
    pub networks: &'a [KnownWifi],
    pub keys: KeysState,
}

impl<'a> Around<'a> {
    /// The network in which this PC is.
    fn mine(self) -> Option<(&'a str, ForDevices, bool)> {
        match self.wifi {
            WifiState::Joined {
                name,
                safety,
                for_devices,
                ..
            } => Some((name, *for_devices, *safety == Safety::Open)),
            _ => None,
        }
    }

    pub fn is_mine(self, name: &str) -> bool {
        self.mine().is_some_and(|(mine, ..)| mine == name)
    }

    pub fn doubt(self) -> Option<Doubt> {
        match self.mine()? {
            (_, ForDevices::Fits, _) => None,
            (name, ForDevices::OnlyWpa3, _) => Some(Doubt::OnlyWpa3(name.to_string())),
            (name, ForDevices::Unheard, _) => Some(Doubt::Unheard(name.to_string())),
        }
    }

    /// Whether a device that joins this name would join somebody else.
    pub fn is_only_wpa3(self, name: &str) -> bool {
        matches!(self.mine(), Some((mine, ForDevices::OnlyWpa3, _)) if mine == name)
    }

    /// Whether the password was typed for devices, and can differ from the one of this PC.
    pub fn is_own(self, name: &str) -> bool {
        self.networks
            .iter()
            .any(|one| one.name == name && one.is_own)
    }

    /// What a person can choose, with the network of this PC first, or last if devices may
    /// not find it.
    pub fn usable(self) -> Vec<Usable> {
        let mine = self
            .mine()
            .filter(|(_, fits, _)| *fits != ForDevices::OnlyWpa3);
        let known = |name: &str| self.networks.iter().any(|one| one.name == name);
        let mine = mine.filter(|&(name, _, is_open)| is_open || known(name));
        let others = self.networks.iter().filter(|one| !self.is_mine(&one.name));
        let mut all: Vec<Usable> = others
            .map(|one| Usable {
                name: one.name.clone(),
                is_open: false,
            })
            .collect();
        if let Some((name, fits, is_open)) = mine {
            let name = name.to_string();
            let place = if fits == ForDevices::Fits {
                0
            } else {
                all.len()
            };
            all.insert(place, Usable { name, is_open });
        }
        all
    }

    pub fn guess(self, status: &NetworkStatus) -> Guess {
        if let Link::Connected { name, .. } = &status.link {
            return Guess::Stay(name.as_str().into());
        }
        let mut usable = self.usable();
        if let Some((name, ForDevices::Fits, _)) = self.mine() {
            return match usable.into_iter().next().filter(|one| one.name == name) {
                Some(one) => Guess::Use(one),
                None => self.without_password(name),
            };
        }
        let mut typed = usable.iter().filter(|one| self.is_own(&one.name));
        if let (Some(one), None) = (typed.next(), typed.next()) {
            return Guess::Use(one.clone());
        }
        match (usable.pop(), usable.is_empty()) {
            (Some(one), true) => Guess::Use(one),
            (Some(_), false) => Guess::Choose,
            (None, _) => self.without_password(""),
        }
    }

    fn without_password(self, name: &str) -> Guess {
        match self.keys {
            KeysState::Unknown => Guess::Wait,
            KeysState::Locked => Guess::Unlock,
            KeysState::NoFile | KeysState::Unusable(_) | KeysState::Open => {
                Guess::Type(name.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_device::{Change, NetworkProblem};
    use std::vec;

    fn status(link: Link) -> NetworkStatus {
        NetworkStatus {
            kept: None,
            link,
            change: Change::None,
        }
    }

    fn joined(name: &str, for_devices: ForDevices, safety: Safety) -> WifiState {
        WifiState::Joined {
            name: name.into(),
            signal: -50,
            safety,
            for_devices,
        }
    }

    /// Those with a star were typed for devices.
    fn guess(wifi: &WifiState, networks: &[&str], keys: KeysState) -> Guess {
        let networks: Vec<KnownWifi> = networks
            .iter()
            .map(|name| KnownWifi {
                name: name.trim_end_matches('*').into(),
                is_own: name.ends_with('*'),
            })
            .collect();
        let around = Around {
            wifi,
            networks: &networks,
            keys,
        };
        around.guess(&status(Link::Connecting(Some(NetworkProblem::NotFound))))
    }

    fn with(name: &str) -> Guess {
        let name = name.into();
        Guess::Use(Usable {
            name,
            is_open: false,
        })
    }

    #[test]
    fn a_device_that_is_connected_stays_there() {
        let wifi = joined("Home", ForDevices::Fits, Safety::Wpa2);
        let around = Around {
            wifi: &wifi,
            networks: &[],
            keys: KeysState::Locked,
        };
        let link = Link::Connected {
            name: "Garage".try_into().unwrap(),
            addresses: Default::default(),
            signal: -50,
        };
        assert_eq!(around.guess(&status(link)), Guess::Stay("Garage".into()));
    }

    #[test]
    fn the_network_of_this_pc_comes_first_if_devices_can_join_it() {
        let open = KeysState::Open;
        let home = joined("Home", ForDevices::Fits, Safety::Wpa2);
        let networks = ["Garage*", "Home", "Office"];
        assert_eq!(guess(&home, &networks, open), with("Home"));
        // The keys do not know it, so nobody can choose another one by mistake.
        let unknown = Guess::Type("Home".into());
        assert_eq!(guess(&home, &["Garage"], open), unknown);
        assert_eq!(guess(&home, &["Garage"], KeysState::NoFile), unknown);
        assert_eq!(guess(&home, &["Garage"], KeysState::Locked), Guess::Unlock);
        assert_eq!(guess(&home, &[], KeysState::Unknown), Guess::Wait);
        let without = joined("Cafe", ForDevices::Fits, Safety::Open);
        let expected = Guess::Use(Usable {
            name: "Cafe".into(),
            is_open: true,
        });
        assert_eq!(guess(&without, &["Garage"], KeysState::Locked), expected);
    }

    #[test]
    fn a_network_for_devices_comes_before_the_only_one() {
        let (cable, open) = (WifiState::NoCard, KeysState::Open);
        let own = guess(&cable, &["Garage*", "Home", "Office"], open);
        assert_eq!(own, with("Garage"));
        assert_eq!(guess(&cable, &["Home"], open), with("Home"));
        assert_eq!(guess(&cable, &["Home", "Office"], open), Guess::Choose);
        assert_eq!(guess(&cable, &["Home*", "Garage*"], open), Guess::Choose);
        for (keys, expected) in [
            (KeysState::Open, Guess::Type(String::new())),
            (KeysState::NoFile, Guess::Type(String::new())),
            (KeysState::Locked, Guess::Unlock),
            (KeysState::Unknown, Guess::Wait),
        ] {
            assert_eq!(guess(&cable, &[], keys), expected);
        }
        // What was typed since the start needs no file.
        assert_eq!(guess(&cable, &["Home*"], KeysState::Locked), with("Home"));
    }

    #[test]
    fn a_network_with_only_wpa3_is_never_proposed() {
        let home = joined("Home", ForDevices::OnlyWpa3, Safety::Wpa3);
        let open = KeysState::Open;
        assert_eq!(guess(&home, &["Home"], open), Guess::Type(String::new()));
        assert_eq!(guess(&home, &["Home*", "Garage"], open), with("Garage"));
        let several = ["Garage", "Home", "Office"];
        assert_eq!(guess(&home, &several, open), Guess::Choose);
        let networks: Vec<KnownWifi> = several
            .map(|name| KnownWifi {
                name: name.into(),
                is_own: false,
            })
            .into();
        let around = Around {
            wifi: &home,
            networks: &networks,
            keys: open,
        };
        let names: Vec<String> = around.usable().into_iter().map(|one| one.name).collect();
        assert_eq!(names, ["Garage", "Office"]);
        assert!(around.is_only_wpa3("Home") && !around.is_only_wpa3("Garage"));
        assert_eq!(around.doubt(), Some(Doubt::OnlyWpa3("Home".into())));
    }

    #[test]
    fn a_network_that_devices_may_not_find_comes_last() {
        let home = joined("Home", ForDevices::Unheard, Safety::Wpa2);
        let open = KeysState::Open;
        assert_eq!(guess(&home, &["Garage*", "Home"], open), with("Garage"));
        assert_eq!(guess(&home, &["Home"], open), with("Home"));
        assert_eq!(guess(&home, &["Home", "Garage"], open), Guess::Choose);
        let networks = ["Home", "Garage"].map(|name| KnownWifi {
            name: name.into(),
            is_own: false,
        });
        let around = Around {
            wifi: &home,
            networks: &networks,
            keys: open,
        };
        let names: Vec<String> = around.usable().into_iter().map(|one| one.name).collect();
        assert_eq!(names, vec!["Garage", "Home"]);
        assert_eq!(around.doubt(), Some(Doubt::Unheard("Home".into())));
    }
}
