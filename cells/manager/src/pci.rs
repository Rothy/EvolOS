//! Finds USB controllers on the PCI bus.

use alloc::vec::Vec;
use evolos_cell::api::PAGE;

/// Access to the configuration of all devices. Addresses are laid out as the
/// port 0xCF8 expects them, without the highest bit.
pub trait Configuration {
    fn read(&mut self, address: u32) -> u32;
    fn write(&mut self, address: u32, value: u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registers {
    pub address: u64,
    pub bytes: u64,
}

/// Class, subclass and interface of an xHCI controller.
const XHCI: u32 = 0x0C_0330;
const NONE: u32 = 0xFFFF_FFFF;
const COMMAND: u32 = 0x04;
const CLASS: u32 = 0x08;
const HEADER: u32 = 0x0C;
const FIRST_BAR: u32 = 0x10;
const SECOND_BAR: u32 = 0x14;

const MEMORY: u32 = 1 << 1;
const BUS_MASTER: u32 = 1 << 2;
const NO_INTERRUPTS: u32 = 1 << 10;
/// More would be a mistake of the device, a real one needs 64 KB.
const MAX_BYTES: u64 = 1 << 24;

/// Finds every xHCI controller, switches it on and returns its registers.
pub fn usb_controllers(pci: &mut impl Configuration) -> Vec<Registers> {
    let mut found = Vec::new();
    for device in (0..1u32 << 24).step_by(1 << 11) {
        if pci.read(device) == NONE {
            continue;
        }
        let functions = if pci.read(device | HEADER) >> 23 & 1 != 0 {
            8
        } else {
            1
        };
        for function in 0..functions {
            let device = device | function << 8;
            if pci.read(device) != NONE && pci.read(device | CLASS) >> 8 == XHCI {
                found.extend(activate(pci, device));
            }
        }
    }
    found
}

fn activate(pci: &mut impl Configuration, device: u32) -> Option<Registers> {
    let low = pci.read(device | FIRST_BAR);
    if low & 1 != 0 {
        return None;
    }
    let wide = low >> 1 & 3 == 2;
    let high = if wide {
        pci.read(device | SECOND_BAR)
    } else {
        0
    };
    let address = u64::from(high) << 32 | u64::from(low & !15);

    // The upper half holds events that are cleared by writing a one.
    let command = pci.read(device | COMMAND) & 0xFFFF;
    pci.write(device | COMMAND, command & !(MEMORY | BUS_MASTER));
    pci.write(device | FIRST_BAR, NONE);
    let mut size = u64::from(pci.read(device | FIRST_BAR) & !15) | u64::MAX << 32;
    pci.write(device | FIRST_BAR, low);
    if wide {
        pci.write(device | SECOND_BAR, NONE);
        size = size & 0xFFFF_FFFF | u64::from(pci.read(device | SECOND_BAR)) << 32;
        pci.write(device | SECOND_BAR, high);
    }
    let bytes = size.wrapping_neg();
    let command = command | MEMORY | BUS_MASTER | NO_INTERRUPTS;
    pci.write(device | COMMAND, command);

    let plausible = address != 0
        && bytes.is_power_of_two()
        && (PAGE..=MAX_BYTES).contains(&bytes)
        && address.is_multiple_of(bytes);
    plausible.then_some(Registers { address, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake {
        values: HashMap<u32, u32>,
        sizes: HashMap<u32, u64>,
    }

    impl Configuration for Fake {
        fn read(&mut self, address: u32) -> u32 {
            let present = self.values.contains_key(&(address & !0xFF));
            let missing = if present { 0 } else { NONE };
            *self.values.get(&address).unwrap_or(&missing)
        }

        fn write(&mut self, address: u32, value: u32) {
            let device = address & !0xFF;
            let command = self.values[&(device | COMMAND)];
            let stored = match (address & 0xFF, self.sizes.get(&device)) {
                (0x10 | 0x14, Some(size)) => {
                    assert_eq!(command & MEMORY, 0, "changed while it was active");
                    let mask = if address & 0xFF == 0x10 {
                        !(size - 1) as u32
                    } else {
                        (!(size - 1) >> 32) as u32
                    };
                    let kind = self.values[&(device | 0x10)] & 15;
                    let kind = if address & 0xFF == 0x10 { kind } else { 0 };
                    value & mask | kind
                }
                _ => value,
            };
            self.values.insert(address, stored);
        }
    }

    fn controller(fake: &mut Fake, device: u32, address: u64, bytes: u64) {
        for (offset, value) in [
            (0x00, 0xA12F_8086),
            (COMMAND, 0xFFFF_0002),
            (CLASS, XHCI << 8 | 0x31),
            (FIRST_BAR, address as u32 | 4),
            (SECOND_BAR, (address >> 32) as u32),
        ] {
            fake.values.insert(device | offset, value);
        }
        fake.sizes.insert(device, bytes);
    }

    fn empty() -> Fake {
        Fake {
            values: HashMap::new(),
            sizes: HashMap::new(),
        }
    }

    #[test]
    fn controllers_are_found_on_every_bus() {
        let mut fake = empty();
        controller(&mut fake, 0x14 << 11, 0xDF10_0000, 0x1_0000);
        let far = 3 << 16 | 2 << 11;
        fake.values.insert(far, 1);
        fake.values.insert(far | HEADER, 0x80 << 16);
        controller(&mut fake, far | 5 << 8, 0x60_0000_0000, 0x2000);
        assert_eq!(
            usb_controllers(&mut fake),
            [
                Registers {
                    address: 0xDF10_0000,
                    bytes: 0x1_0000
                },
                Registers {
                    address: 0x60_0000_0000,
                    bytes: 0x2000
                },
            ]
        );
        let first = 0x14 << 11;
        assert_eq!(fake.values[&(first | FIRST_BAR)], 0xDF10_0004);
        assert_eq!(fake.values[&(first | COMMAND)], 0x0406);
    }

    #[test]
    fn implausible_controllers_are_left_alone() {
        let mut fake = empty();
        controller(&mut fake, 1 << 11, 0, 0x1_0000);
        controller(&mut fake, 2 << 11, 0xDF10_0000, 1 << 30);
        controller(&mut fake, 3 << 11, 0xDF10_0000, 0x100);
        assert_eq!(usb_controllers(&mut fake), []);
        assert_eq!(usb_controllers(&mut empty()), []);
    }
}
