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

/// How a device is connected. The same numbers mean another device elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bus {
    #[default]
    Usb,
    Pci,
}

impl Bus {
    /// Also in `driver.toml`.
    pub const fn name(self) -> &'static str {
        match self {
            Bus::Usb => "usb",
            Bus::Pci => "pci",
        }
    }
}

/// All that tells one kind of device from another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIds {
    pub bus: Bus,
    pub vendor: u16,
    pub product: u16,
}

impl DeviceIds {
    pub const fn usb(vendor: u16, product: u16) -> Self {
        DeviceIds {
            bus: Bus::Usb,
            vendor,
            product,
        }
    }

    pub const fn pci(vendor: u16, product: u16) -> Self {
        DeviceIds {
            bus: Bus::Pci,
            vendor,
            product,
        }
    }
}

/// What the driver of a PCI device gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PciRange {
    /// Which of its six ranges with registers it is, from 0.
    pub bar: u8,
    pub bytes: u32,
    /// The registers are I/O ports and not memory.
    pub are_ports: bool,
    /// Nothing keeps the device from memory that is not its own, because the PC
    /// has no VT-d or it is off.
    pub reaches_all_memory: bool,
}

/// What a driver tells the manager about a device at its controller, whether
/// it can use it or not. The manager tells the same about PCI devices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbDevice {
    /// The way to it: the controller, its port and the port of each hub.
    /// For PCI a zero, the bus, and device with function.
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
    /// Only a PCI device has it.
    pub pci: Option<PciRange>,
}

impl UsbDevice {
    pub const fn ids(&self) -> DeviceIds {
        let (vendor, product) = (self.vendor, self.product);
        match self.pci {
            Some(_) => DeviceIds::pci(vendor, product),
            None => DeviceIds::usb(vendor, product),
        }
    }

    /// Whether a driver could be made for it. Hubs always have one.
    pub fn needs_driver(&self) -> bool {
        let is_hub = |class: &u32| class >> 16 == 0x09;
        self.vendor != 0 && self.used_as.is_empty() && !self.classes.iter().any(is_hub)
    }

    /// Whether the driver of EvolOS for cameras can try it. Says nothing about
    /// whether it works.
    pub fn is_camera(&self) -> bool {
        const PICTURES: u32 = 0x0E02;
        self.pci.is_none() && self.classes.iter().any(|class| class >> 8 == PICTURES)
    }

    /// Whether EvolOS can use it for its network with a driver from the workshop.
    pub fn is_network_card(&self) -> bool {
        // Joining a Wi-Fi network needs more than frames.
        let is_card = |class: &u32| class >> 16 == 0x02 && class >> 8 != 0x0280;
        self.pci.is_some() && self.classes.iter().any(is_card)
    }

    /// Its place as the hardware report writes it, such as "USB 1-3.2".
    pub fn port(&self) -> String {
        if let (Some(_), [_, bus, function]) = (self.pci, self.place.as_slice()) {
            return pci_port(*bus, *function);
        }
        let (controller, ports) = self.place.split_first().unwrap_or((&0, &[]));
        let ports: Vec<String> = ports.iter().map(u8::to_string).collect();
        format!("USB {controller}-{}", ports.join("."))
    }
}

/// The upper five bits of the last number are the device on its bus.
pub fn pci_port(bus: u8, function: u8) -> String {
    format!("PCI {bus:02x}:{:02x}.{}", function >> 3, function & 7)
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

    #[test]
    fn only_a_card_with_a_cable_serves_the_network() {
        for (class, pci, serves) in [
            (0x02_0000, Some(PciRange::default()), true),
            (0x02_8000, Some(PciRange::default()), false),
            (0x04_0300, Some(PciRange::default()), false),
            (0x02_0000, None, false),
        ] {
            let device = UsbDevice {
                classes: vec![class],
                pci,
                ..UsbDevice::default()
            };
            assert_eq!(device.is_network_card(), serves, "{class:06x}");
        }
    }

    #[test]
    fn the_same_numbers_mean_another_device_on_another_bus() {
        let usb = UsbDevice {
            place: vec![1, 3, 2],
            vendor: 0x8086,
            product: 1,
            ..UsbDevice::default()
        };
        let pci = UsbDevice {
            place: vec![0, 0x1F, 0xFB],
            pci: Some(PciRange::default()),
            ..usb.clone()
        };
        assert_eq!(usb.port(), "USB 1-3.2");
        assert_eq!(pci.port(), "PCI 1f:1f.3");
        assert_eq!(usb.ids(), DeviceIds::usb(0x8086, 1));
        assert_eq!(pci.ids(), DeviceIds::pci(0x8086, 1));
        assert_ne!(usb.ids(), pci.ids());
    }
}
