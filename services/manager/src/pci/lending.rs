//! PCI devices that a program from a person may drive. Only the manager writes
//! their configuration, the program gets registers and memory.

use alloc::{format, string::ToString, vec::Vec};
use evolos_cell::api::PAGE;
use evolos_protocol::{MAX_DEVICE_NAME, NetworkCard, PciRange, UsbDevice, maker};

use super::{
    BUS_MASTER, COMMAND, Configuration, Device, FIRST_BAR, HEADER, LAST_BAR, MEMORY, NO_INTERRUPTS,
    Registers, capability_list, measure, pause,
};

const INTERRUPT_LINE: u32 = 0x3C;

/// Source: PCI Code and ID Assignment Specification.
const POWER: u32 = 0x01;
const EXPRESS: u32 = 0x10;
const ADVANCED: u32 = 0x13;

/// A device that waits for a program, and how the firmware left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lendable {
    pub device: Device,
    pub bar: u8,
    pub registers: Registers,
    /// Places in the configuration that a reset clears.
    settings: Vec<(u32, u32)>,
}

/// Kinds of devices that a program can do something with. A mistake with any
/// other could reach a disk, the screen, the firmware of this PC or its
/// voltages. Wi-Fi and Bluetooth need firmware that no program can bring.
pub fn is_offered(class: u32) -> bool {
    match (class >> 16, class >> 8 & 0xFF) {
        // The management engine of Intel is a 0780.
        (0x02 | 0x07, 0x80) => false,
        (0x02 | 0x04 | 0x07, _) => true,
        _ => false,
    }
}

/// Chooses this card for the network. There is only one network, so a card that
/// has a driver already goes first.
pub fn choose_card(cards: &mut [NetworkCard], device: &Device) -> bool {
    if cards.iter().any(|card| card.has_driver) {
        return false;
    }
    let mut cards = cards.iter_mut();
    let own = cards.find(|card| (card.vendor, card.device) == (device.vendor, device.device));
    own.map(|card| card.has_driver = true).is_some()
}

/// Looks for the registers of the devices that wait.
pub fn lendable(
    pci: &mut impl Configuration,
    all: &[Device],
    waiting: impl Iterator<Item = Device>,
) -> Vec<Lendable> {
    let mut starts: Vec<(u32, u64)> = Vec::new();
    for device in all {
        let own = ranges(pci, device).into_iter();
        starts.extend(own.map(|(_, start)| (device.address, start)));
    }
    let is_alone = |device: &Device, registers: &Registers| {
        let page = registers.address / PAGE;
        let mut others = starts.iter();
        registers.address.is_multiple_of(PAGE)
            && !others.any(|&(other, start)| other != device.address && start / PAGE == page)
    };
    let offered = waiting.filter(|device| is_offered(device.class));
    let find = |device: Device| {
        let bars = ranges(pci, &device);
        let command = pause(pci, &device);
        let found = bars.into_iter().find_map(|(bar, _)| {
            let registers = measure(pci, &device, bar)?;
            is_alone(&device, &registers).then_some((bar as u8, registers))
        });
        pci.write(device.address | COMMAND, command);
        let (bar, registers) = found?;
        let bars = (0..=LAST_BAR).map(|bar| FIRST_BAR + 4 * bar);
        let places = bars.chain([HEADER, INTERRUPT_LINE]);
        let settings = places.map(|place| (place, pci.read(device.address | place)));
        Some(Lendable {
            settings: settings.collect(),
            device,
            bar,
            registers,
        })
    };
    offered.filter_map(find).collect()
}

/// The numbers of the memory ranges that have an address, and the addresses.
fn ranges(pci: &mut impl Configuration, device: &Device) -> Vec<(u32, u64)> {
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
        let is_wide = low & 7 == 4 && bar + 1 < count;
        let high = if is_wide { pci.read(place + 4) } else { 0 };
        let start = u64::from(high) << 32 | u64::from(low & !15);
        if low & 1 == 0 && start != 0 {
            found.push((bar, start));
        }
        bar += 1 + u32::from(is_wide);
    }
    found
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
    pub fn about(&self, kind: &str) -> UsbDevice {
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
            pci: Some(PciRange {
                bar: self.bar,
                bytes: self.registers.bytes as u32,
            }),
            ..UsbDevice::default()
        }
    }

    /// Returns whether the device was asleep and needs a moment.
    pub fn wake(&self, pci: &mut impl Configuration) -> bool {
        const ASLEEP: u32 = 3;
        /// Writing a one clears it.
        const EVENT: u32 = 1 << 15;
        let Some((at, _)) = self.capability(pci, POWER) else {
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

    /// Lets the device answer and reach memory. The limit for it has to be
    /// there before.
    pub fn switch_on(&self, pci: &mut impl Configuration) {
        let own = self.device.address;
        pci.write(own | COMMAND, NO_INTERRUPTS);
        for &(place, value) in &self.settings {
            // The upper half of this place would start a test of the device.
            let kept = if place == HEADER { 0xFFFF } else { u32::MAX };
            pci.write(own | place, value & kept);
        }
        pci.write(own | COMMAND, MEMORY | BUS_MASTER | NO_INTERRUPTS);
    }

    /// The device reaches no memory from now on. Returns whether it is also
    /// reset, which takes it 100 ms.
    pub fn take_back(&self, pci: &mut impl Configuration) -> bool {
        const CAN_RESET: u32 = 1 << 28;
        const RESET: u32 = 1 << 15;
        const CAN_RESET_ADVANCED: u32 = 1 << 25;
        let own = self.device.address;
        pci.write(own | COMMAND, NO_INTERRUPTS);
        if let Some((at, _)) = self.capability(pci, EXPRESS)
            && pci.read(own | (at + 4)) & CAN_RESET != 0
        {
            // The upper half holds events that are cleared by writing a one.
            let control = pci.read(own | (at + 8)) & 0xFFFF;
            pci.write(own | (at + 8), control | RESET);
            return true;
        }
        if let Some((at, head)) = self.capability(pci, ADVANCED)
            && head & CAN_RESET_ADVANCED != 0
        {
            pci.write(own | (at + 4), 1);
            return true;
        }
        false
    }

    fn capability(&self, pci: &mut impl Configuration, kind: u32) -> Option<(u32, u32)> {
        const LAST: u32 = 0xF4;
        let mut all = capability_list(pci, &self.device).into_iter();
        all.find(|&(at, head)| head & 0xFF == kind && at <= LAST)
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
        lendable(fake, &all, all.iter().copied())
    }

    #[test]
    fn a_device_is_offered_with_its_registers() {
        let mut fake = card();
        fake.values.insert(CARD | COMMAND, 7);
        let found = found(&mut fake);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].registers.address, 0xFEBF_1000);
        assert_eq!(fake.values[&(CARD | COMMAND)], 7, "as before");
        let about = found[0].about("Network card");
        assert_eq!(
            about,
            UsbDevice {
                place: vec![0, 1, 0x10],
                vendor: 0x10EC,
                product: 0x8139,
                classes: vec![NETWORK],
                name: "Network card from Realtek".into(),
                pci: Some(PciRange { bar: 1, bytes: 256 }),
                ..UsbDevice::default()
            }
        );
        assert!(about.needs_driver());
        assert_eq!(about.port(), "PCI 01:02.0");
    }

    #[test]
    fn registers_in_a_page_with_other_devices_are_not_offered() {
        let other = 3 << 11;
        let mut fake = card();
        fake.device(other, 0x1234_8086, 0x01_0600);
        fake.range(other, 0, 0xFEBF_1800, 0x100);
        assert_eq!(found(&mut fake), []);
        fake.range(other, 0, 0xFEBF_2000, 0x4000);
        assert_eq!(found(&mut fake).len(), 1, "each has pages of its own");

        for address in [0xFEBF_1100, 0] {
            let mut fake = card();
            fake.range(CARD, 1, address, 0x100);
            assert_eq!(found(&mut fake), [], "{address:#x}");
        }
    }

    #[test]
    fn dangerous_kinds_are_never_offered() {
        for class in [0x02_0000, 0x04_0300, 0x04_8000, 0x07_0002] {
            assert!(is_offered(class), "{class:06x}");
        }
        for class in [
            0x01_0802, 0x02_8000, 0x03_0000, 0x05_8000, 0x06_0400, 0x07_8000, 0x08_0501, 0x0C_0330,
            0x0C_0500, 0x0C_8000, 0x0D_1100, 0x10_8000, 0x11_8000, 0xFF_0000,
        ] {
            assert!(!is_offered(class), "{class:06x}");
        }
    }

    #[test]
    fn a_card_serves_the_network_if_no_other_has_a_driver() {
        let device = devices(&mut card()).remove(0);
        let known = |device, has_driver| NetworkCard {
            vendor: 0x10EC,
            device,
            wireless: false,
            has_driver,
        };
        let mut cards = [known(1, false), known(0x8139, false)];
        assert!(choose_card(&mut cards, &device));
        assert_eq!(cards, [known(1, false), known(0x8139, true)]);
        let mut cards = [known(1, true), known(0x8139, false)];
        assert!(!choose_card(&mut cards, &device));
        assert_eq!(cards, [known(1, true), known(0x8139, false)]);
        assert!(!choose_card(&mut [known(1, false)], &device));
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
