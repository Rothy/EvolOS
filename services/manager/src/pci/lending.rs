//! PCI devices that a program from a person may drive. Only the manager writes
//! their configuration, the program gets registers and memory.

use alloc::{format, string::ToString, vec::Vec};
use evolos_cell::api::PAGE;
use evolos_protocol::{MAX_DEVICE_NAME, NetworkCard, PciRange, UsbDevice, maker};

use super::{
    BUS_MASTER, COMMAND, Configuration, Device, FIRST_BAR, HEADER, LAST_BAR, MAX_BYTES, MEMORY,
    NO_INTERRUPTS, PORTS, Registers, capability_list, measure, measure_ports, offered::is_offered,
    pause,
};

const INTERRUPT_LINE: u32 = 0x3C;

/// Source: PCI Code and ID Assignment Specification.
const POWER: u32 = 0x01;
const EXPRESS: u32 = 0x10;
const ADVANCED: u32 = 0x13;
const INTERRUPT_TABLE: u32 = 0x11;

/// A device that waits for a program, and how the firmware left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lendable {
    pub device: Device,
    pub bar: u8,
    /// Not always whole pages.
    pub registers: Registers,
    /// The registers are I/O ports.
    pub are_ports: bool,
    /// Places in the configuration that a reset clears.
    settings: Vec<(u32, u32)>,
}

/// Gives this card a driver for the network, and returns its place in the list.
/// Several cards can have the same numbers.
pub fn choose_card(cards: &mut [NetworkCard], device: &Device) -> Option<usize> {
    let numbers = (device.vendor, device.device);
    let is_free = |card: &NetworkCard| {
        !card.has_driver && !card.wireless && (card.vendor, card.device) == numbers
    };
    let place = cards.iter().position(is_free)?;
    cards[place].has_driver = true;
    Some(place)
}

/// Looks for the registers of the devices that wait. `picture` is where the
/// memory of the screen begins.
pub fn lendable(
    pci: &mut impl Configuration,
    all: &[Device],
    waiting: impl Iterator<Item = Device>,
    picture: Option<u64>,
) -> Vec<Lendable> {
    let mut starts: Vec<(&Device, u64)> = Vec::new();
    for device in all {
        let own = ranges(pci, device).into_iter();
        let memory = own.filter(|range| !range.are_ports);
        starts.extend(memory.map(|range| (device, range.start)));
    }
    let shows = |picture| {
        let before = starts.iter().filter(|(_, start)| *start <= picture);
        let (device, _) = before.max_by_key(|(_, start)| *start)?;
        (device.class >> 16 == 0x03).then_some(device.address)
    };
    let screen = picture.and_then(shows);
    let offered: Vec<Device> = waiting.filter(|it| is_offered(it, screen)).collect();
    // The cell of the program can only get whole pages.
    let is_safe = |registers: &Registers| {
        let page = registers.address / PAGE;
        let mut others = starts.iter().filter(|(_, start)| start / PAGE == page);
        others.all(|(other, _)| offered.contains(other))
    };
    let mut found = Vec::new();
    for &device in &offered {
        let ranges = ranges(pci, &device);
        let table = interrupt_table(pci, &device);
        let command = pause(pci, &device);
        let measured = ranges.into_iter().filter_map(|range| {
            let registers = match range.are_ports {
                true => measure_ports(pci, &device, range.bar)?,
                false => measure(pci, &device, range.bar).filter(is_safe)?,
            };
            Some((range, registers))
        });
        // Ports are slower, and huge memory holds pictures and not registers.
        let best = measured.min_by_key(|(range, registers)| {
            let is_huge = registers.bytes > MAX_BYTES;
            (range.are_ports, table == Some(range.bar), is_huge)
        });
        pci.write(device.address | COMMAND, command);
        let Some((range, mut registers)) = best else {
            continue;
        };
        registers.bytes = registers.bytes.min(MAX_BYTES);
        let bars = (0..=LAST_BAR).map(|bar| FIRST_BAR + 4 * bar);
        let places = bars.chain([HEADER, INTERRUPT_LINE]);
        let settings = places.map(|place| (place, pci.read(device.address | place)));
        found.push(Lendable {
            settings: settings.collect(),
            device,
            bar: range.bar as u8,
            registers,
            are_ports: range.are_ports,
        });
    }
    found
}

struct Range {
    bar: u32,
    start: u64,
    are_ports: bool,
}

/// Those that have an address.
fn ranges(pci: &mut impl Configuration, device: &Device) -> Vec<Range> {
    let count = match pci.read(device.address | HEADER) >> 16 & 0x7F {
        0 => LAST_BAR + 1,
        1 => 2,
        _ => 0,
    };
    let mut found = Vec::new();
    let mut bar = 0;
    while bar < count {
        let place = device.address | (FIRST_BAR + 4 * bar);
        let low = pci.read(place);
        let are_ports = low & 1 != 0;
        let is_wide = low & 7 == 4 && bar + 1 < count;
        let high = if is_wide { pci.read(place + 4) } else { 0 };
        let flags = if are_ports { 3 } else { 15 };
        let start = u64::from(high) << 32 | u64::from(low & !flags);
        if start != 0 {
            found.push(Range {
                bar,
                start,
                are_ports,
            });
        }
        bar += 1 + u32::from(is_wide);
    }
    found
}

/// The memory range that holds nothing but the table for interrupts, which no
/// program gets.
fn interrupt_table(pci: &mut impl Configuration, device: &Device) -> Option<u32> {
    let (at, _) = capability(pci, device, INTERRUPT_TABLE)?;
    let place = pci.read(device.address | (at + 4));
    (place & !7 == 0).then_some(place)
}

fn capability(pci: &mut impl Configuration, device: &Device, kind: u32) -> Option<(u32, u32)> {
    const LAST: u32 = 0xF4;
    let mut all = capability_list(pci, device).into_iter();
    all.find(|&(at, head)| head & 0xFF == kind && at <= LAST)
}

impl Lendable {
    /// Bus, device and function, as the limit for devices counts them.
    pub fn number(&self) -> u16 {
        (self.device.address >> 8) as u16
    }

    /// Where the chat finds it. No USB controller has the number 0.
    pub fn place(&self) -> [u8; 3] {
        let [bus, function] = self.number().to_be_bytes();
        [0, bus, function]
    }

    /// What the workshop learns about it.
    pub fn about(&self, kind: &str, reaches_all_memory: bool) -> UsbDevice {
        let name = match maker(self.device.vendor) {
            Some(maker) => format!("{kind} from {maker}"),
            None => kind.to_string(),
        };
        UsbDevice {
            place: self.place().into(),
            vendor: self.device.vendor,
            product: self.device.device,
            classes: [self.device.class].into(),
            name: name.chars().take(MAX_DEVICE_NAME).collect(),
            pci: Some(self.range(reaches_all_memory)),
            ..UsbDevice::default()
        }
    }

    pub fn range(&self, reaches_all_memory: bool) -> PciRange {
        PciRange {
            bar: self.bar,
            bytes: self.registers.bytes as u32,
            are_ports: self.are_ports,
            reaches_all_memory,
        }
    }

    /// Returns whether the device was asleep and needs a moment.
    pub fn wake(&self, pci: &mut impl Configuration) -> bool {
        const ASLEEP: u32 = 3;
        /// Writing a one clears it.
        const EVENT: u32 = 1 << 15;
        let Some((at, _)) = capability(pci, &self.device, POWER) else {
            return false;
        };
        let place = self.device.address | (at + 4);
        let state = pci.read(place) & 0xFFFF;
        let is_asleep = state & ASLEEP != 0;
        if is_asleep {
            pci.write(place, state & !(ASLEEP | EVENT));
        }
        is_asleep
    }

    /// Lets the device answer and reach memory. If this PC can limit it, the
    /// limit has to be there before.
    pub fn switch_on(&self, pci: &mut impl Configuration) {
        let own = self.device.address;
        pci.write(own | COMMAND, NO_INTERRUPTS);
        for &(place, value) in &self.settings {
            // The upper half of this place would start a test of the device.
            let kept = if place == HEADER { 0xFFFF } else { u32::MAX };
            pci.write(own | place, value & kept);
        }
        let registers = if self.are_ports { PORTS } else { MEMORY };
        pci.write(own | COMMAND, registers | BUS_MASTER | NO_INTERRUPTS);
    }

    /// The device reaches no memory from now on. Returns whether it is also
    /// reset, which takes it 100 ms.
    pub fn take_back(&self, pci: &mut impl Configuration) -> bool {
        const CAN_RESET: u32 = 1 << 28;
        const RESET: u32 = 1 << 15;
        const CAN_RESET_ADVANCED: u32 = 1 << 25;
        let own = self.device.address;
        pci.write(own | COMMAND, NO_INTERRUPTS);
        if let Some((at, _)) = capability(pci, &self.device, EXPRESS)
            && pci.read(own | (at + 4)) & CAN_RESET != 0
        {
            // The upper half holds events that are cleared by writing a one.
            let control = pci.read(own | (at + 8)) & 0xFFFF;
            pci.write(own | (at + 8), control | RESET);
            return true;
        }
        if let Some((at, head)) = capability(pci, &self.device, ADVANCED)
            && head & CAN_RESET_ADVANCED != 0
        {
            pci.write(own | (at + 4), 1);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pci::{HAS_CAPABILITIES, devices, tests::Fake};

    const CARD: u32 = 1 << 16 | 2 << 11;
    const NETWORK: u32 = 0x02_0000;

    /// Its first range has ports, the second one only 256 bytes.
    fn card() -> Fake {
        let mut fake = Fake::default();
        fake.device(CARD, 0x8139_10EC, NETWORK);
        fake.values.insert(CARD | FIRST_BAR, 0xC001);
        fake.range(CARD, 1, 0xFEBF_1000, 0x100);
        fake
    }

    fn found(fake: &mut Fake) -> Vec<Lendable> {
        let all = devices(fake);
        lendable(fake, &all, all.iter().copied(), None)
    }

    #[test]
    fn a_device_is_offered_with_its_registers() {
        let mut fake = card();
        fake.values.insert(CARD | COMMAND, 7);
        let found = found(&mut fake);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].registers.address, 0xFEBF_1000);
        assert_eq!(fake.values[&(CARD | COMMAND)], 7, "as before");
        let about = found[0].about("Network card", true);
        assert_eq!(
            about,
            UsbDevice {
                place: vec![0, 1, 0x10],
                vendor: 0x10EC,
                product: 0x8139,
                classes: vec![NETWORK],
                name: "Network card from Realtek".into(),
                pci: Some(PciRange {
                    bar: 1,
                    bytes: 256,
                    are_ports: false,
                    reaches_all_memory: true,
                }),
                ..UsbDevice::default()
            }
        );
        assert!(about.needs_driver());
        assert_eq!(about.port(), "PCI 01:02.0");
    }

    #[test]
    fn a_page_is_shared_only_with_devices_that_are_offered_too() {
        let other = 3 << 11;
        let mut fake = card();
        fake.values.remove(&(CARD | FIRST_BAR));
        fake.device(other, 0x1234_8086, 0x01_0600);
        fake.range(other, 0, 0xFEBF_1800, 0x100);
        assert_eq!(found(&mut fake), []);
        fake.device(other, 0x1234_8086, 0x04_0300);
        let shared = found(&mut fake);
        let places = shared.iter().map(|it| it.registers.address);
        assert_eq!(Vec::from_iter(places), [0xFEBF_1800, 0xFEBF_1000]);
        fake.device(other, 0x1234_8086, 0x01_0600);
        fake.range(other, 0, 0xFEBF_4000, 0x4000);
        assert_eq!(found(&mut fake).len(), 1, "each has pages of its own");
    }

    #[test]
    fn a_device_without_an_address_is_not_offered() {
        let mut fake = card();
        fake.values.remove(&(CARD | FIRST_BAR));
        fake.range(CARD, 1, 0, 0x100);
        assert_eq!(found(&mut fake), []);
    }

    #[test]
    fn a_device_with_ports_only_is_offered() {
        let mut fake = Fake::default();
        fake.device(CARD, 0x0002_1B36, 0x07_0002);
        fake.ports(CARD, 2, 0xC040, 8);
        let lent = found(&mut fake).remove(0);
        let registers = Registers {
            address: 0xC040,
            bytes: 8,
        };
        assert_eq!((lent.bar, lent.registers), (2, registers));
        assert!(lent.about("Serial port", false).pci.unwrap().are_ports);
        lent.switch_on(&mut fake);
        assert_eq!(fake.values[&(CARD | COMMAND)], 0x0405);
        // The board has its own ports down there.
        fake.ports(CARD, 2, 0x60, 8);
        assert_eq!(found(&mut fake), []);
    }

    #[test]
    fn the_range_with_the_registers_is_preferred() {
        let bar = |fake: &mut Fake| found(fake).remove(0).bar;
        let mut fake = card();
        fake.has_status = true;
        fake.range(CARD, 3, 0xFEBF_4000, 0x4000);
        assert_eq!(bar(&mut fake), 1);
        fake.values.insert(CARD | COMMAND, HAS_CAPABILITIES | 2);
        fake.capability(CARD, 0x40, &[0x11, 1]);
        assert_eq!(bar(&mut fake), 3, "the first has only interrupts");
        fake.values.insert(CARD | 0x44, 0x81);
        assert_eq!(bar(&mut fake), 1, "it also has registers");
        fake.range(CARD, 1, 0x40_0000_0000, 1 << 28);
        assert_eq!(bar(&mut fake), 3);
        fake.range(CARD, 3, 0, 0x4000);
        fake.values.remove(&(CARD | FIRST_BAR));
        let huge = found(&mut fake).remove(0);
        assert_eq!((huge.bar, huge.registers.bytes), (1, MAX_BYTES));
    }

    #[test]
    fn graphics_with_the_picture_are_not_offered() {
        const SCREEN: u32 = 2 << 11;
        const SECOND: u32 = 1 << 16;
        let mut fake = Fake::default();
        for (device, address) in [(SCREEN, 0x40_0000_0000), (SECOND, 0x60_0000_0000)] {
            fake.device(device, 0x1234_8086, 0x03_0000);
            fake.range(device, 0, address, 1 << 24);
        }
        let all = devices(&mut fake);
        for (picture, offered) in [
            (None, None),
            (Some(0x1000), None),
            (Some(0x40_0004_0000), Some(SECOND)),
            (Some(0x60_0000_0000), Some(SCREEN)),
        ] {
            let found = lendable(&mut fake, &all, all.iter().copied(), picture);
            let found = found.iter().map(|it| it.device.address);
            assert_eq!(Vec::from_iter(found), Vec::from_iter(offered));
        }
    }

    #[test]
    fn each_card_serves_the_network_once() {
        let device = devices(&mut card()).remove(0);
        let known = |device, has_driver| NetworkCard {
            vendor: 0x10EC,
            device,
            wireless: false,
            has_driver,
        };
        let mut cards = [known(1, true), known(0x8139, false), known(0x8139, false)];
        assert_eq!(choose_card(&mut cards, &device), Some(1));
        assert_eq!(choose_card(&mut cards, &device), Some(2));
        assert_eq!(choose_card(&mut cards, &device), None);
        assert!(cards.iter().all(|card| card.has_driver));
        assert_eq!(choose_card(&mut [known(1, false)], &device), None);
    }

    #[test]
    fn a_device_works_and_is_taken_back() {
        let mut fake = card();
        let lent = found(&mut fake).remove(0);
        assert!(!lent.wake(&mut fake));
        // As after a reset.
        for bar in 0..=LAST_BAR {
            fake.values.insert(CARD | (FIRST_BAR + 4 * bar), 0);
        }
        lent.switch_on(&mut fake);
        assert_eq!(fake.values[&(CARD | COMMAND)], 0x0406);
        assert_eq!(fake.values[&(CARD | FIRST_BAR)], 0xC001);
        assert_eq!(fake.values[&(CARD | (FIRST_BAR + 4))] & !15, 0xFEBF_1000);
        assert!(!lent.take_back(&mut fake), "it cannot be reset");
        assert_eq!(fake.values[&(CARD | COMMAND)], 0x0400);
    }

    #[test]
    fn a_device_is_woken_and_reset() {
        const EVENTS: u32 = 0x000F_0000;
        for (words, at, reset) in [
            (&[0x10, 1 << 28, EVENTS | 0x2810][..], 0x58, 0xA810),
            (&[0x0306_0013, 0], 0x54, 1),
        ] {
            let mut fake = card();
            fake.has_status = true;
            fake.values.insert(CARD | COMMAND, HAS_CAPABILITIES | 2);
            fake.capability(CARD, 0x40, &[0x01, 0x8103]);
            fake.capability(CARD, 0x50, words);
            let lent = found(&mut fake).remove(0);
            assert!(lent.wake(&mut fake));
            assert_eq!(fake.values[&(CARD | 0x44)], 0x0100);
            assert!(!lent.wake(&mut fake), "it is awake");
            assert!(lent.take_back(&mut fake));
            assert_eq!(fake.values[&(CARD | at)], reset);
            assert_eq!(fake.values[&(CARD | COMMAND)] & 0xFFFF, 0x0400);
        }
        let mut fake = card();
        fake.has_status = true;
        fake.values.insert(CARD | COMMAND, HAS_CAPABILITIES | 2);
        fake.capability(CARD, 0x50, &[0x10, 0, 0]);
        let lent = found(&mut fake).remove(0);
        assert!(!lent.take_back(&mut fake), "it says that it cannot");
    }
}
