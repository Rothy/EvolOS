//! Finds the devices on the PCI bus and the memory that controls them.

use alloc::vec::Vec;
use evolos_cell::api::PAGE;
use evolos_protocol::VirtioPart;

pub mod lending;
pub mod offered;

/// Access to the configuration of all devices. Addresses are laid out as the
/// port 0xCF8 expects them, without the highest bit.
pub trait Configuration {
    fn read(&mut self, address: u32) -> u32;
    fn write(&mut self, address: u32, value: u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    /// Where its configuration is.
    pub address: u32,
    pub vendor: u16,
    pub device: u16,
    /// Class, subclass and interface.
    pub class: u32,
    pub revision: u8,
    /// Vendor and number of the card or the board it is on.
    pub subsystem: Option<(u16, u16)>,
}

impl Device {
    pub fn is_network_card(&self) -> bool {
        self.class >> 16 == 0x02 || self.is_wireless()
    }

    pub fn is_wireless(&self) -> bool {
        matches!(self.class >> 8, 0x0280 | 0x0D20 | 0x0D21)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registers {
    pub address: u64,
    pub bytes: u64,
}

/// A structure of a VirtIO device and the memory pages around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Structure {
    pub part: VirtioPart,
    pub offset: u32,
    pub registers: Registers,
}

const NONE: u32 = 0xFFFF_FFFF;
const COMMAND: u32 = 0x04;
const CLASS: u32 = 0x08;
const HEADER: u32 = 0x0C;
const FIRST_BAR: u32 = 0x10;
const SUBSYSTEM: u32 = 0x2C;
const FIRST_CAPABILITY: u32 = 0x34;
const LAST_BAR: u32 = 5;

const PORTS: u32 = 1;
const MEMORY: u32 = 1 << 1;
const BUS_MASTER: u32 = 1 << 2;
const NO_INTERRUPTS: u32 = 1 << 10;
const HAS_CAPABILITIES: u32 = 1 << 20;
/// More would be a mistake of the device, the known ones need 64 KB.
const MAX_BYTES: u64 = 1 << 24;

pub fn devices(pci: &mut impl Configuration) -> Vec<Device> {
    let mut found = Vec::new();
    for slot in (0..1u32 << 24).step_by(1 << 11) {
        if pci.read(slot) == NONE {
            continue;
        }
        let functions = if pci.read(slot | HEADER) >> 23 & 1 != 0 {
            8
        } else {
            1
        };
        for function in 0..functions {
            let address = slot | function << 8;
            let ids = pci.read(address);
            if ids != NONE {
                let class = pci.read(address | CLASS);
                // Bridges have something else there.
                let is_normal = pci.read(address | HEADER) >> 16 & 0x7F == 0;
                let subsystem = is_normal.then(|| split(pci.read(address | SUBSYSTEM)));
                let (vendor, device) = split(ids);
                found.push(Device {
                    address,
                    vendor,
                    device,
                    class: class >> 8,
                    revision: class as u8,
                    subsystem: subsystem.filter(|&(vendor, _)| ![0, u16::MAX].contains(&vendor)),
                });
            }
        }
    }
    found
}

fn split(ids: u32) -> (u16, u16) {
    (ids as u16, (ids >> 16) as u16)
}

/// Switches a device on and returns its first memory range.
pub fn registers(pci: &mut impl Configuration, device: &Device) -> Option<Registers> {
    let command = pause(pci, device);
    let registers = memory_range(pci, device, 0);
    activate(pci, device, command);
    registers
}

/// Switches a VirtIO device on and returns the structures a driver needs.
/// Without all of them the device is of no use.
pub fn virtio(pci: &mut impl Configuration, device: &Device) -> Option<[Structure; 3]> {
    let found = capabilities(pci, device);
    let command = pause(pci, device);
    let mut ranges = [None; LAST_BAR as usize + 1];
    for bar in 0..=LAST_BAR {
        if found.iter().any(|capability| capability.bar == bar) {
            ranges[bar as usize] = memory_range(pci, device, bar);
        }
    }
    activate(pci, device, command);

    // The first usable one of each kind counts, as the specification demands.
    let first = |is_kind: fn(&VirtioPart) -> bool| {
        found
            .iter()
            .filter(|capability| is_kind(&capability.part))
            .find_map(|capability| capability.structure(ranges[capability.bar as usize]?))
    };
    Some([
        first(|part| matches!(part, VirtioPart::Common))?,
        first(|part| matches!(part, VirtioPart::Notify { .. }))?,
        first(|part| matches!(part, VirtioPart::Device))?,
    ])
}

struct Capability {
    part: VirtioPart,
    bar: u32,
    offset: u32,
    length: u32,
}

impl Capability {
    fn structure(&self, range: Registers) -> Option<Structure> {
        let alignment = match self.part {
            VirtioPart::Notify { .. } => 2,
            _ => 4,
        };
        let end = u64::from(self.offset) + u64::from(self.length);
        if self.length == 0 || end > range.bytes || !self.offset.is_multiple_of(alignment) {
            return None;
        }
        let start = u64::from(self.offset) / PAGE * PAGE;
        Some(Structure {
            part: self.part,
            offset: (u64::from(self.offset) - start) as u32,
            registers: Registers {
                address: range.address + start,
                bytes: end.next_multiple_of(PAGE) - start,
            },
        })
    }
}

/// The structures the device names in its list of capabilities.
fn capabilities(pci: &mut impl Configuration, device: &Device) -> Vec<Capability> {
    const VENDOR_SPECIFIC: u32 = 0x09;
    const LAST: u32 = 0xEC;
    let mut found = Vec::new();
    for (at, head) in capability_list(pci, device) {
        if head & 0xFF != VENDOR_SPECIFIC || at > LAST {
            continue;
        }
        let start = device.address | at;
        let part = match head >> 24 {
            1 => VirtioPart::Common,
            2 => VirtioPart::Notify {
                multiplier: pci.read(start + 16),
            },
            4 => VirtioPart::Device,
            _ => continue,
        };
        let bar = pci.read(start + 4) & 0xFF;
        if bar <= LAST_BAR {
            found.push(Capability {
                part,
                bar,
                offset: pci.read(start + 8),
                length: pci.read(start + 12),
            });
        }
    }
    found
}

/// Where each capability is, and its first word.
fn capability_list(pci: &mut impl Configuration, device: &Device) -> Vec<(u32, u32)> {
    /// The list lies behind the first 64 bytes, so more is a loop.
    const MOST: usize = (256 - 64) / 4;
    let mut found = Vec::new();
    if pci.read(device.address | COMMAND) & HAS_CAPABILITIES == 0 {
        return found;
    }
    let mut next = pci.read(device.address | FIRST_CAPABILITY) & 0xFC;
    while next >= 0x40 && found.len() < MOST {
        let head = pci.read(device.address | next);
        found.push((next, head));
        next = head >> 8 & 0xFC;
    }
    found
}

/// The device must not react while its ranges are measured.
fn pause(pci: &mut impl Configuration, device: &Device) -> u32 {
    // The upper half holds events that are cleared by writing a one.
    let command = pci.read(device.address | COMMAND) & 0xFFFF;
    let paused = command & !(PORTS | MEMORY | BUS_MASTER);
    pci.write(device.address | COMMAND, paused);
    command
}

fn activate(pci: &mut impl Configuration, device: &Device, command: u32) {
    let command = command | MEMORY | BUS_MASTER | NO_INTERRUPTS;
    pci.write(device.address | COMMAND, command);
}

/// A memory range of a paused device that fills whole pages.
fn memory_range(pci: &mut impl Configuration, device: &Device, bar: u32) -> Option<Registers> {
    let usable = PAGE..=MAX_BYTES;
    measure(pci, device, bar).filter(|registers| usable.contains(&registers.bytes))
}

/// Reads and measures a memory range of a paused device.
fn measure(pci: &mut impl Configuration, device: &Device, bar: u32) -> Option<Registers> {
    let lower = device.address | (FIRST_BAR + bar * 4);
    let upper = lower + 4;
    let low = pci.read(lower);
    if low & 1 != 0 {
        return None;
    }
    let wide = low >> 1 & 3 == 2;
    if wide && bar == LAST_BAR {
        return None;
    }
    let high = if wide { pci.read(upper) } else { 0 };
    let address = u64::from(high) << 32 | u64::from(low & !15);

    pci.write(lower, NONE);
    let mut size = u64::from(pci.read(lower) & !15) | u64::MAX << 32;
    pci.write(lower, low);
    if wide {
        pci.write(upper, NONE);
        size = size & 0xFFFF_FFFF | u64::from(pci.read(upper)) << 32;
        pci.write(upper, high);
    }
    let bytes = size.wrapping_neg();
    let plausible = address != 0 && bytes.is_power_of_two() && address.is_multiple_of(bytes);
    plausible.then_some(Registers { address, bytes })
}

/// Reads and measures the I/O ports of a paused device.
fn measure_ports(pci: &mut impl Configuration, device: &Device, bar: u32) -> Option<Registers> {
    /// Those below belong to the board.
    const FIRST: u32 = 0x1000;
    const END: u32 = 0x1_0000;
    let place = device.address | (FIRST_BAR + bar * 4);
    let value = pci.read(place);
    pci.write(place, NONE);
    // The upper half may be missing.
    let bytes = (pci.read(place) & !3 | !0xFFFF).wrapping_neg();
    pci.write(place, value);
    let first = value & !3;
    let plausible = bytes.is_power_of_two()
        && (FIRST..END).contains(&first)
        && first.is_multiple_of(bytes)
        && first + bytes <= END;
    plausible.then_some(Registers {
        address: first.into(),
        bytes: bytes.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const XHCI: u32 = 0x0C_0330;

    #[derive(Default)]
    pub struct Fake {
        pub values: HashMap<u32, u32>,
        /// Sizes of the memory ranges by the address of their first register.
        sizes: HashMap<u32, u64>,
        /// The upper half of the command stays, as with a real device.
        pub has_status: bool,
    }

    impl Fake {
        fn is_wide(&self, register: u32) -> bool {
            self.sizes.contains_key(&register) && self.values[&register] >> 1 & 3 == 2
        }

        pub fn device(&mut self, address: u32, ids: u32, class: u32) {
            for (offset, value) in [(0, ids), (COMMAND, 0xFFFF_0002), (CLASS, class << 8 | 0x31)] {
                self.values.insert(address | offset, value);
            }
        }

        pub fn range(&mut self, device: u32, bar: u32, address: u64, bytes: u64) {
            let register = device | (FIRST_BAR + 4 * bar);
            self.values.insert(register, address as u32 | 4);
            self.values.insert(register + 4, (address >> 32) as u32);
            self.sizes.insert(register, bytes);
        }

        pub fn ports(&mut self, device: u32, bar: u32, first: u32, count: u64) {
            let register = device | (FIRST_BAR + 4 * bar);
            self.values.insert(register, first | 1);
            self.sizes.insert(register, count);
        }

        fn controller(&mut self, device: u32, address: u64, bytes: u64) {
            self.device(device, 0xA12F_8086, XHCI);
            self.range(device, 0, address, bytes);
        }

        /// Appends to the list of capabilities.
        pub fn capability(&mut self, device: u32, at: u32, words: &[u32]) {
            let mut pointer = device | FIRST_CAPABILITY;
            let mut shift = 0;
            while let Some(next) = self
                .values
                .get(&pointer)
                .map(|value| value >> shift & 0xFF)
                .filter(|next| *next != 0)
            {
                pointer = device | next;
                shift = 8;
            }
            *self.values.entry(pointer).or_default() |= at << shift;
            for (index, word) in words.iter().enumerate() {
                self.values.insert(device | (at + 4 * index as u32), *word);
            }
        }

        fn all_registers(&mut self) -> Vec<Option<Registers>> {
            let devices = devices(self);
            devices
                .iter()
                .map(|device| registers(self, device))
                .collect()
        }
    }

    impl Configuration for Fake {
        fn read(&mut self, address: u32) -> u32 {
            let present = self.values.contains_key(&(address & !0xFF));
            let missing = if present { 0 } else { NONE };
            *self.values.get(&address).unwrap_or(&missing)
        }

        fn write(&mut self, address: u32, value: u32) {
            let is_range = (0x10..0x28).contains(&(address & 0xFF));
            let command = self.values[&(address & !0xFF | COMMAND)];
            if is_range {
                let active = PORTS | MEMORY;
                assert_eq!(command & active, 0, "changed while it was active");
            }
            let stored = if self.has_status && address & 0xFF == COMMAND {
                command & 0xFFFF_0000 | value & 0xFFFF
            } else if let Some(size) = self.sizes.get(&address) {
                let flags = if self.values[&address] & 1 != 0 {
                    3
                } else {
                    15
                };
                value & !(size - 1) as u32 | self.values[&address] & flags
            } else if is_range && self.is_wide(address - 4) {
                value & (!(self.sizes[&(address - 4)] - 1) >> 32) as u32
            } else {
                value
            };
            self.values.insert(address, stored);
        }
    }

    const NETWORK: u32 = 4 << 11;

    /// Like the network card of QEMU.
    fn network_card() -> Fake {
        let mut fake = Fake::default();
        fake.device(NETWORK, 0x1000_1AF4, 0x02_0000);
        fake.values.insert(NETWORK | COMMAND, HAS_CAPABILITIES | 3);
        fake.values.insert(NETWORK | FIRST_BAR, 0xC001);
        fake.range(NETWORK, 4, 0x38_0000_0000, 0x4000);
        fake.capability(NETWORK, 0x98, &[0x11, 0x1111, 0x2222]);
        fake.capability(NETWORK, 0x84, &[0x0514_0009, 0, 0, 0, 0]);
        fake.capability(NETWORK, 0x70, &[0x0214_0009, 4, 0x3000, 0x1000, 4]);
        fake.capability(NETWORK, 0x60, &[0x0410_0009, 4, 0x2000, 0x1000]);
        fake.capability(NETWORK, 0x50, &[0x0310_0009, 4, 0x1000, 0x1000]);
        fake.capability(NETWORK, 0x40, &[0x0110_0009, 4, 0, 0x1000]);
        fake
    }

    fn structures(fake: &mut Fake) -> Option<[Structure; 3]> {
        let device = devices(fake)[0];
        virtio(fake, &device)
    }

    #[test]
    fn devices_are_found_on_every_bus() {
        let mut fake = Fake::default();
        fake.controller(0x14 << 11, 0xDF10_0000, 0x1_0000);
        let far = 3 << 16 | 2 << 11;
        fake.device(far, 0x15B8_8086, 0x02_0000);
        fake.values.insert(far | HEADER, 0x80 << 16);
        fake.values.insert(far | SUBSYSTEM, 0x83E8_103C);
        fake.controller(far | 5 << 8, 0x60_0000_0000, 0x2000);
        let found = devices(&mut fake);
        let places: Vec<u32> = found.iter().map(|device| device.address).collect();
        assert_eq!(places, [0x14 << 11, far, far | 5 << 8]);
        assert_eq!(
            found[1],
            Device {
                address: far,
                vendor: 0x8086,
                device: 0x15B8,
                class: 0x02_0000,
                revision: 0x31,
                subsystem: Some((0x103C, 0x83E8)),
            }
        );
        assert_eq!(devices(&mut Fake::default()), []);
    }

    #[test]
    fn network_cards_are_recognized() {
        let device = |class| Device {
            address: 0,
            vendor: 0x8086,
            device: 1,
            class,
            revision: 0,
            subsystem: None,
        };
        assert!(device(0x02_0000).is_network_card() && !device(0x02_0000).is_wireless());
        assert!(device(0x02_8000).is_network_card() && device(0x02_8000).is_wireless());
        assert!(!device(XHCI).is_network_card());
        assert!(!device(0x0D_1100).is_network_card(), "Bluetooth");
    }

    #[test]
    fn a_device_is_switched_on_and_keeps_its_address() {
        let mut fake = Fake::default();
        let first = 0x14 << 11;
        fake.controller(first, 0xDF10_0000, 0x1_0000);
        fake.controller(5 << 11, 0x60_0000_0000, 0x2000);
        let mut found = fake.all_registers();
        found.sort_by_key(|registers| registers.map(|registers| registers.address));
        assert_eq!(
            found,
            [
                Some(Registers {
                    address: 0xDF10_0000,
                    bytes: 0x1_0000
                }),
                Some(Registers {
                    address: 0x60_0000_0000,
                    bytes: 0x2000
                }),
            ]
        );
        assert_eq!(fake.values[&(first | FIRST_BAR)], 0xDF10_0004);
        assert_eq!(fake.values[&(first | COMMAND)], 0x0406);
    }

    #[test]
    fn implausible_registers_are_left_alone() {
        let mut fake = Fake::default();
        fake.controller(1 << 11, 0, 0x1_0000);
        fake.controller(2 << 11, 0xDF10_0000, 1 << 30);
        fake.controller(3 << 11, 0xDF10_0000, 0x100);
        assert_eq!(fake.all_registers(), [None; 3]);
    }

    #[test]
    fn the_structures_of_virtio_are_found() {
        let mut fake = network_card();
        let page = |number: u64| Registers {
            address: 0x38_0000_0000 + number * PAGE,
            bytes: PAGE,
        };
        let expected = [
            (VirtioPart::Common, 0),
            (VirtioPart::Notify { multiplier: 4 }, 3),
            (VirtioPart::Device, 2),
        ]
        .map(|(part, number)| Structure {
            part,
            offset: 0,
            registers: page(number),
        });
        assert_eq!(structures(&mut fake), Some(expected));
        assert_eq!(fake.values[&(NETWORK | COMMAND)], 0x0407);
        assert_eq!(fake.values[&(NETWORK | 0x20)], 4);
        assert_eq!(fake.values[&(NETWORK | 0x24)], 0x38);
    }

    #[test]
    fn structures_within_a_page_get_whole_pages() {
        let mut fake = network_card();
        fake.values.insert(NETWORK | 0x68, 0x2FF0);
        fake.values.insert(NETWORK | 0x6C, 0x20);
        let device = structures(&mut fake).unwrap()[2];
        assert_eq!(device.offset, 0xFF0);
        assert_eq!(device.registers.address, 0x38_0000_2000);
        assert_eq!(device.registers.bytes, 2 * PAGE);
    }

    #[test]
    fn wrong_structures_are_refused() {
        for (offset, value) in [
            (0x48, 0x4000),
            (0x48, 0xFFFF_FFFC),
            (0x48, 2),
            (0x4C, 0),
            (0x4C, 0x4001),
            (0x44, 6),
            (0x44, 0),
            (0x44, 5),
            (0x40, 0x0810_0009),
            (0x50, 0x0310_5009),
        ] {
            let mut fake = network_card();
            fake.values.insert(NETWORK | offset, value);
            assert_eq!(structures(&mut fake), None, "{offset:#x} {value:#x}");
        }
        let mut fake = network_card();
        fake.values.insert(NETWORK | COMMAND, 3);
        assert_eq!(structures(&mut fake), None, "without a list");
    }

    #[test]
    fn the_first_structure_of_a_kind_counts() {
        let mut fake = network_card();
        fake.capability(NETWORK, 0xB0, &[0x0110_0009, 4, 0x1000, 0x1000]);
        let common = structures(&mut fake).unwrap()[0];
        assert_eq!(common.registers.address, 0x38_0000_0000);
    }
}
