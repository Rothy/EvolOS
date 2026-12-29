//! What is known about the devices in the PC.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use serde::{Deserialize, Serialize};

use crate::UsbEndpoint;

/// Hubs can be five deep. The controller and its port come before them.
pub const MAX_PLACE: usize = 8;
pub const MAX_CLASSES: usize = 8;
/// In letters.
pub const MAX_DEVICE_NAME: usize = 64;
/// Longest text about a disk or a problem, in letters.
pub const MAX_ABOUT: usize = 256;

/// What a driver tells the manager about a device at its controller, whether
/// it can use it or not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbDevice {
    /// The way to it: the controller, its port and the port of each hub.
    pub place: Vec<u8>,
    pub vendor: u16,
    pub product: u16,
    /// Class, subclass and protocol of its functions, each only once.
    pub classes: Vec<u32>,
    pub name: String,
    /// Such as "keyboard". Empty if the driver cannot use it.
    pub used_as: String,
    /// At most [`crate::MAX_ENDPOINTS`]. Empty if the driver uses it.
    pub endpoints: Vec<UsbEndpoint>,
}

impl UsbDevice {
    /// Whether a driver could be made for it. Hubs always have one.
    pub fn needs_driver(&self) -> bool {
        let is_hub = |class: &u32| class >> 16 == 0x09;
        self.vendor != 0 && self.used_as.is_empty() && !self.classes.iter().any(is_hub)
    }

    /// Whether the driver of EvolOS for cameras can try it. Says nothing about
    /// whether it works.
    pub fn is_camera(&self) -> bool {
        const PICTURES: u32 = 0x0E02;
        self.classes.iter().any(|class| class >> 8 == PICTURES)
    }

    /// Its place as the hardware report writes it, such as "USB 1-3.2".
    pub fn port(&self) -> String {
        let (controller, ports) = self.place.split_first().unwrap_or((&0, &[]));
        let ports: Vec<String> = ports.iter().map(u8::to_string).collect();
        format!("USB {controller}-{}", ports.join("."))
    }
}

/// The company behind the first number of a PCI device.
pub fn maker(vendor: u16) -> Option<&'static str> {
    Some(match vendor {
        0x1002 | 0x1022 => "AMD",
        0x10DE => "NVIDIA",
        0x8086 => "Intel",
        0x10EC => "Realtek",
        0x14E4 => "Broadcom",
        0x168C | 0x1969 | 0x17CB => "Qualcomm",
        0x14C3 => "MediaTek",
        0x11AB => "Marvell",
        0x144D => "Samsung",
        0x15B7 => "SanDisk",
        0x1AF4 => "VirtIO",
        0x1B21 => "ASMedia",
        _ => return None,
    })
}

/// Puts the parts of a long text together again.
#[derive(Default)]
pub struct TextJoin {
    text: String,
}

impl TextJoin {
    /// Returns the whole text with its last part.
    pub fn add(&mut self, part: &str, last: bool) -> Option<String> {
        self.text += part;
        last.then(|| core::mem::take(&mut self.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn cameras_have_an_interface_for_pictures() {
        let camera = |classes| {
            let device = UsbDevice {
                classes,
                ..UsbDevice::default()
            };
            device.is_camera()
        };
        const CONTROL: u32 = 0x0E_0100;
        const SOUND: u32 = 0x01_0200;
        assert!(camera(vec![CONTROL, 0x0E_0200, SOUND]));
        assert!(camera(vec![0x0E_0201]));
        assert!(!camera(vec![CONTROL, SOUND]));
        assert!(!camera(vec![]));
    }
}
