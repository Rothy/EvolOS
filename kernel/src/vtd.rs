//! What the registers, commands and reports of a VT-d unit mean. The boot
//! loader reads and writes them. Sources: `SOURCES.md`.

use core::{fmt, ops::RangeInclusive};

/// More drivers with devices than any PC has.
const MAX_DOMAINS: u64 = 255;

/// What a unit can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abilities {
    /// Bit 0 for tables with three levels, bit 1 for four.
    pub levels: u8,
    pub domains: usize,
    /// Where the reports of faults begin and how many fit.
    pub faults: u64,
    pub fault_count: u64,
    pub limits_interrupts: bool,
    pub knows_long_ids: bool,
    /// The firmware may have closed memory for all devices.
    pub closes_memory: bool,
}

impl Abilities {
    /// `None` if it lacks something that EvolOS needs. `bytes` is the size of
    /// its registers.
    pub fn read(capability: u64, extended: u64, bytes: u64) -> Option<Abilities> {
        const OLD_BUFFERS: u64 = 1 << 4;
        const QUEUE: u64 = 1 << 1;

        let faults = (capability >> 24 & 0x3FF) * 16;
        let fault_count = (capability >> 40 & 0xFF) + 1;
        let abilities = Abilities {
            levels: (capability >> 9 & 3) as u8,
            domains: ((1 << (4 + 2 * (capability & 7))) - 1).min(MAX_DOMAINS) as usize,
            faults,
            fault_count,
            limits_interrupts: extended >> 3 & 1 != 0,
            knows_long_ids: extended >> 4 & 1 != 0,
            closes_memory: capability >> 5 & 3 != 0,
        };
        let is_usable = extended & QUEUE != 0
            && capability & OLD_BUFFERS == 0
            && abilities.levels != 0
            && faults > 0
            && faults + fault_count * 16 <= bytes;
        is_usable.then_some(abilities)
    }
}

/// Commands for the queue, valid for everything the unit remembers.
pub const FORGET_DEVICES: u128 = 1 | 1 << 4;
/// Also waits until reads and writes that are under way have arrived.
pub const FORGET_MEMORY: u128 = 2 | 1 << 4 | 1 << 6 | 1 << 7;
pub const FORGET_INTERRUPTS: u128 = 4;

/// The unit writes `number` to `address` when all commands before are done.
pub fn answer(address: u64, number: u32) -> u128 {
    5 | 1 << 5 | u128::from(number) << 32 | u128::from(address) << 64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Read,
    Write,
    Interrupt,
}

/// Something a device tried and the unit refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Bus, device and function.
    pub device: u16,
    pub attempt: Attempt,
    pub address: u64,
}

impl Fault {
    /// `None` if the place for a report is empty.
    pub fn read(low: u64, high: u64) -> Option<Fault> {
        const INTERRUPTS: RangeInclusive<u64> = 0x20..=0x27;
        const IS_READ: u64 = 1 << 62;

        let attempt = match high >> 32 & 0xFF {
            reason if INTERRUPTS.contains(&reason) => Attempt::Interrupt,
            _ if high & IS_READ != 0 => Attempt::Read,
            _ => Attempt::Write,
        };
        (high >> 63 != 0).then_some(Fault {
            device: high as u16,
            attempt,
            address: low & !0xFFF,
        })
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Fault {
            device, address, ..
        } = *self;
        let (bus, number, function) = (device >> 8, device >> 3 & 31, device & 7);
        write!(f, "device {bus:02x}:{number:02x}.{function} may not ")?;
        match self.attempt {
            Attempt::Read => write!(f, "read at {address:#x}"),
            Attempt::Write => write!(f, "write at {address:#x}"),
            Attempt::Interrupt => write!(f, "interrupt the processor"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// As QEMU 11.2 describes its unit.
    const CAPABILITY: u64 = 0x80D2_008C_222F_0606;
    const EXTENDED: u64 = 0x00F0_0F4A;

    #[test]
    fn abilities_of_a_unit() {
        let expected = Abilities {
            levels: 3,
            domains: 255,
            faults: 0x220,
            fault_count: 1,
            limits_interrupts: true,
            knows_long_ids: false,
            closes_memory: false,
        };
        let read = |capability, extended| Abilities::read(capability, extended, 0x1000);
        assert_eq!(read(CAPABILITY, EXTENDED), Some(expected));

        let long = read(CAPABILITY, EXTENDED | 1 << 4).unwrap();
        assert!(long.knows_long_ids);
        let few = read(CAPABILITY & !7, EXTENDED).unwrap();
        assert_eq!(few.domains, 15);
        let closes = read(CAPABILITY | 1 << 6, EXTENDED).unwrap();
        assert!(closes.closes_memory);

        assert_eq!(read(CAPABILITY, EXTENDED & !2), None, "no queue");
        assert_eq!(read(CAPABILITY | 1 << 4, EXTENDED), None, "old buffers");
        let five_levels = CAPABILITY & !(0x1F << 8) | 1 << 11;
        assert_eq!(read(five_levels, EXTENDED), None);
        let far_reports = CAPABILITY | 0x3FF << 24;
        assert_eq!(read(far_reports, EXTENDED), None);
        for strange in [0, u64::MAX] {
            assert_eq!(read(strange, strange), None);
        }
    }

    #[test]
    fn commands_are_as_specified() {
        assert_eq!(FORGET_DEVICES, 0x11);
        assert_eq!(FORGET_MEMORY, 0xD2);
        let expected = 0x0000_0000_1234_5008_0000_0007_0000_0025;
        assert_eq!(answer(0x1234_5008, 7), expected);
    }

    #[test]
    fn faults_say_who_tried_what() {
        const VALID: u64 = 1 << 63;
        assert_eq!(Fault::read(0x1000, 0xA0), None);
        for (high, text) in [
            (
                5 << 32 | 0x00A3,
                "device 00:14.3 may not write at 0x7a001000",
            ),
            (
                1 << 62 | 6 << 32 | 0x03F9,
                "device 03:1f.1 may not read at 0x7a001000",
            ),
            (
                0x25 << 32 | 0x0100,
                "device 01:00.0 may not interrupt the processor",
            ),
        ] {
            let fault = Fault::read(0x7A00_1ABC, VALID | high).unwrap();
            assert_eq!(fault.to_string(), text);
        }
    }
}
