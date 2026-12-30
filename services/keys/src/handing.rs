//! Hands the password of a Wi-Fi network to the cell `devices`, after a person let
//! devices have it. This is not built yet: whoever asks gets a no.

use evolos_protocol::{DeviceWifiEvent, DeviceWifiRequest, KeysEvent};

use crate::{
    kdbx::Memory,
    keys::{Keys, Output},
};

impl<M: Memory> Keys<M> {
    /// The answer to the `LetDevices` with this number.
    pub(crate) fn let_devices(&mut self, id: u32) {
        let answer = KeysEvent::Let { id, is_let: false };
        self.outputs.push(Output::Chat(answer));
    }

    pub(crate) fn hand(&mut self, request: &DeviceWifiRequest) {
        if let DeviceWifiRequest::Give { number, .. } = *request {
            let answer = DeviceWifiEvent::NotGiven { number };
            self.outputs.push(Output::Devices(answer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, keys::tests::World};
    use evolos_protocol::KeysRequest;

    #[test]
    fn nobody_gets_a_password_yet_and_everybody_hears_it() {
        let mut world = World::opened();
        let let_devices = KeysRequest::LetDevices {
            id: 7,
            name: "Home".into(),
            password: Some("a long password".into()),
        };
        let told = world.0.handle(Input::Chat(let_devices));
        let answer = KeysEvent::Let {
            id: 7,
            is_let: false,
        };
        assert_eq!(told, [Output::Chat(answer)]);
        let give = DeviceWifiRequest::Give {
            number: 3,
            name: "Home".into(),
        };
        let told = world.0.handle(Input::Devices(give));
        let answer = DeviceWifiEvent::NotGiven { number: 3 };
        assert_eq!(told, [Output::Devices(answer)]);
        let works = DeviceWifiRequest::Works { number: 3 };
        assert_eq!(world.0.handle(Input::Devices(works)), []);
    }
}
