//! Judges by fixed rules what is on a disk. It is only called empty after the
//! places were read where file systems, LVM, LUKS, RAID and ZFS leave marks.

use alloc::{collections::BTreeSet, vec::Vec};
use evolos_protocol::DiskContent;

use crate::{
    fat::Disk,
    partitions::{Kind, Layout, Table, gpt_header},
};

/// Up to the mark of Btrfs, the farthest one near the start.
const START: u64 = 136;
/// RAID, ZFS and the second GPT are there.
const END: u64 = 136;
/// UFS and the second label of ZFS, and what a deleted first partition holds.
const SINGLE: [(u64, u64); 4] = [(256, 8), (512, 8), (544, 1), (2048, START)];
/// What Windows keeps about dynamic disks, 1 MiB before the end.
const DYNAMIC: u64 = 2048;
/// The labels of ZFS at the end lie at multiples of this.
const LABEL: u64 = 512;
/// RAID by Linux in its old form lies at a multiple of this.
const OLD_RAID: u64 = 128;
/// Places all over the disk, for what has no mark.
const SPREAD: u64 = 128;

/// `None` if the disk cannot be read.
pub fn judge(disk: &mut impl Disk, blocks: u64, layout: &Layout) -> Option<DiskContent> {
    let has = |kind| layout.partitions.iter().any(|it| it.kind == kind);
    let mut partitions = layout.partitions.iter();
    let is_windows = has(Kind::WindowsRecovery)
        || has(Kind::Efi) && has(Kind::WindowsReserved)
        || partitions.any(|it| it.kind == Kind::Data && it.is_active);
    Some(if is_windows {
        DiskContent::Windows
    } else if has(Kind::Linux) || has(Kind::LinuxSwap) {
        DiskContent::Linux
    } else if blocks == 0 {
        DiskContent::Unknown
    } else if !layout.partitions.is_empty() || !is_blank(disk, blocks, layout)? {
        DiskContent::Data
    } else {
        DiskContent::Empty
    })
}

fn is_blank(disk: &mut impl Disk, blocks: u64, layout: &Layout) -> Option<bool> {
    let mut headers = Vec::new();
    if let Table::Gpt([first, second]) = layout.table {
        headers.push(first);
        if second < blocks && gpt_header(&disk.read(second)?, second / first).is_some() {
            headers.push(second);
        }
    }
    if !is_blank_table(&disk.read(0)?, !headers.is_empty()) {
        return Some(false);
    }
    for block in sample(blocks) {
        if !headers.contains(&block) && !is_zero(&disk.read(block)?) {
            return Some(false);
        }
    }
    Some(true)
}

/// The first block may only have a number of the disk, the mark at its end and
/// the entry that protects a GPT.
fn is_blank_table(first: &[u8], is_gpt: bool) -> bool {
    const NUMBER: usize = 440;
    const ENTRIES: usize = 446;
    const SECOND_ENTRY: usize = ENTRIES + 16;
    const MARK: usize = 510;
    const PROTECTS: u8 = 0xEE;
    is_zero(&first[..NUMBER])
        && (is_zero(&first[ENTRIES..SECOND_ENTRY]) || is_gpt && first[ENTRIES + 4] == PROTECTS)
        && is_zero(&first[SECOND_ENTRY..MARK])
        && matches!(first[MARK..], [0, 0] | [0x55, 0xAA])
}

fn is_zero(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == 0)
}

/// All of them behind the first block and on the disk.
fn sample(blocks: u64) -> BTreeSet<u64> {
    let run = |start: u64, count: u64| start..start.saturating_add(count).min(blocks);
    let label = blocks / LABEL * LABEL;
    let labels = [1, 2].map(|nth| run(label.saturating_sub(nth * LABEL), START));
    let old_raid = (blocks / OLD_RAID * OLD_RAID).saturating_sub(OLD_RAID);
    let step = (blocks / SPREAD).max(1);
    let singles = SINGLE.map(|(start, count)| run(start, count));
    let all = run(1, START)
        .chain(singles.into_iter().flatten())
        .chain(labels.into_iter().flatten())
        .chain(run(old_raid, 8))
        .chain(run(blocks.saturating_sub(DYNAMIC), 8))
        .chain(run(blocks.saturating_sub(END), END))
        .chain((1..SPREAD).map(|nth| nth * step));
    all.filter(|block| (1..blocks).contains(block)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fat::tests::Stick,
        partitions::{
            read,
            tests::{BLOCKS, DATA, EFI, signed, with_gpt, with_mbr},
        },
    };
    use alloc::vec;
    use evolos_protocol::BLOCK;

    const RESERVED: [u8; 16] = *b"\x16\xE3\xC9\xE3\x5C\x0B\xB8\x4D\x81\x7D\xF9\x2D\xF0\x02\x15\xAE";
    const LINUX: [u8; 16] = *b"\xAF\x3D\xC6\x0F\x83\x84\x72\x47\x8E\x79\x3D\x69\xD8\x47\x7D\xE4";
    const LVM: [u8; 16] = *b"\x79\xD3\xD6\xE6\x07\xF5\xC2\x44\xA2\x3C\x23\x8F\x2A\x3D\xF9\x28";
    const LUKS: [u8; 16] = *b"\xCB\x7C\x7D\xCA\xED\x63\x53\x4C\x86\x1C\x17\x42\x53\x60\x59\xCC";

    fn content(mut stick: Stick, blocks: u64) -> DiskContent {
        let layout = read(&mut stick, blocks).unwrap();
        let content = judge(&mut stick, blocks, &layout).unwrap();
        assert_eq!(stick.writes, 0);
        content
    }

    /// Only these bytes, at this place of the disk.
    fn with(place: u64, bytes: &[u8]) -> Stick {
        let mut stick = Stick::default();
        put(&mut stick, place, bytes);
        stick
    }

    fn put(stick: &mut Stick, place: u64, bytes: &[u8]) {
        for (index, &byte) in bytes.iter().enumerate() {
            let place = place + index as u64;
            let data = stick.blocks.entry(place / BLOCK as u64);
            data.or_insert(vec![0; BLOCK])[place as usize % BLOCK] = byte;
        }
    }

    /// As tools leave it, with the second header at the end.
    fn empty_gpt(scale: u64, blocks: u64) -> Stick {
        let mut stick = with_gpt(scale, 128, &[]);
        let last = blocks / scale - 1;
        let mut first = stick.blocks[&scale].clone();
        first[32..40].copy_from_slice(&last.to_le_bytes());
        let mut second = first.clone();
        second[24..32].copy_from_slice(&last.to_le_bytes());
        second[32..40].copy_from_slice(&1_u64.to_le_bytes());
        stick.blocks.insert(scale, signed(first));
        stick.blocks.insert(last * scale, signed(second));
        protect(&mut stick);
        stick
    }

    fn protect(stick: &mut Stick) {
        let mut first = with_mbr(&[(0xEE, 1, u32::MAX)]);
        stick.blocks.append(&mut first.blocks);
        put(stick, 440, b"\x12\x34\x56\x78");
    }

    #[test]
    fn systems_are_recognized() {
        let windows = [
            (EFI, 2048, 206_847),
            (RESERVED, 206_848, 239_615),
            (DATA, 239_616, 487_000_000),
        ];
        // BitLocker changes the partition, not the table.
        let mut locked = with_gpt(1, 128, &windows);
        put(&mut locked, 239_616 * 512, b"\xEB\x58\x90-FVE-FS-");
        let mut old = with_mbr(&[(0x07, 2048, 204_800), (0x07, 206_848, 400_000_000)]);
        put(&mut old, 446, &[0x80]);
        let both = [windows[0], windows[1], (LINUX, 239_616, 487_000_000)];
        for stick in [
            with_gpt(1, 128, &windows),
            with_gpt(8, 128, &[(EFI, 256, 25_855), (RESERVED, 25_856, 30_000)]),
            locked,
            old,
            with_mbr(&[(0x07, 2048, 204_800), (0x27, 206_848, 4000)]),
            with_gpt(1, 128, &both),
        ] {
            assert_eq!(content(stick, BLOCKS), DiskContent::Windows);
        }
        for kind in [LINUX, LVM, LUKS] {
            let entries = [(EFI, 2048, 206_847), (kind, 206_848, 487_000_000)];
            let stick = with_gpt(1, 128, &entries);
            assert_eq!(content(stick, BLOCKS), DiskContent::Linux);
        }
        for kind in [0x82, 0x83, 0x8E, 0xE8, 0xFD] {
            let stick = with_mbr(&[(kind, 2048, 204_800)]);
            assert_eq!(content(stick, BLOCKS), DiskContent::Linux);
        }
    }

    #[test]
    fn partitions_are_data() {
        for stick in [
            with_gpt(1, 128, &[(DATA, 2048, 206_847)]),
            with_gpt(1, 128, &[(RESERVED, 34, 32_767), (DATA, 32_768, 206_847)]),
            with_gpt(1, 128, &[([7; 16], 2048, 206_847)]),
            with_mbr(&[(0x07, 2048, 204_800)]),
            with_mbr(&[(0xAF, 2048, 204_800)]),
            // An entry that makes no sense is an entry too.
            with_gpt(1, 128, &[(DATA, 5, 4)]),
            with_mbr(&[(0x07, 2048, u32::MAX)]),
        ] {
            assert_eq!(content(stick, BLOCKS), DiskContent::Data);
        }
    }

    #[test]
    fn file_systems_without_a_table_are_data() {
        let end = BLOCKS * 512;
        let raid: &[u8] = b"\xFC\x4E\x2B\xA9";
        let from_end = |unit: u64| end / unit * unit - unit;
        let marks: [(&str, u64, &[u8]); 26] = [
            ("ext4", 1024 + 0x38, b"\x53\xEF"),
            ("exFAT", 3, b"EXFAT   "),
            ("NTFS", 3, b"NTFS    "),
            ("FAT32", 82, b"FAT32   "),
            ("BitLocker", 3, b"-FVE-FS-"),
            ("LUKS", 0, b"LUKS\xBA\xBE"),
            ("second LUKS header", 0x4000, b"SKUL\xBA\xBE"),
            ("LVM", 512, b"LABELONE"),
            ("XFS", 0, b"XFSB"),
            ("Btrfs", 0x1_0040, b"_BHRfS_M"),
            ("F2FS", 1024, b"\x10\x20\xF5\xF2"),
            ("APFS", 32, b"NXSB"),
            ("HFS+", 1024, b"H+"),
            ("ISO 9660", 0x8001, b"CD001"),
            ("swap", 4086, b"SWAPSPACE2"),
            ("bcachefs", 4096 + 24, b"\xC6\x85\x73\xF6"),
            ("RAID 1.2", 4096, raid),
            ("RAID 1.0", from_end(4096) - 4096, raid),
            ("RAID 0.90", from_end(65_536), raid),
            ("RAID of a mainboard", end - 1024, b"Intel Raid ISM"),
            ("RAID of a card", end - 512, b"\xDE\x11\xDE\x11"),
            ("ZFS", 0x4000, b"\x01\x01"),
            ("ZFS uberblock", 0x2_0000, b"\x0C\xB1\xBA"),
            ("ZFS at the end", from_end(262_144) + 0x4000, b"\x01"),
            ("UFS", 0x1_0000 + 1372, b"\x19\x01\x54\x19"),
            ("dynamic disk", end - (1 << 20), b"PRIVHEAD"),
        ];
        for (name, place, mark) in marks {
            let alone = with(place, mark);
            assert_eq!(content(alone, BLOCKS), DiskContent::Data, "{name}");
            // The first and the last block are those of the headers.
            if !(512..1024).contains(&place) && place < end - 512 {
                let mut stick = empty_gpt(1, BLOCKS);
                put(&mut stick, place, mark);
                assert_eq!(content(stick, BLOCKS), DiskContent::Data, "{name}");
            }
        }
        let mut fat = with_mbr(&[]);
        put(&mut fat, 0, b"\xEB\x58\x90mkfs.fat");
        assert_eq!(content(fat, BLOCKS), DiskContent::Data);
        // The table is erased, but not what was in the first partition.
        for place in [0, 3, 1024 + 0x38, 0x1_0040] {
            let stick = with((1 << 20) + place, b"\x01");
            assert_eq!(content(stick, BLOCKS), DiskContent::Data, "{place}");
        }
        let second_table = with(end - 512, b"EFI PART");
        assert_eq!(content(second_table, BLOCKS), DiskContent::Data);
    }

    #[test]
    fn random_data_is_data() {
        const LENGTH: u64 = 1_000_000;
        let mut random = 7_u32;
        let mut noise = || -> Vec<u8> {
            let bytes = (0..BLOCK).map(|_| {
                random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (random >> 16) as u8
            });
            bytes.collect()
        };
        for start in [0, 1, 100, 100_000, 900_000] {
            let mut stick = Stick::default();
            let blocks = start..start + 20_000;
            let every = blocks.step_by(if start < 200 { 1 } else { 4 });
            stick.blocks.extend(every.map(|block| (block, noise())));
            assert_eq!(content(stick, LENGTH), DiskContent::Data, "{start}");
        }
    }

    #[test]
    fn empty_disks_are_empty() {
        for blocks in [1, 2, 7, 100, 136, 137, 5000, BLOCKS, u64::MAX] {
            let content = content(Stick::default(), blocks);
            assert_eq!(content, DiskContent::Empty, "{blocks}");
        }
        assert_eq!(content(Stick::default(), 0), DiskContent::Unknown);
        for (scale, blocks) in [(1, BLOCKS), (1, 1000), (8, BLOCKS), (8, 80_000)] {
            let stick = empty_gpt(scale, blocks);
            assert_eq!(content(stick, blocks), DiskContent::Empty, "{blocks}");
        }
        for stick in [with_mbr(&[]), with(440, b"\x12\x34\x56\x78")] {
            assert_eq!(content(stick, BLOCKS), DiskContent::Empty);
        }
        for block in 0..200 {
            let stick = with(block * 512 + 77, &[1]);
            assert_eq!(content(stick, 200), DiskContent::Data, "{block}");
        }
    }

    #[test]
    fn a_table_that_does_not_fit_is_data() {
        let mut stick = empty_gpt(1, BLOCKS);
        put(&mut stick, (BLOCKS - 1) * 512, b"something");
        assert_eq!(content(stick, BLOCKS), DiskContent::Data);
        let mut stick = empty_gpt(1, BLOCKS);
        stick
            .blocks
            .append(&mut with_mbr(&[(0x83, 2048, 5000)]).blocks);
        assert_eq!(content(stick, BLOCKS), DiskContent::Data, "two tables");
    }

    #[test]
    fn a_disk_that_fails_is_never_judged() {
        for stick in [Stick::default(), empty_gpt(1, BLOCKS)] {
            let mut reads = 0;
            loop {
                let mut stick = stick.clone();
                let layout = read(&mut stick, BLOCKS).unwrap();
                stick.fails_after = Some(reads);
                let content = judge(&mut stick, BLOCKS, &layout);
                if stick.fails_after.is_some() {
                    assert_eq!(content, Some(DiskContent::Empty));
                    break;
                }
                assert_eq!(content, None, "{reads}");
                reads += 1;
            }
            assert!((500..1000).contains(&reads), "{reads}");
        }
    }
}
