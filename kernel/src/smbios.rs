//! What the maker calls the PC, from the table of the firmware.
//! Source: System Management BIOS Reference Specification (DSP0134), 3.10.0.

use alloc::{string::String, vec::Vec};

/// The table is much smaller than this.
pub const MAX_TABLE: u64 = 1 << 20;
const MAX_NAME: usize = 64;

/// Where the table is, from its entry point. Takes both versions of it.
pub fn table(entry: &[u8]) -> Option<(u64, u64)> {
    let field = |place: usize, bytes: usize| {
        let field = entry.get(place..place + bytes)?;
        let value = field.iter().rev();
        Some(value.fold(0, |value, &byte| value << 8 | u64::from(byte)))
    };
    let (address, bytes) = if entry.starts_with(b"_SM3_") {
        (field(0x10, 8)?, field(0x0C, 4)?)
    } else if entry.starts_with(b"_SM_") {
        (field(0x18, 4)?, field(0x16, 2)?)
    } else {
        return None;
    };
    (address != 0 && (1..=MAX_TABLE).contains(&bytes)).then_some((address, bytes))
}

/// Bytes of the longer entry point.
pub const ENTRY_BYTES: usize = 0x20;

/// Both are empty if the firmware does not know them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub model: String,
    pub board: String,
}

impl Names {
    /// Leaves out the serial numbers next to them.
    pub fn read(mut table: &[u8]) -> Names {
        const SYSTEM: u8 = 1;
        const BOARD: u8 = 2;
        const END: u8 = 127;
        let mut names = Names::default();
        while let [kind, length, ..] = *table {
            let Some((fields, rest)) = table.split_at_checked(length.into()) else {
                break;
            };
            let Some(end) = rest.windows(2).position(|pair| pair == [0, 0]) else {
                break;
            };
            let strings = &rest[..end];
            match kind {
                SYSTEM if names.model.is_empty() => names.model = join(fields, strings, &[4, 5, 6]),
                BOARD if names.board.is_empty() => names.board = join(fields, strings, &[4, 5]),
                END => break,
                _ => {}
            }
            table = &rest[end + 2..];
        }
        names
    }
}

fn join(fields: &[u8], strings: &[u8], places: &[usize]) -> String {
    let names = places.iter().filter_map(|&place| {
        let number = usize::from(*fields.get(place)?).checked_sub(1)?;
        let name = strings.split(|&byte| byte == 0).nth(number)?;
        let printable = name.iter().filter(|byte| matches!(byte, b' '..=b'~'));
        let name: String = printable.map(|&byte| char::from(byte)).collect();
        let name = String::from(name.get(..MAX_NAME).unwrap_or(&name).trim());
        (!name.is_empty() && !is_filler(&name)).then_some(name)
    });
    names.collect::<Vec<_>>().join(", ")
}

/// Makers of boards leave these for the makers of PCs.
fn is_filler(name: &str) -> bool {
    const FILLERS: [&str; 10] = [
        "to be filled by o.e.m.",
        "o.e.m.",
        "default string",
        "system manufacturer",
        "system product name",
        "system version",
        "not specified",
        "not applicable",
        "unknown",
        "none",
    ];
    FILLERS
        .iter()
        .any(|filler| name.eq_ignore_ascii_case(filler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn structure(kind: u8, fields: &[u8], strings: &[&str]) -> Vec<u8> {
        let mut data = vec![kind, 4 + fields.len() as u8, 0, 0];
        data.extend(fields);
        for text in strings {
            data.extend(text.as_bytes());
            data.push(0);
        }
        data.resize(data.len() + if strings.is_empty() { 2 } else { 1 }, 0);
        data
    }

    fn laptop() -> Vec<u8> {
        let firmware = structure(0, &[1, 2], &["Firmware", "1.0"]);
        let empty = structure(32, &[0; 7], &[]);
        let strings = ["Maker", "20L5", "Book 5", "SERIAL"];
        let system = structure(1, &[1, 2, 3, 4], &strings);
        let board = structure(2, &[1, 2, 3], &["Maker", " B\x07 1 ", "SERIAL"]);
        let second = structure(2, &[1, 1], &["Other"]);
        let end = structure(127, &[], &[]);
        [firmware, empty, system, board, second, end].concat()
    }

    #[test]
    fn a_pc_has_a_name() {
        let names = Names::read(&laptop());
        assert_eq!(names.model, "Maker, 20L5, Book 5");
        assert_eq!(names.board, "Maker, B 1");
    }

    #[test]
    fn fillers_are_no_names() {
        let fillers = ["To Be Filled By O.E.M.", "System Product Name", ""];
        let system = structure(1, &[1, 2, 9], &fillers);
        assert_eq!(Names::read(&system), Names::default());
    }

    #[test]
    fn broken_tables_never_panic() {
        let good = laptop();
        for length in 0..good.len() {
            Names::read(&good[..length]);
        }
        for place in 0..good.len() {
            for value in [0, 1, 2, 127, 255] {
                let mut broken = good.clone();
                broken[place] = value;
                Names::read(&broken);
            }
        }
        assert_eq!(Names::read(&[0; 100]), Names::default());
    }

    #[test]
    fn both_entry_points_are_known() {
        let mut new = [0; ENTRY_BYTES];
        new[..5].copy_from_slice(b"_SM3_");
        new[0x0C..0x10].copy_from_slice(&0x1234_u32.to_le_bytes());
        new[0x10..0x18].copy_from_slice(&0x7F00_0000_u64.to_le_bytes());
        assert_eq!(table(&new), Some((0x7F00_0000, 0x1234)));
        let mut old = [0; ENTRY_BYTES];
        old[..4].copy_from_slice(b"_SM_");
        old[0x16..0x18].copy_from_slice(&0x0B00_u16.to_le_bytes());
        old[0x18..0x1C].copy_from_slice(&0x000E_0000_u32.to_le_bytes());
        assert_eq!(table(&old), Some((0xE_0000, 0x0B00)));
        new[0x0F] = 0xFF;
        assert_eq!(table(&new), None, "too long");
        old[0x18..0x1C].fill(0);
        assert_eq!(table(&old), None);
        assert_eq!(table(&[0; ENTRY_BYTES]), None);
    }
}
