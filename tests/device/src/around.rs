//! The Wi-Fi networks around a device, and what its radio finds out about them. The rules
//! for a change are in the code of the real one.

use std::net::IpAddr;

use evolos_device::{Access, NetworkProblem};

use crate::FakeDevice;

struct Wifi {
    /// Name and password. Without them, it takes everybody.
    login: Option<(String, String)>,
    addresses: Vec<IpAddr>,
}

impl Wifi {
    fn is(&self, access: &Access) -> bool {
        let login = self.login.as_ref();
        login.is_none_or(|(name, _)| *name == access.name.as_str())
    }

    fn takes(&self, access: &Access) -> bool {
        let login = self.login.as_ref();
        login.is_none_or(|(_, password)| *password == access.password.0.as_str())
    }
}

#[derive(Default)]
pub struct Around {
    all: Vec<Wifi>,
    /// The turn of the device in which it was connected last, and the newest one.
    joined: u32,
    seen: u32,
    /// Its radio finds nothing out for now.
    is_stuck: bool,
}

impl Around {
    /// A device that starts has its first turn already.
    pub fn new(device: &FakeDevice) -> Self {
        let turn = device.node.network().0;
        Self {
            joined: turn,
            seen: turn,
            ..Self::default()
        }
    }

    pub fn clear(&mut self) {
        self.all.clear();
    }

    pub fn add(&mut self, login: Option<(&str, &str)>, addresses: &[&str]) {
        let addresses = addresses.iter().map(|address| address.parse());
        self.all.push(Wifi {
            login: login.map(|(name, password)| (name.into(), password.into())),
            addresses: addresses.collect::<Result<_, _>>().expect("addresses"),
        });
    }

    pub fn be_stuck(&mut self, is_stuck: bool) {
        self.is_stuck = is_stuck;
    }

    /// The device tries its Wi-Fi once, if it is in none. Returns whether it has left the
    /// one before, so that all its connections are gone.
    pub fn look(&mut self, device: &mut FakeDevice) -> bool {
        let (turn, Some(access)) = device.node.network() else {
            return false;
        };
        if self.all.is_empty() {
            return false;
        }
        let has_left = self.seen != turn;
        self.seen = turn;
        if turn != self.joined && !self.is_stuck {
            // It is asked again and again, as often as a real one tries.
            match self.all.iter().find(|wifi| wifi.is(&access)) {
                None => device.node.network_failed(turn, NetworkProblem::NotFound),
                Some(wifi) if !wifi.takes(&access) => {
                    device.node.network_failed(turn, NetworkProblem::Password);
                }
                Some(wifi) => {
                    let addresses = wifi.addresses.iter().copied().collect();
                    device.node.network_connected(turn, &addresses, -50);
                    self.joined = turn;
                }
            }
        }
        has_left
    }

    /// Whether nobody reaches the device over the network now.
    pub fn is_away(&self) -> bool {
        self.seen != self.joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_device::{Change, Link, Password, Reply, Request};

    const HOME: (&str, &str) = ("Home", "a long password");
    const GARAGE: (&str, &str) = ("Garage", "a longer password");

    fn join(device: &mut FakeDevice, (name, password): (&str, &str)) {
        let access = Access {
            name: name.try_into().unwrap(),
            password: Password(password.try_into().unwrap()),
        };
        let reply = device.over_cable(Request::Join(access));
        assert!(matches!(reply, Reply::Network(_)), "{reply:?}");
    }

    fn state(device: &mut FakeDevice) -> (Link, Change) {
        match device.over_cable(Request::Network) {
            Reply::Network(status) => (status.link, status.change),
            other => panic!("{other:?}"),
        }
    }

    fn name(device: &mut FakeDevice) -> Option<String> {
        match state(device).0 {
            Link::Connected { name, .. } => Some(name.as_str().into()),
            _ => None,
        }
    }

    #[test]
    fn a_device_moves_or_goes_back() {
        let mut device = FakeDevice::new(&[]);
        let mut around = Around::new(&device);
        assert!(!around.look(&mut device), "nothing is around it");
        around.add(Some(HOME), &["192.168.1.40"]);
        around.add(Some(GARAGE), &["192.168.1.40"]);
        join(&mut device, HOME);
        assert!(around.look(&mut device) && !around.is_away());
        assert_eq!(name(&mut device).as_deref(), Some("Home"));
        assert!(!around.look(&mut device), "it stays");

        join(&mut device, GARAGE);
        around.be_stuck(true);
        assert!(around.look(&mut device));
        assert!(
            !around.look(&mut device) && around.is_away(),
            "still trying"
        );
        around.be_stuck(false);
        assert!(!around.look(&mut device) && !around.is_away());
        assert_eq!(name(&mut device).as_deref(), Some("Garage"));

        join(&mut device, (HOME.0, "not the right one"));
        let mut tries = 0;
        while name(&mut device).as_deref() != Some("Garage") {
            around.look(&mut device);
            tries += 1;
            assert!(tries < 9, "it never goes back");
        }
        assert!(!around.is_away());
        let change = state(&mut device).1;
        assert!(matches!(
            change,
            Change::Failed(_, NetworkProblem::Password)
        ));
    }
}
