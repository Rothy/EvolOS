//! Hands the password of a Wi-Fi network to the cell `devices`, after a person let
//! devices have it. All of this is only in memory, so with a new start nothing is let.

#[cfg(test)]
mod tests;

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    DeviceWifiEvent, KeysEvent, KnownWifi, MAX_NETWORKS, NETWORKS_PER_MESSAGE, WifiLogin,
};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    entries::{Joins, Network},
    kdbx::Memory,
    keys::{Keys, Output},
};

/// Most passwords on their way to a device. Usually it is one.
const MOST_GIVEN: usize = 16;

#[derive(Default)]
pub struct Handing {
    /// The names of the networks that a person let devices have.
    let_to_devices: Vec<String>,
    /// What a person typed for devices.
    typed: Vec<Network>,
    /// What was typed and then given with this number. Nobody knows yet if it works.
    given: Vec<(u32, Network)>,
    /// What the chat knows.
    told: Vec<KnownWifi>,
}

impl Handing {
    /// The numbers count on one channel only.
    pub fn forget_given(&mut self) {
        self.given.clear();
    }

    fn take_given(&mut self, number: u32) -> Option<Network> {
        let place = self.given.iter().position(|(other, _)| *other == number)?;
        Some(self.given.remove(place).1)
    }
}

impl<M: Memory> Keys<M> {
    /// Every network with a password that is known now. The first one with a name counts:
    /// what is for devices goes before what is for the PC, and what is newer goes before
    /// the file. The login for one restart is not among them.
    fn known(&self) -> impl Iterator<Item = &Network> {
        let waiting = |joins| {
            let waiting = self.saving.waiting.iter();
            waiting.filter(move |network| network.joins == joins)
        };
        let for_devices = self.handing.typed.iter();
        let for_devices = for_devices.chain(waiting(Joins::Devices));
        let for_devices = for_devices.chain(&self.for_devices);
        for_devices.chain(waiting(Joins::Pc)).chain(&self.networks)
    }

    /// The network that a device gets under this name, if it can use the password.
    fn for_device(&self, name: &str) -> Option<&Network> {
        let network = self.known().find(|network| network.name == name);
        network.filter(|network| is_usable(network))
    }

    /// The answer to the `LetDevices` with this number.
    pub(crate) fn let_devices(
        &mut self,
        id: u32,
        name: String,
        password: Option<Zeroizing<String>>,
    ) {
        let is_let = match password {
            Some(password) => self.typed_for_devices(&name, password),
            None => self.for_device(&name).is_some(),
        };
        if is_let {
            let all = &mut self.handing.let_to_devices;
            all.retain(|other| *other != name);
            all.push(name);
            forget_oldest(all, MAX_NETWORKS);
        }
        self.tell_new_networks();
        self.outputs
            .push(Output::Chat(KeysEvent::Let { id, is_let }));
    }

    /// Whether a device can use it. Otherwise nothing changes.
    fn typed_for_devices(&mut self, name: &str, password: Zeroizing<String>) -> bool {
        let new = Network {
            joins: Joins::Devices,
            name: name.into(),
            password,
        };
        // Such a name does not go into the file.
        if !is_usable(&new) || name.contains(char::is_control) {
            return false;
        }
        let typed = &mut self.handing.typed;
        typed.retain(|network| network.name != name);
        typed.push(new);
        forget_oldest(typed, MAX_NETWORKS);
        true
    }

    /// The answer to the `Give` with this number.
    pub(crate) fn give(&mut self, number: u32, name: &str) {
        self.handing.given.retain(|(other, _)| *other != number);
        let is_let = self.handing.let_to_devices.iter().any(|it| it == name);
        let network = self.for_device(name).filter(|_| is_let).cloned();
        let answer = match network {
            Some(network) => {
                let login = login(&network);
                if self.handing.typed.contains(&network) {
                    let given = &mut self.handing.given;
                    given.push((number, network));
                    forget_oldest(given, MOST_GIVEN);
                }
                DeviceWifiEvent::Given { number, login }
            }
            None => DeviceWifiEvent::NotGiven { number },
        };
        self.outputs.push(Output::Devices(answer));
    }

    /// A device says that it joined with what it got with this number. It can be wrong,
    /// so that goes only into an entry for devices and never into one of this PC.
    pub(crate) fn works(&mut self, number: u32) {
        if let Some(network) = self.handing.take_given(number) {
            self.keep(network);
        }
    }

    /// The Wi-Fi did not take what a device got with this number. What worked before stays,
    /// because it is saved or waits for a file.
    pub(crate) fn fails(&mut self, number: u32) {
        if let Some(network) = self.handing.take_given(number) {
            self.handing.typed.retain(|typed| *typed != network);
            self.tell_new_networks();
        }
    }

    /// The networks for a chat that knows none.
    pub(crate) fn tell_networks(&mut self) {
        self.handing.told = self.usable_networks();
        let networks = &self.handing.told;
        let count = networks.len().div_ceil(NETWORKS_PER_MESSAGE).max(1);
        let parts = (0..count).map(|index| {
            let part = networks.iter().skip(index * NETWORKS_PER_MESSAGE);
            Output::Chat(KeysEvent::Networks {
                first: index == 0,
                networks: part.take(NETWORKS_PER_MESSAGE).cloned().collect(),
                last: index + 1 == count,
            })
        });
        self.outputs.extend(parts);
    }

    pub(crate) fn tell_new_networks(&mut self) {
        if self.usable_networks() != self.handing.told {
            self.tell_networks();
        }
    }

    fn usable_networks(&self) -> Vec<KnownWifi> {
        let mut names: Vec<&str> = Vec::new();
        let mut usable = Vec::new();
        for network in self.known() {
            if names.contains(&network.name.as_str()) {
                continue;
            }
            names.push(&network.name);
            if is_usable(network) {
                usable.push(KnownWifi {
                    name: network.name.clone(),
                    is_own: network.joins == Joins::Devices,
                });
            }
        }
        usable.truncate(MAX_NETWORKS);
        usable
    }
}

fn login(network: &Network) -> WifiLogin {
    WifiLogin {
        name: network.name.clone(),
        password: network.password.as_str().into(),
    }
}

/// Whether a device takes this name and this password.
fn is_usable(network: &Network) -> bool {
    let mut login = login(network);
    let is_usable = login.for_device().is_some();
    login.password.zeroize();
    is_usable
}

fn forget_oldest<T>(all: &mut Vec<T>, most: usize) {
    let excess = all.len().saturating_sub(most);
    all.drain(..excess);
}
