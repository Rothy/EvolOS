//! What each device is called and which tags it has, as far as Automation knows. So it
//! can offer a device before anything is connected to it.

use alloc::collections::BTreeMap;
use evolos_protocol::{ControlEvent, NetDevice};

use crate::device::Device;

#[derive(Default)]
pub struct Names {
    told: BTreeMap<[u8; 16], NetDevice>,
}

impl Names {
    /// `None` if Automation knows this already.
    pub fn told(&mut self, device: &Device) -> Option<ControlEvent> {
        let new = NetDevice {
            owner: device.owner,
            name: device.name.clone(),
            tags: device.tags().into(),
        };
        if self.told.get(&new.owner) == Some(&new) {
            return None;
        }
        self.told.insert(new.owner, new.clone());
        Some(ControlEvent::Device(new))
    }

    pub fn removed(&mut self, owner: [u8; 16]) -> Option<ControlEvent> {
        self.told
            .remove(&owner)
            .map(|_| ControlEvent::DeviceGone(owner))
    }
}
