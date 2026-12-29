//! Describes what is on a disk, without changing anything there.
//!
//! People may publish the text, so it holds no names or numbers of partitions.
//! Sources: UEFI Specification, "GUID Partition Table (GPT) Disk Layout", for
//! both tables. Microsoft, `PARTITION_INFORMATION_GPT` and "create partition
//! primary", and the UAPI Discoverable Partitions Specification for the types.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::BLOCK;
use evolos_saved::checksum;

use crate::fat::{Disk, long, word};

/// The report shows no more of them.
const MOST_SHOWN: usize = 8;
/// As many as Windows allows.
const MOST_ENTRIES: u32 = 128;
const FEWEST_ENTRY_BYTES: u32 = 128;
const HEADER_BYTES: usize = 92;
const MEGA: u64 = 1_000_000;
const GIGA: u64 = 1000 * MEGA;
const TEN_GIGA: u64 = 10 * GIGA;
const TERA: u64 = 1000 * GIGA;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Efi,
    WindowsReserved,
    WindowsRecovery,
    Data,
    Fat32,
    Linux,
    LinuxSwap,
    Other,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Efi => "EFI",
            Kind::WindowsReserved => "Windows reserved",
            Kind::WindowsRecovery => "Windows recovery",
            Kind::Data => "data",
            Kind::Fat32 => "FAT32",
            Kind::Linux => "Linux",
            Kind::LinuxSwap => "Linux swap",
            Kind::Other => "other",
        }
    }
}

/// Where a file system can begin. A stick without a table begins with it.
pub fn starts(partitions: &[Partition]) -> Vec<u64> {
    let mut starts: Vec<u64> = partitions.iter().map(|it| it.start).collect();
    if starts.is_empty() {
        starts.push(0);
    }
    starts
}

pub struct Partition {
    pub kind: Kind,
    /// An old PC starts from it.
    pub is_active: bool,
    pub start: u64,
    pub blocks: u64,
    /// The random number that a GPT gives it.
    pub id: [u8; 16],
}

pub enum Table {
    None,
    Mbr,
    /// With the blocks that hold its two headers.
    Gpt([u64; 2]),
}

pub struct Layout {
    pub table: Table,
    pub partitions: Vec<Partition>,
}

/// `None` if the disk cannot be read.
pub fn read(disk: &mut impl Disk, blocks: u64) -> Option<Layout> {
    let first = disk.read(0)?;
    if let Some(layout) = gpt(disk, blocks)? {
        return Some(layout);
    }
    Some(match mbr(&first, blocks) {
        Some(partitions) => Layout {
            table: Table::Mbr,
            partitions,
        },
        None => Layout {
            table: Table::None,
            partitions: Vec::new(),
        },
    })
}

pub fn describe(layout: &Layout, blocks: u64) -> String {
    let Layout { table, partitions } = layout;
    let table = match table {
        Table::None => return format!("{}, no partition table", size(blocks)),
        Table::Mbr => "MBR",
        Table::Gpt(_) => "GPT",
    };
    let mut parts = Vec::from([size(blocks), table.to_string()]);
    let shown = partitions.iter().take(MOST_SHOWN);
    parts.extend(shown.map(|it| format!("{} {}", it.kind.name(), size(it.blocks))));
    match partitions.len() {
        0 => parts.push("no partitions".into()),
        count if count > MOST_SHOWN => parts.push(format!("{} more", count - MOST_SHOWN)),
        _ => {}
    }
    parts.join(", ")
}

/// With decimal units, like the makers of disks.
pub fn size(blocks: u64) -> String {
    let bytes = blocks.saturating_mul(BLOCK as u64);
    let count = |unit: u64| bytes.saturating_add(unit / 2) / unit;
    let tenths = |unit: u64| {
        let tenths = count(unit / 10);
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    match bytes {
        TERA.. => format!("{} TB", tenths(TERA)),
        TEN_GIGA.. => format!("{} GB", count(GIGA)),
        GIGA.. => format!("{} GB", tenths(GIGA)),
        _ => format!("{} MB", count(MEGA).max(1)),
    }
}

/// The outer `None` means that the disk cannot be read.
fn gpt(disk: &mut impl Disk, blocks: u64) -> Option<Option<Layout>> {
    // On disks with blocks of 4096 bytes everything counts in those.
    for scale in [1, 8] {
        if scale >= blocks {
            break;
        }
        let header = disk.read(scale)?;
        let Some((table, count, bytes)) = gpt_header(&header, 1) else {
            continue;
        };
        let mut partitions = Vec::new();
        let mut last = None;
        for index in 0..u64::from(count) {
            let place = index * u64::from(bytes);
            let block = table
                .saturating_mul(scale)
                .saturating_add(place / BLOCK as u64);
            if block >= blocks {
                break;
            }
            if last.as_ref().is_none_or(|(known, _)| *known != block) {
                last = Some((block, disk.read(block)?));
            }
            let entry = last
                .as_ref()
                .map(|(_, data)| &data[place as usize % BLOCK..]);
            partitions.extend(entry.and_then(|entry| gpt_entry(entry, scale, blocks)));
        }
        let other = longer(&header, 32)?.saturating_mul(scale);
        return Some(Some(Layout {
            table: Table::Gpt([scale, other]),
            partitions,
        }));
    }
    Some(None)
}

/// Where the table is, how many entries it has and how long they are.
pub fn gpt_header(header: &[u8], own_place: u64) -> Option<(u64, u32, u32)> {
    let bytes = long(header, 12)? as usize;
    if !header.starts_with(b"EFI PART") || !(HEADER_BYTES..=BLOCK).contains(&bytes) {
        return None;
    }
    // Its own checksum counts as 0.
    let sum = checksum(&[&header[..16], &[0; 4], &header[20..bytes]]);
    let entry_bytes = long(header, 84)?;
    let is_good = sum == long(header, 16)?
        && longer(header, 24)? == own_place
        && entry_bytes >= FEWEST_ENTRY_BYTES
        && entry_bytes.is_power_of_two();
    let count = long(header, 80)?.min(MOST_ENTRIES);
    is_good.then_some((longer(header, 72)?, count, entry_bytes))
}

fn gpt_entry(entry: &[u8], scale: u64, blocks: u64) -> Option<Partition> {
    let kind = (
        long(entry, 0)?,
        word(entry, 4)?,
        word(entry, 6)?,
        longer(entry, 8)?.swap_bytes(),
    );
    let kind = match kind {
        (0, 0, 0, 0) => return None,
        (0xC12A_7328, 0xF81F, 0x11D2, 0xBA4B_00A0_C93E_C93B) => Kind::Efi,
        (0xE3C9_E316, 0x0B5C, 0x4DB8, 0x817D_F92D_F002_15AE) => Kind::WindowsReserved,
        (0xEBD0_A0A2, 0xB9E5, 0x4433, 0x87C0_68B6_B726_99C7) => Kind::Data,
        (0xDE94_BBA4, 0x06D1, 0x4D40, 0xA16A_BFD5_0179_D6AC) => Kind::WindowsRecovery,
        (0x0FC6_3DAF, 0x8483, 0x4772, 0x8E79_3D69_D847_7DE4)
        | (0x4F68_BCE3, 0xE8CD, 0x4DB1, 0x96E7_FBCA_F984_B709)
        // LVM, LUKS, RAID and the home folders
        | (0xE6D6_D379, 0xF507, 0x44C2, 0xA23C_238F_2A3D_F928)
        | (0xCA7D_7CCB, 0x63ED, 0x4C53, 0x861C_1742_5360_59CC)
        | (0xA19D_880F, 0x05FC, 0x4D3B, 0xA006_743F_0F84_911E)
        | (0x933A_C7E1, 0x2EB4, 0x4F13, 0xB844_0E14_E2AE_F915) => Kind::Linux,
        (0x0657_FD6D, 0xA4AB, 0x43C4, 0x84E5_0933_C84B_4F4F) => Kind::LinuxSwap,
        _ => Kind::Other,
    };
    let id = *entry.get(16..)?.first_chunk()?;
    let (first, last) = (longer(entry, 32)?, longer(entry, 40)?);
    let end = last.checked_add(1)?.checked_mul(scale)?;
    let start = first.checked_mul(scale)?;
    (start < end && end <= blocks).then(|| Partition {
        kind,
        is_active: false,
        start,
        blocks: end - start,
        id,
    })
}

fn mbr(first: &[u8], blocks: u64) -> Option<Vec<Partition>> {
    if word(first, 510)? != 0xAA55 {
        return None;
    }
    let mut partitions = Vec::new();
    for entry in first[446..510].chunks(16) {
        let (start, count) = (u64::from(long(entry, 8)?), u64::from(long(entry, 12)?));
        // A volume without a table ends with the same mark.
        if entry[0] & 0x7F != 0 || start + count > blocks {
            return None;
        }
        let kind = match entry[4] {
            0x00 => continue,
            // It protects a GPT, which is damaged if this is reached.
            0xEE => return None,
            0x07 => Kind::Data,
            0x0B | 0x0C => Kind::Fat32,
            0x27 => Kind::WindowsRecovery,
            0x82 => Kind::LinuxSwap,
            // Also LVM, LUKS and RAID
            0x83 | 0x8E | 0xE8 | 0xFD => Kind::Linux,
            0xEF => Kind::Efi,
            _ => Kind::Other,
        };
        partitions.push(Partition {
            kind,
            is_active: entry[0] != 0,
            start,
            blocks: count,
            id: [0; 16],
        });
    }
    (!partitions.is_empty()).then_some(partitions)
}

fn longer(data: &[u8], place: usize) -> Option<u64> {
    let (low, high) = (long(data, place)?, long(data, place + 4)?);
    Some(u64::from(high) << 32 | u64::from(low))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fat::tests::Stick;
    use alloc::vec;

    pub const BLOCKS: u64 = 488_397_168;
    pub const EFI: [u8; 16] = *b"\x28\x73\x2A\xC1\x1F\xF8\xD2\x11\xBA\x4B\x00\xA0\xC9\x3E\xC9\x3B";
    pub const DATA: [u8; 16] = *b"\xA2\xA0\xD0\xEB\xE5\xB9\x33\x44\x87\xC0\x68\xB6\xB7\x26\x99\xC7";

    /// Header and entries, for blocks that are `scale` times as long.
    pub fn with_gpt(scale: u64, entry_bytes: usize, entries: &[([u8; 16], u64, u64)]) -> Stick {
        let mut header = vec![0; BLOCK];
        let mut put = |place: usize, bytes: &[u8]| {
            header[place..place + bytes.len()].copy_from_slice(bytes);
        };
        put(0, b"EFI PART\x00\x00\x01\x00");
        put(12, &92_u32.to_le_bytes());
        put(24, &1_u64.to_le_bytes());
        put(72, &2_u64.to_le_bytes());
        put(80, &128_u32.to_le_bytes());
        put(84, &(entry_bytes as u32).to_le_bytes());
        let mut stick = Stick::default();
        stick.blocks.insert(scale, signed(header));
        let mut table = vec![0; 128 * entry_bytes];
        for (entry, (kind, first, last)) in table.chunks_mut(entry_bytes).zip(entries) {
            entry[..16].copy_from_slice(kind);
            entry[16..32].fill(0xAB);
            entry[32..40].copy_from_slice(&first.to_le_bytes());
            entry[40..48].copy_from_slice(&last.to_le_bytes());
            entry[56..64].copy_from_slice(b"S\0e\0c\0r\0");
        }
        for (index, data) in table.chunks(BLOCK).enumerate() {
            stick.blocks.insert(2 * scale + index as u64, data.into());
        }
        stick
    }

    pub fn signed(mut header: Vec<u8>) -> Vec<u8> {
        header[16..20].fill(0);
        let sum = checksum(&[&header[..92]]);
        header[16..20].copy_from_slice(&sum.to_le_bytes());
        header
    }

    /// Kind, first block and count.
    pub fn with_mbr(partitions: &[(u8, u32, u32)]) -> Stick {
        let mut first = vec![0; BLOCK];
        for (entry, (kind, start, count)) in first[446..].chunks_mut(16).zip(partitions) {
            entry[4] = *kind;
            entry[8..12].copy_from_slice(&start.to_le_bytes());
            entry[12..].copy_from_slice(&count.to_le_bytes());
        }
        first[510..].copy_from_slice(&[0x55, 0xAA]);
        let mut stick = Stick::default();
        stick.blocks.insert(0, first);
        stick
    }

    fn about(mut stick: Stick, blocks: u64) -> String {
        let text = describe(&read(&mut stick, blocks).unwrap(), blocks);
        assert_eq!(stick.writes, 0);
        text
    }

    #[test]
    fn sizes_are_like_on_the_label() {
        for (blocks, expected) in [
            (1, "1 MB"),
            (131_072, "67 MB"),
            (204_800, "105 MB"),
            (2_050_048, "1.0 GB"),
            (3_000_000, "1.5 GB"),
            (31_116_288, "16 GB"),
            (BLOCKS, "250 GB"),
            (3_907_029_168, "2.0 TB"),
            (u64::MAX, "18446744.0 TB"),
        ] {
            assert_eq!(size(blocks), expected);
        }
    }

    #[test]
    fn partitions_of_a_gpt_are_shown() {
        let entries = [
            (EFI, 2048, 206_847),
            ([0; 16], 0, 0),
            (DATA, 239_616, 487_000_000),
            ([7; 16], 487_000_001, 488_000_000),
        ];
        let expected = "250 GB, GPT, EFI 105 MB, data 249 GB, other 512 MB";
        for entry_bytes in [128, 256, 4096] {
            assert_eq!(about(with_gpt(1, entry_bytes, &entries), BLOCKS), expected);
        }
        let long_blocks = with_gpt(8, 128, &[(EFI, 256, 25_855)]);
        assert_eq!(about(long_blocks, BLOCKS), "250 GB, GPT, EFI 105 MB");
        assert_eq!(
            about(with_gpt(1, 128, &[]), BLOCKS),
            "250 GB, GPT, no partitions"
        );
        let many = with_gpt(1, 128, &[(DATA, 4096, 8191); 128]);
        let text = about(many, BLOCKS);
        assert!(text.ends_with("data 2 MB, 120 more"));
    }

    #[test]
    fn partitions_of_an_mbr_are_shown() {
        let stick = with_mbr(&[(0x0C, 2048, 30_000_000), (0x83, 40_000_000, 204_800)]);
        assert_eq!(
            about(stick, BLOCKS),
            "250 GB, MBR, FAT32 15 GB, Linux 105 MB"
        );
    }

    #[test]
    fn a_disk_without_a_table_is_no_problem() {
        let none = "250 GB, no partition table";
        assert_eq!(about(Stick::default(), BLOCKS), none);
        assert_eq!(about(with_mbr(&[]), BLOCKS), none);
        assert_eq!(about(with_mbr(&[(0x0C, 2048, u32::MAX)]), BLOCKS), none);
        assert_eq!(about(with_mbr(&[(0xEE, 1, 1000)]), BLOCKS), none);
        for blocks in [0, 1, 5] {
            assert_eq!(
                about(Stick::default(), blocks),
                format!("{}, no partition table", size(blocks))
            );
        }
    }

    #[test]
    fn broken_tables_do_no_harm() {
        let entries = [(EFI, 2048, 206_847)];
        let good = with_gpt(1, 128, &entries);
        for (place, bytes) in [
            (0, &[0][..]),
            (12, &[0xFF; 4]),
            (12, &[0; 4]),
            (24, &[2]),
            (84, &[0; 4]),
            (84, &[129]),
        ] {
            let mut stick = good.clone();
            let mut header = stick.blocks[&1].clone();
            header[place..place + bytes.len()].copy_from_slice(bytes);
            stick.blocks.insert(1, signed(header));
            assert_eq!(
                about(stick, BLOCKS),
                "250 GB, no partition table",
                "{place}"
            );
        }
        let mut stick = good.clone();
        stick.blocks.get_mut(&1).unwrap()[72] = 9;
        assert_eq!(about(stick, BLOCKS), "250 GB, no partition table");

        for (place, bytes) in [(72, &[0xFF; 8][..]), (84, &[0, 0, 0, 0x80])] {
            let mut stick = good.clone();
            let mut header = stick.blocks[&1].clone();
            header[place..place + bytes.len()].copy_from_slice(bytes);
            stick.blocks.insert(1, signed(header));
            assert!(about(stick, BLOCKS).starts_with("250 GB, GPT"));
        }
        let nonsense = [
            (DATA, 5, 4),
            (DATA, 0, u64::MAX),
            (DATA, u64::MAX, u64::MAX),
            (DATA, 0, BLOCKS),
        ];
        for scale in [1, 8] {
            let stick = with_gpt(scale, 128, &nonsense);
            assert_eq!(about(stick, BLOCKS), "250 GB, GPT, no partitions");
        }
    }

    #[test]
    fn a_disk_that_fails_is_not_an_empty_one() {
        for reads in 0..34 {
            let mut stick = with_gpt(1, 128, &[]);
            stick.fails_after = Some(reads);
            assert!(read(&mut stick, BLOCKS).is_none(), "{reads}");
        }
    }
}
