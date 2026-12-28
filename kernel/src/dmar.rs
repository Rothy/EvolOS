//! Reads the table of the firmware about VT-d, called DMAR. It may contain
//! anything, so nothing here trusts a length or an address.

use alloc::vec::Vec;
use evolos_api::PAGE;

/// The kernel sees the registers of devices below 4 GB.
const REGISTERS_END: u64 = 1 << 32;
/// Three levels of tables reach this far.
const MEMORY_END: u64 = 1 << 39;
/// More than any graphics unit takes for its picture.
const MAX_REGION: u64 = 4 << 30;
const MAX_UNITS: usize = 16;
const MAX_REGIONS: usize = 64;
const MAX_BRIDGES: usize = 16;

/// What the firmware tells about VT-d.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dmar {
    /// First and next address of the registers of every unit.
    pub units: Vec<(u64, u64)>,
    pub regions: Vec<Region>,
    pub limits_interrupts: bool,
}

/// Memory that devices need even without a driver.
#[derive(Debug, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    pub end: u64,
    /// Bus, device and function as VT-d writes them.
    pub devices: Vec<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The firmware does not want it to be used.
    OptOut,
    Broken,
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<u64> {
    let mut number = [0; 8];
    number[..N].copy_from_slice(bytes.get(at..at + N)?);
    Some(u64::from_le_bytes(number))
}

/// Splits off the first entry.
fn split(bytes: &[u8], length: Option<u64>, least: usize) -> Option<(&[u8], &[u8])> {
    let length = length? as usize;
    (length >= least).then(|| bytes.split_at_checked(length))?
}

/// `secondary` returns the number of the bus behind a bridge.
pub fn read(table: &[u8], secondary: &mut dyn FnMut(u16) -> Option<u8>) -> Result<Dmar, Refusal> {
    const INTERRUPTS: u64 = 1 << 0;
    const OPT_OUT: u64 = 1 << 3;

    let flags = number::<1>(table, 37).ok_or(Refusal::Broken)?;
    if flags & OPT_OUT != 0 {
        return Err(Refusal::OptOut);
    }
    let dmar = structures(table, secondary).ok_or(Refusal::Broken)?;
    Ok(Dmar {
        limits_interrupts: flags & INTERRUPTS != 0,
        ..dmar
    })
}

fn structures(table: &[u8], secondary: &mut dyn FnMut(u16) -> Option<u8>) -> Option<Dmar> {
    const UNIT: u64 = 0;
    const REGION: u64 = 1;

    let mut dmar = Dmar::default();
    let mut rest = table.get(48..)?;
    while !rest.is_empty() {
        let (entry, next) = split(rest, number::<2>(rest, 2), 4)?;
        rest = next;
        match number::<2>(entry, 0)? {
            UNIT => dmar.units.push(unit(entry)?),
            REGION => dmar.regions.push(region(entry, secondary)?),
            _ => {}
        }
    }
    let is_plausible = (1..=MAX_UNITS).contains(&dmar.units.len());
    (is_plausible && dmar.regions.len() <= MAX_REGIONS).then_some(dmar)
}

fn unit(entry: &[u8]) -> Option<(u64, u64)> {
    let pages = 1 << (number::<1>(entry, 5)? & 0xF);
    let segment = number::<2>(entry, 6)?;
    let start = number::<8>(entry, 8)?;
    let end = start.checked_add(pages * PAGE)?;
    let fits = segment == 0 && start > 0 && start.is_multiple_of(PAGE) && end <= REGISTERS_END;
    fits.then_some((start, end))
}

fn region(entry: &[u8], secondary: &mut dyn FnMut(u16) -> Option<u8>) -> Option<Region> {
    let segment = number::<2>(entry, 6)?;
    let start = number::<8>(entry, 8)?;
    let end = number::<8>(entry, 16)?.checked_add(1)?;
    let fits = segment == 0 && start < end && end <= MEMORY_END && end - start <= MAX_REGION;
    if !fits || !(start | end).is_multiple_of(PAGE) {
        return None;
    }
    let mut devices = Vec::new();
    let mut rest = entry.get(24..)?;
    while !rest.is_empty() {
        let (scope, next) = split(rest, number::<1>(rest, 1), 8)?;
        rest = next;
        devices.extend(device(scope, secondary));
    }
    Some(Region {
        start,
        end,
        devices,
    })
}

/// Follows the path over the bridges. `None` if there is no such device.
fn device(scope: &[u8], secondary: &mut dyn FnMut(u16) -> Option<u8>) -> Option<u16> {
    let mut bus = *scope.get(5)?;
    let path = scope.get(6..)?.as_chunks::<2>().0;
    let ([device, function], bridges) = path.split_last()?;
    if bridges.len() > MAX_BRIDGES {
        return None;
    }
    for &[device, function] in bridges {
        bus = secondary(source(bus, device, function)?)?;
    }
    source(bus, *device, *function)
}

fn source(bus: u8, device: u8, function: u8) -> Option<u16> {
    let fits = device < 32 && function < 8;
    fits.then(|| u16::from(bus) << 8 | u16::from(device) << 3 | u16::from(function))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn structure(kind: u16, content: &[u8]) -> Vec<u8> {
        let mut entry = kind.to_le_bytes().to_vec();
        entry.extend((content.len() as u16 + 4).to_le_bytes());
        entry.extend(content);
        entry
    }

    fn unit(start: u64) -> Vec<u8> {
        structure(0, &[&[1, 0, 0, 0], &start.to_le_bytes()[..]].concat())
    }

    fn region(start: u64, last: u64, scopes: &[&[u8]]) -> Vec<u8> {
        let numbers = [&[0; 4][..], &start.to_le_bytes(), &last.to_le_bytes()].concat();
        structure(1, &[numbers, scopes.concat()].concat())
    }

    fn table(flags: u8, structures: &[Vec<u8>]) -> Vec<u8> {
        let mut table = b"DMAR".to_vec();
        table.resize(48, 0);
        table[36] = 38;
        table[37] = flags;
        table.extend(structures.concat());
        table
    }

    fn read(table: &[u8]) -> Result<Dmar, Refusal> {
        super::read(table, &mut |bridge| (bridge == 0x00E0).then_some(3))
    }

    #[test]
    fn a_usual_pc() {
        let usb = [1, 8, 0, 0, 0, 0, 0x14, 0];
        let behind_a_bridge = [1, 10, 0, 0, 0, 0, 0x1C, 0, 2, 1];
        let gone = [1, 10, 0, 0, 0, 0, 0x1D, 0, 0, 0];
        let table = table(
            5,
            &[
                unit(0xFED9_0000),
                unit(0xFED9_1000),
                structure(3, &[0; 16]),
                region(0x7A00_0000, 0x7A01_FFFF, &[&usb, &behind_a_bridge, &gone]),
                structure(99, &[]),
            ],
        );
        let expected = Dmar {
            units: vec![(0xFED9_0000, 0xFED9_1000), (0xFED9_1000, 0xFED9_2000)],
            regions: vec![Region {
                start: 0x7A00_0000,
                end: 0x7A02_0000,
                devices: vec![0x00A0, 0x0311],
            }],
            limits_interrupts: true,
        };
        assert_eq!(read(&table), Ok(expected));
    }

    #[test]
    fn the_firmware_can_refuse() {
        let units = [unit(0xFED9_0000)];
        assert_eq!(read(&table(8, &units)), Err(Refusal::OptOut));
        assert!(!read(&table(0, &units)).unwrap().limits_interrupts);
    }

    #[test]
    fn strange_addresses_are_broken() {
        let good = || unit(0xFED9_0000);
        let mut other_segment = good();
        other_segment[6] = 1;
        let mut large = unit(0xFFFF_0000);
        large[5] = 15;
        for structures in [
            vec![],
            vec![unit(0)],
            vec![unit(0xFED9_0010)],
            vec![unit(1 << 32)],
            vec![unit(u64::MAX - 0xFFF)],
            vec![other_segment],
            vec![large],
            vec![good(); MAX_UNITS + 1],
            vec![good(), region(0x1000, 0x1FFE, &[])],
            vec![good(), region(0x1800, 0x1FFF, &[])],
            vec![good(), region(0x2000, 0x1FFF, &[])],
            vec![good(), region(0, u64::MAX, &[])],
            vec![good(), region(0x1000, 0x1_0000_1FFF, &[])],
            vec![good(), region((1 << 39) - 0x1000, 1 << 39 | 0xFFF, &[])],
            vec![good(), region(0x1000, 0x1FFF, &[&[1, 0]])],
            vec![good(), region(0x1000, 0x1FFF, &[&[1, 9, 0, 0, 0, 0, 1, 0]])],
        ] {
            let table = table(1, &structures);
            assert_eq!(read(&table), Err(Refusal::Broken), "{table:02x?}");
        }
    }

    #[test]
    fn nothing_brings_it_down() {
        let scope = [1, 10, 0, 0, 0, 0, 0x1C, 0, 2, 1];
        let good = table(
            1,
            &[unit(0xFED9_0000), region(0x1000, 0x1FFF, &[&scope, &scope])],
        );
        assert!(read(&good).is_ok());
        for length in 0..good.len() {
            let _ = read(&good[..length]);
        }
        for at in 0..good.len() {
            for value in 0..=255 {
                let mut table = good.clone();
                table[at] = value;
                let _ = read(&table);
            }
        }
    }
}
