//! Moving devices to another Wi-Fi over the network, one after the other. A person agrees
//! to it once and sees which devices it is about. It lives only in the memory of the cell
//! `devices` of this PC: no restart and no other manager goes on with it.

use alloc::{vec, vec::Vec};
use evolos_device::{NetworkProblem, PublicKey};
use serde::{Deserialize, Serialize};

use crate::{DeviceProblem, DevicesRequest, WifiName};

/// Most devices in one [`DevicesRequest::Move`].
pub const MOVED_PER_MESSAGE: usize = 24;

/// The Wi-Fi of a device in the list. Which one it should have says [`crate::wifi_for`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceWifi {
    pub device: PublicKey,
    /// The one that it was in when it said so last. `None` if it has not said it since this
    /// cell began, or if EvolOS may not see it.
    pub has: Option<WifiName>,
    /// Goes back to [`MoveState::Still`] once the device is in the Wi-Fi of its rule.
    pub state: MoveState,
}

/// What became of a device in the last move that named it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveState {
    /// There is nothing to say.
    #[default]
    Still,
    /// Its turn comes.
    Waits,
    /// It was told, and nobody knows yet what becomes of it.
    Tries,
    /// It went back to the Wi-Fi that it had.
    Failed(NetworkProblem),
    /// Nobody has reached it for a while since it was told. It can be in the new Wi-Fi, and
    /// this PC does not reach it there.
    Away,
    /// It was not told, for example with [`DeviceProblem::OldFirmware`]. Only with
    /// [`DeviceProblem::Unconfirmed`], it was, and is still in its old Wi-Fi without
    /// saying why.
    NotMoved(DeviceProblem),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moving {
    pub network: WifiName,
    /// How many of `all` are in it now, also those that were there before.
    pub done: u16,
    /// The devices that a person agreed to.
    pub all: u16,
    pub step: MoveStep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveStep {
    /// The turn of this device.
    At(PublicKey),
    /// The others are not reached now. Each gets its turn when it is back.
    Waits,
    /// No other device is told any more.
    Over(MoveEnd),
    /// The turn of this device in a move that a person stopped. Nobody knows yet what
    /// becomes of it, and the others wait for that.
    Before(PublicKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveEnd {
    /// Each device had its turn. [`DeviceWifi::state`] says who did not get there.
    Done,
    /// A person stopped it. A device that was told before can still try.
    Stopped,
    /// The cell `keys` did not give the password, see
    /// [`crate::PairingProblem::NoPassword`].
    NoPassword,
    /// None of the devices was reached at the start, so nothing happened.
    Unreachable,
    /// This was the first one, and it did not get there. So no other one was told.
    First(PublicKey),
    /// This one says that the password is wrong, although others joined with it.
    Password(PublicKey),
    /// This is the second one that nobody reaches any more.
    Lost(PublicKey),
    /// The devices belong to another manager now, or will in a moment.
    Replaced,
}

/// The messages with which a person agrees that exactly these devices move.
pub fn move_devices(id: u32, network: &WifiName, devices: &[PublicKey]) -> Vec<DevicesRequest> {
    let part = |devices: &[PublicKey], last| DevicesRequest::Move {
        id,
        network: network.clone(),
        devices: devices.into(),
        last,
    };
    if devices.is_empty() {
        // It gets an answer, too.
        return vec![part(devices, true)];
    }
    let count = devices.len().div_ceil(MOVED_PER_MESSAGE);
    let parts = devices.chunks(MOVED_PER_MESSAGE).enumerate();
    parts
        .map(|(at, devices)| part(devices, at + 1 == count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DevicesEvent, MAX_DEVICES, MAX_NETWORK_NAME, link};
    use evolos_cell::api::MAX_MESSAGE;
    use evolos_device::Refusal;
    use std::format;

    fn key(number: usize) -> PublicKey {
        let mut key = [u8::MAX; 32];
        key[..8].copy_from_slice(&number.to_be_bytes());
        PublicKey(key)
    }

    fn longest() -> WifiName {
        WifiName("x".repeat(MAX_NETWORK_NAME))
    }

    #[test]
    fn a_yes_names_each_device_once() {
        for count in [0, 1, MOVED_PER_MESSAGE, MOVED_PER_MESSAGE + 1, MAX_DEVICES] {
            let all: Vec<PublicKey> = (0..count).map(key).collect();
            let requests = move_devices(u32::MAX, &longest(), &all);
            let mut named = Vec::new();
            for (at, request) in requests.iter().enumerate() {
                assert!(link::encode(request).len() <= MAX_MESSAGE);
                let DevicesRequest::Move { devices, last, .. } = request else {
                    panic!("{request:?}");
                };
                assert_eq!(*last, at + 1 == requests.len());
                named.extend(devices.iter().copied());
            }
            assert!(!requests.is_empty() && named == all, "{count}");
        }
    }

    #[test]
    fn the_longest_events_fit() {
        let problem = DeviceProblem::Refused(Refusal::NotUnderstood);
        let has = DevicesEvent::DeviceWifi(DeviceWifi {
            device: key(0),
            has: Some(longest()),
            state: MoveState::NotMoved(problem),
        });
        let moving = DevicesEvent::Moving(Moving {
            network: longest(),
            done: u16::MAX,
            all: u16::MAX,
            step: MoveStep::Over(MoveEnd::Password(key(0))),
        });
        for event in [has, moving] {
            assert!(link::encode(&event).len() <= MAX_MESSAGE);
        }
    }

    #[test]
    fn the_name_of_a_network_is_never_printed() {
        let network = WifiName("Harbour".into());
        let has = DeviceWifi {
            device: key(0),
            has: Some(network.clone()),
            state: MoveState::Failed(NetworkProblem::Password),
        };
        let requests = move_devices(1, &network, &[key(0)]);
        let moving = Moving {
            network,
            done: 0,
            all: 1,
            step: MoveStep::At(key(0)),
        };
        let events = [DevicesEvent::DeviceWifi(has), DevicesEvent::Moving(moving)];
        for text in [format!("{requests:?}"), format!("{events:?}")] {
            assert!(!text.contains("Harbour"), "{text}");
        }
    }
}
